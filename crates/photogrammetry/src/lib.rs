//! Adaptador de processo COLMAP. Domínio não importa esta crate.
use noah_pipeline::{Job, Result, controlled, directory, read_bounded, write_new};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::Duration,
};
pub mod comparison;
pub mod model;
pub mod refinement;
pub mod surface;

pub struct Config {
    pub engine: PathBuf,
    pub images: PathBuf,
    pub output: PathBuf,
    pub dense: bool,
    pub mesh: bool,
    pub timeout: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuMode { Auto, Cpu, Cuda }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColmapOptions {
    pub feature_extraction_threads: u32,
    pub feature_matching_threads: u32,
    pub max_num_features: Option<u32>,
    pub gpu: GpuMode,
}
impl Default for ColmapOptions {
    fn default() -> Self { Self { feature_extraction_threads: 2, feature_matching_threads: 1, max_num_features: None, gpu: GpuMode::Auto } }
}
impl ColmapOptions {
    fn validate(self) -> Result<Self> {
        if !(1..=64).contains(&self.feature_extraction_threads) || !(1..=64).contains(&self.feature_matching_threads)
            || self.max_num_features.is_some_and(|n| !(100..=100_000).contains(&n)) {
            return Err("threads devem estar entre 1 e 64; max_num_features entre 100 e 100000".into());
        }
        Ok(self)
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ColmapFamily { Legacy311, Modern43 }
#[derive(Debug, Clone)]
struct EngineInfo { family: ColmapFamily, cuda: bool }

fn path(path: PathBuf) -> Result<String> {
    Ok(path.to_str().ok_or("caminho não é UTF-8")?.into())
}
fn args(values: &[&str]) -> Vec<String> {
    values.iter().map(|s| s.to_string()).collect()
}

pub fn reconstruct(config: Config) -> Result<()> { reconstruct_with_options(config, ColmapOptions::default()) }
pub fn reconstruct_with_options(config: Config, options: ColmapOptions) -> Result<()> {
    let options = options.validate()?;
    let prepared = preparation::provenance(&config.images)?;
    let parameters = BTreeMap::from([
        ("mode".into(), match (config.dense, config.mesh) {
            (false, false) => "sparse", (true, false) => "dense", (false, true) => "surface_sparse", (true, true) => "surface_dense",
        }.into()),
        ("gpu_mode".into(), format!("{:?}", options.gpu).to_ascii_lowercase()),
        ("feature_extraction_threads".into(), options.feature_extraction_threads.to_string()),
        ("feature_matching_threads".into(), options.feature_matching_threads.to_string()),
        ("max_num_features".into(), options.max_num_features.map_or_else(|| "default".into(), |n| n.to_string())),
        ("max_image_size".into(), "1600".into()),
    ]);
    let mut job = Job::create(&config.output, &config.images, &config.engine, parameters, config.timeout)?;
    let result = (|| -> Result<()> {
        if let Some(bytes) = prepared {
            let meta: serde_json::Value = serde_json::from_slice(&bytes)?;
            let entries = meta["images"].as_array().ok_or("preparo inválido")?;
            for input in &job.manifest().inputs {
                if !entries.iter().any(|e| e["prepared"].as_str() == Some(&input.original_name) && e["sha256"].as_str() == Some(&input.sha256)) {
                    return Err("preparo alterado durante snapshot".into());
                }
            }
            write_new(&job.root().join("preparation.json"), &bytes)?;
            job.artifact("preparation.json", "image_preparation")?;
        }
        execute(&mut job, config.dense, config.mesh, options)
    })();
    if let Err(error) = result {
        job.fail(&error.to_string())?;
        return Err(format!("{error}; run preservado em {}", job.root().display()).into());
    }
    Ok(())
}
fn execute(job: &mut Job, dense: bool, mesh: bool, options: ColmapOptions) -> Result<()> {
    let engine = verify_engine(job)?;
    let gpu_enabled = match options.gpu {
        GpuMode::Cpu => false,
        GpuMode::Auto => engine.cuda,
        GpuMode::Cuda if engine.cuda => true,
        GpuMode::Cuda => return Err("COLMAP instalado sem suporte CUDA; use --gpu cpu ou recompile com CUDA".into()),
    };
    if dense && !gpu_enabled {
        return Err("PatchMatch Stereo requer uma build COLMAP com CUDA; use --gpu cuda ou execute sparse/surface CPU".into());
    }
    let root = job.root().to_path_buf();
    let images = path(root.join("images"))?;
    let database = path(root.join("database.db"))?;
    fs::create_dir(root.join("sparse"))?;

    let (feature_group, matching_group) = match engine.family {
        ColmapFamily::Legacy311 => ("SiftExtraction", "SiftMatching"),
        ColmapFamily::Modern43 => ("FeatureExtraction", "FeatureMatching"),
    };
    let mut feature_args = args(&["feature_extractor", "--database_path", &database, "--image_path", &images, "--ImageReader.camera_model", "SIMPLE_RADIAL"]);
    feature_args.extend([
        format!("--{feature_group}.use_gpu"), if gpu_enabled { "1".into() } else { "0".into() },
        format!("--{feature_group}.num_threads"), options.feature_extraction_threads.to_string(),
        format!("--{feature_group}.max_image_size"), "1600".into(),
    ]);
    if let Some(max_features) = options.max_num_features {
        feature_args.extend(["--SiftExtraction.max_num_features".into(), max_features.to_string()]);
    }
    job.step("features", feature_args)?;
    let mut matching_args = args(&["exhaustive_matcher", "--database_path", &database]);
    matching_args.extend([
        format!("--{matching_group}.use_gpu"), if gpu_enabled { "1".into() } else { "0".into() },
        format!("--{matching_group}.num_threads"), options.feature_matching_threads.to_string(),
    ]);
    job.step("matching", matching_args)?;
    job.step(
        "mapping",
        args(&[
            "mapper",
            "--database_path",
            &database,
            "--image_path",
            &images,
            "--output_path",
            &path(root.join("sparse"))?,
            "--Mapper.num_threads",
            "2",
        ]),
    )?;
    let mut candidates = Vec::new();
    for entry in fs::read_dir(root.join("sparse"))? {
        let dir = entry?.path();
        directory(&dir)?;
        let name = dir
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or("nome de submodelo inválido")?
            .to_owned();
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_digit()) || candidates.len() >= 32 {
            return Err("submodelos COLMAP inválidos/excedentes".into());
        }
        candidates.push((name, dir));
    }
    candidates.sort_by(|a, b| a.0.cmp(&b.0));
    let mut best = None;
    for (name, dir) in candidates {
        let txt = root.join(format!("model-{name}"));
        fs::create_dir(&txt)?;
        job.step(
            &format!("convert_{name}"),
            args(&[
                "model_converter",
                "--input_path",
                &path(dir.clone())?,
                "--output_path",
                &path(txt.clone())?,
                "--output_type",
                "TXT",
            ]),
        )?;
        let reconstruction = model::parse(&txt)?;
        if best.as_ref().is_none_or(
            |(_, _, r): &(PathBuf, String, noah_core::reconstruction::Reconstruction)| {
                reconstruction.views.len() > r.views.len()
            },
        ) {
            best = Some((dir, name, reconstruction));
        }
    }
    let (selected, name, reconstruction) = best.ok_or(
        "COLMAP não produziu modelo esparso; verifique sobreposição/textura e logs do mapper",
    )?;
    let snapshots: std::collections::HashSet<_> = job
        .manifest()
        .inputs
        .iter()
        .filter_map(|i| Path::new(&i.snapshot).file_name().and_then(|s| s.to_str()))
        .collect();
    if reconstruction
        .views
        .iter()
        .any(|v| !snapshots.contains(v.image_name.as_str()))
    {
        return Err("modelo referencia imagem fora do snapshot".into());
    }
    export_sparse(job, &name, &reconstruction)?;
    if dense {
        fs::create_dir(root.join("dense"))?;
        let workspace = path(root.join("dense"))?;
        job.step(
            "undistort",
            args(&[
                "image_undistorter",
                "--image_path",
                &images,
                "--input_path",
                &path(selected.clone())?,
                "--output_path",
                &workspace,
                "--output_type",
                "COLMAP",
                "--max_image_size",
                "1600",
            ]),
        )?;
        job.step(
            "patch_match",
            args(&[
                "patch_match_stereo",
                "--workspace_path",
                &workspace,
                "--workspace_format",
                "COLMAP",
                "--PatchMatchStereo.geom_consistency",
                "true",
            ]),
        )?;
        let fused = path(root.join("exports/dense.ply"))?;
        job.step(
            "fusion",
            args(&[
                "stereo_fusion",
                "--workspace_path",
                &workspace,
                "--workspace_format",
                "COLMAP",
                "--input_type",
                "geometric",
                "--output_path",
                &fused,
                "--StereoFusion.num_threads",
                "2",
            ]),
        )?;
        export_dense_preview(job)?;
    }
    if mesh {
        surface::mesh(
            job,
            if dense {
                surface::Method::PoissonDense
            } else {
                surface::Method::DelaunaySparse
            },
            &selected,
        )?;
    }
    job.succeed()
}

pub(crate) fn verify_engine(job: &mut Job) -> Result<EngineInfo> {
    job.step("version", args(&["--version"]))?;
    let version = String::from_utf8(read_bounded(&job.root().join("logs/00-version.stdout.log"), 8 * 1024 * 1024)?)?;
    let banner = version.lines().find(|line| line.contains("COLMAP "))
        .ok_or("não foi possível identificar a versão do COLMAP; verifique logs da versão")?;
    let family = if banner.contains("COLMAP 3.11.") { ColmapFamily::Legacy311 }
        else if banner.contains("COLMAP 4.3.") { ColmapFamily::Modern43 }
        else { return Err(format!("versão COLMAP não suportada: {}; suporte esperado: 3.11.x ou 4.3.x", banner.trim()).into()); };
    let cuda = banner.to_ascii_lowercase().contains("with cuda");
    job.set_engine_version(banner.trim().chars().take(4096).collect())?;
    Ok(EngineInfo { family, cuda })
}
pub(crate) fn export_sparse(
    job: &mut Job,
    name: &str,
    reconstruction: &noah_core::reconstruction::Reconstruction,
) -> Result<()> {
    let root = job.root().to_path_buf();
    fs::create_dir(root.join("exports"))?;
    write_new(
        &root.join("exports/sparse.ply"),
        &noah_storage::ply::encode(&reconstruction.cloud),
    )?;
    let cameras:Vec<_>=reconstruction.cameras.iter().map(|c|serde_json::json!({"id":c.id,"model":c.model,"width":c.width,"height":c.height,"parameters":c.parameters})).collect();
    let views:Vec<_>=reconstruction.views.iter().map(|v|serde_json::json!({"id":v.id,"camera_id":v.camera_id,"image_name":v.image_name,"world_to_camera":{"rotation_wxyz":v.rotation_wxyz,"translation":v.translation}})).collect();
    let export = serde_json::json!({"schema_version":1,"unit":"unknown","frame":"arbitrary-right-handed-sfm","source_run":job.manifest().run_id,"selected_model":name,"input_images":job.manifest().inputs.len(),"registered_images":views.len(),"point_ids":reconstruction.point_ids,"point_count":reconstruction.cloud.positions().len(),"cameras":cameras,"views":views});
    write_new(
        &root.join("exports/reconstruction.json"),
        &serde_json::to_vec_pretty(&export)?,
    )?;
    job.artifact("exports/sparse.ply", "sparse_point_cloud")?;
    job.artifact("exports/reconstruction.json", "cameras_and_poses")?;
    for file in ["cameras.txt", "images.txt", "points3D.txt"] {
        job.artifact(&format!("model-{name}/{file}"), "colmap_text_model")?;
    }
    Ok(())
}
pub(crate) fn export_dense_preview(job: &mut Job) -> Result<()> {
    let root = job.root().to_path_buf();
    let bytes = read_bounded(
        &controlled(&root, "exports/dense.ply")?,
        noah_storage::MAX_PLY_BYTES,
    )?;
    let cloud = noah_storage::colmap_ply::parse_oriented_cloud(&bytes)?;
    job.artifact("exports/dense.ply", "dense_point_cloud_colmap")?;
    let preview = noah_storage::ply::encode(&cloud);
    if preview.len() as u64 > noah_storage::MAX_PLY_BYTES {
        return Err("nuvem densa de visualização excede 64 MiB".into());
    }
    write_new(&root.join("exports/dense-view.ply"), &preview)?;
    job.artifact("exports/dense-view.ply", "dense_point_cloud_preview")
}

pub mod preparation;
