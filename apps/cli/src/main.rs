use noah_core::ObjectId;
use noah_geometry::{Transform, UnitState};
use noah_storage::{Result, StoredProject};
use std::{env, path::Path, process::ExitCode};

const HELP: &str = "NOAH 2.0 — E1/E2 local\n\
create <projeto> <nome>\n\
import <projeto> <arquivo.ply> <nome> --frame z-up [--unit unknown|m|mm]\n\
transform <projeto> <object-id> <tx> <ty> <tz> <rx> <ry> <rz> <escala>\n\
inspect <projeto>\n\
validate <projeto>\n\
export <projeto> <object-id> <novo.ply>\n\
reconstruct <fotos> <novo-run> --colmap <executável> [--dense] [--mesh] [--gpu auto|cpu|cuda] [--timeout <segundos>] [--matching-threads <n>] [--extraction-threads <n>] [--max-features <n>]\n\
mesh-from-run <run> <novo-run> --colmap <executável> [--poisson] [--timeout <segundos>]\n\
photos-audit <fotos>\n\
photos-prepare <fotos> <novo-preparo> [--max-size <pixels>]\n\
cloud-clean <fonte.ply-ou-run> <nova-revisao> --sor <k> <sigma> | --radius <raio> <min-vizinhos>\n\
mesh-from-clean <revisao-limpa> <novo-run> --colmap <executável>\n\
refine-run <pai> <fotos-adicionais> <novo-run> --colmap <executável> [--mesh]\n\
compare-runs <anterior> <atual> <novo-relatorio.json> [--threshold <u-referencia>]\n\
run-inspect <run>\n\
run-cancel <run>\n\
Ângulos em radianos, Euler XYZ; transform substitui a transformação da instância.\n\
Um escritor por projeto. Export aplica transformação; PLY não transporta unidade/frame.";
fn object_id(text: &str) -> Result<ObjectId> {
    if text.len() != 32 {
        return Err("object-id exige 32 dígitos hexadecimais".into());
    }
    Ok(ObjectId(u128::from_str_radix(text, 16)?))
}
fn run(args: &[String]) -> Result<()> {
    if args.is_empty() || args == ["--help"] || args == ["help"] {
        println!("{HELP}");
        return Ok(());
    }
    match args[0].as_str() {
        "refine-run" if args.len() == 6 || args.len() == 7 => {
            if args[4] != "--colmap" || args.len() == 7 && args[6] != "--mesh" {
                return Err("use --colmap executável [--mesh]".into());
            }
            noah_photogrammetry::refinement::refine(
                Path::new(&args[1]),
                noah_photogrammetry::Config {
                    images: args[2].clone().into(),
                    output: args[3].clone().into(),
                    engine: args[5].clone().into(),
                    dense: false,
                    mesh: args.len() == 7,
                    timeout: std::time::Duration::from_secs(600),
                },
            )?;
            println!("nova revisão em {}", args[3]);
        }
        "compare-runs" if args.len() == 4 || args.len() == 6 => {
            let threshold = if args.len() == 6 {
                if args[4] != "--threshold" {
                    return Err("opção inválida".into());
                }
                args[5].parse()?
            } else {
                0.
            };
            let c = noah_photogrammetry::comparison::compare(
                Path::new(&args[1]),
                Path::new(&args[2]),
                threshold,
            )?;
            noah_photogrammetry::comparison::save(&c, Path::new(&args[3]))?;
            println!(
                "{} câmeras comuns; RMS atual→anterior={} u. de referência; relatório salvo",
                c.report.registration.common_images, c.report.updated_to_reference.rms
            );
        }
        "photos-audit" if args.len() == 2 => {
            let audit = noah_photogrammetry::preparation::analyze(Path::new(&args[1]))?;
            println!("{}", serde_json::to_string_pretty(&audit)?);
        }
        "photos-prepare" if args.len() == 3 || args.len() == 5 => {
            let max = if args.len() == 5 {
                if args[3] != "--max-size" {
                    return Err("opção inválida".into());
                }
                args[4].parse()?
            } else {
                0
            };
            let audit = noah_photogrammetry::preparation::analyze(Path::new(&args[1]))?;
            noah_photogrammetry::preparation::prepare(
                &audit,
                &vec![true; audit.photos.len()],
                max,
                Path::new(&args[2]),
            )?;
            println!(
                "fotos preparadas em {}/images; decisões em preparation.json",
                args[2]
            );
        }
        "cloud-clean" if args.len() == 6 => {
            let (source, items) = noah_workspace::load_sparse_source(Path::new(&args[1]), 0)?;
            if items.len() != 1 {
                return Err("limpeza CLI requer uma única nuvem".into());
            }
            let item = &items[0];
            let noah_workspace::Geometry::Points(cloud) = item.geometry.as_ref() else {
                return Err("abra a nuvem sparse do run; fonte com malha não é nuvem".into());
            };
            let active = vec![true; cloud.positions().len()];
            let (remove, recipe) = match args[3].as_str() {
                "--sor" => {
                    let k = args[4].parse()?;
                    let sigma = args[5].parse()?;
                    (
                        noah_geometry::cleaning::statistical(cloud, &active, k, sigma)?,
                        serde_json::json!({"operation":"statistical","k":k,"sigma":sigma}),
                    )
                }
                "--radius" => {
                    let radius = args[4].parse()?;
                    let n = args[5].parse()?;
                    (
                        noah_geometry::cleaning::radius(cloud, &active, radius, n)?,
                        serde_json::json!({"operation":"radius","radius":radius,"min_neighbours":n}),
                    )
                }
                _ => return Err("use --sor k sigma ou --radius raio min-vizinhos".into()),
            };
            let indices = remove
                .iter()
                .enumerate()
                .filter_map(|(i, &r)| (!r).then_some(i))
                .collect();
            let source = noah_storage::cloud_revision::SourceRef {
                path: source.path,
                kind: serde_json::to_value(source.kind)?
                    .as_str()
                    .ok_or("tipo inválido")?
                    .into(),
                sha256: source.sha256,
                item_id: item.id.clone(),
                unit: item.unit.clone(),
                frame: item.frame.clone(),
            };
            noah_storage::cloud_revision::create(
                Path::new(&args[2]),
                source,
                cloud,
                indices,
                vec![recipe],
            )?;
            println!(
                "revisão salva; {} / {} pontos removidos",
                remove.iter().filter(|&&v| v).count(),
                remove.len()
            );
        }
        "mesh-from-clean" if args.len() == 5 && args[3] == "--colmap" => {
            let (source, _) = noah_storage::cloud_revision::run_selection(Path::new(&args[1]))?;
            noah_photogrammetry::surface::from_clean_revision(
                noah_photogrammetry::surface::Config {
                    source: source.path,
                    output: args[2].clone().into(),
                    engine: args[4].clone().into(),
                    method: noah_photogrammetry::surface::Method::DelaunaySparse,
                    timeout: std::time::Duration::from_secs(600),
                },
                Path::new(&args[1]),
            )?;
            println!(
                "superfície da revisão limpa em {}/exports/mesh.obj",
                args[2]
            );
        }
        "reconstruct" if args.len() >= 5 => {
            if args[3] != "--colmap" {
                return Err("declare --colmap <executável local>".into());
            }
            let mut dense = false;
            let mut mesh = false;
            let mut timeout = 600u64;
            let mut matching_threads = 1u32;
            let mut extraction_threads = 2u32;
            let mut max_features = None;
            let mut gpu = noah_photogrammetry::GpuMode::Auto;
            let mut i = 5;
            while i < args.len() {
                match args[i].as_str() {
                    "--mesh" if !mesh => {
                        mesh = true;
                        i += 1;
                    }
                    "--dense" if !dense => {
                        dense = true;
                        i += 1;
                    }
                    "--timeout" if i + 1 < args.len() => {
                        timeout = args[i + 1].parse()?;
                        i += 2;
                    }
                    "--matching-threads" if i + 1 < args.len() => {
                        matching_threads = args[i + 1].parse()?;
                        i += 2;
                    }
                    "--extraction-threads" if i + 1 < args.len() => {
                        extraction_threads = args[i + 1].parse()?;
                        i += 2;
                    }
                    "--max-features" if i + 1 < args.len() => {
                        max_features = Some(args[i + 1].parse()?);
                        i += 2;
                    }
                    "--gpu" if i + 1 < args.len() => {
                        gpu = match args[i + 1].as_str() {
                            "auto" => noah_photogrammetry::GpuMode::Auto,
                            "cpu" => noah_photogrammetry::GpuMode::Cpu,
                            "cuda" => noah_photogrammetry::GpuMode::Cuda,
                            _ => return Err("--gpu aceita auto, cpu ou cuda".into()),
                        };
                        i += 2;
                    }
                    _ => return Err("opção de reconstrução inválida".into()),
                }
            }
            noah_photogrammetry::reconstruct_with_options(
                noah_photogrammetry::Config {
                    engine: args[4].clone().into(),
                    images: args[1].clone().into(),
                    output: args[2].clone().into(),
                    dense,
                    mesh,
                    timeout: std::time::Duration::from_secs(timeout),
                },
                noah_photogrammetry::ColmapOptions {
                    feature_extraction_threads: extraction_threads,
                    feature_matching_threads: matching_threads,
                    max_num_features: max_features,
                    gpu,
                },
            )?;
            println!("run concluído; exports em {}/exports", args[2]);
        }
        "mesh-from-run" if args.len() >= 5 => {
            if args[3] != "--colmap" {
                return Err("declare --colmap <executável local>".into());
            }
            let mut method = noah_photogrammetry::surface::Method::DelaunaySparse;
            let mut timeout = 600;
            let mut i = 5;
            while i < args.len() {
                match args[i].as_str() {
                    "--poisson"
                        if method == noah_photogrammetry::surface::Method::DelaunaySparse =>
                    {
                        method = noah_photogrammetry::surface::Method::PoissonDense;
                        i += 1;
                    }
                    "--timeout" if i + 1 < args.len() => {
                        timeout = args[i + 1].parse()?;
                        i += 2;
                    }
                    _ => return Err("opção de malha inválida".into()),
                }
            }
            noah_photogrammetry::surface::from_run(noah_photogrammetry::surface::Config {
                source: args[1].clone().into(),
                output: args[2].clone().into(),
                engine: args[4].clone().into(),
                method,
                timeout: std::time::Duration::from_secs(timeout),
            })?;
            println!("superfície concluída; OBJ em {}/exports/mesh.obj", args[2]);
        }
        "run-inspect" if args.len() == 2 => {
            let manifest = noah_pipeline::inspect(Path::new(&args[1]))?;
            println!(
                "run_id={} status={:?} images={} steps={} artifacts={} engine={:?} diagnostic={:?}",
                manifest.run_id,
                manifest.status,
                manifest.inputs.len(),
                manifest.steps.len(),
                manifest.artifacts.len(),
                manifest.engine_version,
                manifest.diagnostic
            );
            for step in manifest.steps {
                println!(
                    "step={} status={:?} exit={:?} signal={:?} diagnostic={:?} stdout={} stderr={}\n{}",
                    step.name,
                    step.status,
                    step.exit_code,
                    step.exit_signal,
                    step.diagnostic,
                    step.stdout,
                    step.stderr,
                    step.stderr_tail
                );
            }
        }
        "run-cancel" if args.len() == 2 => {
            noah_pipeline::cancel(Path::new(&args[1]))?;
            println!("cancelamento solicitado");
        }
        "create" if args.len() == 3 => {
            let stored = StoredProject::create(Path::new(&args[1]), args[2].clone())?;
            println!("project_id={:032x}", stored.project().id.0);
        }
        "import" if args.len() == 6 || args.len() == 8 => {
            if args[4] != "--frame" || args[5] != "z-up" {
                return Err("declare --frame z-up; PLY não informa o referencial".into());
            }
            let unit = if args.len() == 8 {
                if args[6] != "--unit" {
                    return Err("esperado --unit unknown|m|mm".into());
                }
                match args[7].as_str() {
                    "unknown" => UnitState::Unknown,
                    "m" => UnitState::Metre,
                    "mm" => UnitState::Millimetre,
                    _ => return Err("unidade não suportada".into()),
                }
            } else {
                UnitState::Unknown
            };
            let mut stored = StoredProject::open(Path::new(&args[1]))?;
            let id = stored.import(Path::new(&args[2]), args[3].clone(), unit)?;
            println!("object_id={:032x}", id.0);
        }
        "transform" if args.len() == 10 => {
            let mut values = [0.; 7];
            for (v, text) in values.iter_mut().zip(&args[3..]) {
                *v = text.parse()?;
            }
            let t = Transform::from_euler(
                [values[0], values[1], values[2]],
                [values[3], values[4], values[5]],
                values[6],
            )?;
            StoredProject::open(Path::new(&args[1]))?.transform(object_id(&args[2])?, t)?;
            println!("transformação salva");
        }
        "inspect" if args.len() == 2 => {
            let stored = StoredProject::open(Path::new(&args[1]))?;
            let p = stored.project();
            println!(
                "NOAH 2.0 schema=1 project_id={:032x} name={:?} objects={} assets={}",
                p.id.0,
                p.name,
                p.objects().len(),
                p.assets().len()
            );
            for object in p.objects() {
                let asset = p
                    .assets()
                    .iter()
                    .find(|a| a.id == object.asset_id)
                    .ok_or("asset ausente")?;
                println!(
                    "object_id={:032x} name={:?} asset_id={:032x} points={} unit={:?} frame={:?} translation={:?} rotation={:?} scale={}",
                    object.id.0,
                    object.name,
                    asset.id.0,
                    asset.cloud.positions().len(),
                    asset.unit,
                    asset.frame,
                    object.transform.translation(),
                    object.transform.rotation(),
                    object.transform.scale()
                );
            }
        }
        "validate" if args.len() == 2 => {
            StoredProject::open(Path::new(&args[1]))?;
            println!("projeto válido: schema, referências, geometria e hashes conferidos");
        }
        "export" if args.len() == 4 => {
            StoredProject::open(Path::new(&args[1]))?
                .export(object_id(&args[2])?, Path::new(&args[3]))?;
            println!(
                "PLY exportado; unidade e referencial devem acompanhar o arquivo separadamente"
            );
        }
        _ => return Err(format!("comando ou argumentos inválidos\n{HELP}").into()),
    }
    Ok(())
}
fn main() -> ExitCode {
    match run(&env::args().skip(1).collect::<Vec<_>>()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("NOAH: {error}");
            ExitCode::FAILURE
        }
    }
}
