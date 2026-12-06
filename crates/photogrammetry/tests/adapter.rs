#![cfg(unix)]
use noah_photogrammetry::{Config, model, reconstruct};
use noah_pipeline::{Status, inspect};
use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf, time::Duration};
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            "noah-adapter-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
const CAMERAS: &str = "1 SIMPLE_RADIAL 800 600 700 400 300 0\n";
const IMAGES: &str =
    "1 1 0 0 0 0 0 0 1 0000.jpg\n400 300 1\n2 1 0 0 0 1 0 0 1 0001.jpg\n400 300 1\n";
const POINTS: &str = "1 1 2 3 255 0 0 0.2 1 0 2 0\n";
#[test]
fn parser_checks_camera_poses_points_and_references() {
    let t = Temp::new();
    fs::write(t.0.join("cameras.txt"), CAMERAS).unwrap();
    fs::write(t.0.join("images.txt"), IMAGES).unwrap();
    fs::write(t.0.join("points3D.txt"), POINTS).unwrap();
    let r = model::parse(&t.0).unwrap();
    assert_eq!(r.views.len(), 2);
    assert_eq!(r.cloud.positions(), &[[1., 2., 3.]]);
    for invalid in [
        IMAGES.replace("1 1 0 0 0", "1 2 0 0 0"),
        IMAGES.replace("1 0001.jpg", "99 0001.jpg"),
        IMAGES.replace("400 300 1", "NaN 300 1"),
        IMAGES.replace("0001.jpg", "../other.jpg"),
    ] {
        fs::write(t.0.join("images.txt"), invalid).unwrap();
        assert!(model::parse(&t.0).is_err());
    }
    fs::write(t.0.join("images.txt"), IMAGES).unwrap();
    fs::write(
        t.0.join("points3D.txt"),
        POINTS.replace("1 1 2 3", "1 NaN 2 3"),
    )
    .unwrap();
    assert!(model::parse(&t.0).is_err());
}
fn setup(t: &Temp, mode: &str) -> Config {
    let images = t.0.join("photos");
    fs::create_dir(&images).unwrap();
    for i in 0..3 {
        fs::write(images.join(format!("{i}.jpg")), b"\xff\xd8\xfftest").unwrap();
    }
    let script = format!(
        r#"#!/usr/bin/env python3
import pathlib,sys,struct
mode={mode:?}
a=sys.argv[1:]
if a in (['--help'],['--version']):
 print('COLMAP 3.11.1 test-double'+(' with CUDA' if mode=='dense' else ''));sys.exit()
def option(n):return pathlib.Path(a[a.index(n)+1])
if a[0]=='mapper' and mode!='missing':
 (option('--output_path')/'0').mkdir()
if a[0]=='model_converter' and a[a.index('--output_type')+1]=='BIN':
 p=option('--output_path')
 for name in ['cameras.bin','images.bin','points3D.bin']:(p/name).write_bytes(b'controlled-model')
if a[0]=='model_converter' and a[a.index('--output_type')+1]=='TXT':
 p=option('--output_path')
 (p/'cameras.txt').write_text({CAMERAS:?})
 (p/'images.txt').write_text({IMAGES:?})
 (p/'points3D.txt').write_text({POINTS:?} if mode!='bad' else 'invalid')
if a[0] in ['delaunay_mesher','poisson_mesher']:
 if mode!='no_mesh':
  mesh='ply\nformat ascii 1.0\nelement vertex 4\nproperty float x\nproperty float y\nproperty float z\nelement face 4\nproperty list uchar int vertex_indices\nend_header\n0 0 0\n1 0 0\n0 1 0\n0 0 1\n3 0 2 1\n3 0 1 3\n3 1 2 3\n3 2 0 3\n'
  if mode=='bad_mesh':mesh=mesh.replace('3 0 2 1','3 0 1 99')
  option('--output_path').write_text(mesh)
if a[0]=='stereo_fusion':
 header='ply\nformat binary_little_endian 1.0\nelement vertex 1\nproperty float x\nproperty float y\nproperty float z\nproperty float nx\nproperty float ny\nproperty float nz\nproperty uchar red\nproperty uchar green\nproperty uchar blue\nend_header\n'
 option('--output_path').write_bytes(header.encode()+struct.pack('<6f3B',1,2,3,0,0,1,255,0,0))
"#
    );
    let engine = t.0.join("engine.py");
    fs::write(&engine, script).unwrap();
    fs::set_permissions(&engine, fs::Permissions::from_mode(0o755)).unwrap();
    Config {
        engine,
        images,
        output: t.0.join("run"),
        dense: mode == "dense",
        mesh: false,
        timeout: Duration::from_secs(3),
    }
}
#[test]
fn adapter_exports_sparse_and_dense_with_controlled_engine() {
    for mode in ["sparse", "dense"] {
        let t = Temp::new();
        let config = setup(&t, mode);
        let out = config.output.clone();
        reconstruct(config).unwrap();
        let m = inspect(&out).unwrap();
        assert_eq!(m.status, Status::Succeeded);
        assert!(out.join("exports/reconstruction.json").exists());
        let cloud =
            noah_storage::ply::parse(&fs::read(out.join("exports/sparse.ply")).unwrap()).unwrap();
        assert_eq!(cloud.positions(), &[[1., 2., 3.]]);
        if mode == "dense" {
            assert!(out.join("exports/dense.ply").exists());
        }
    }
}
#[test]
fn zero_exit_without_valid_outputs_is_failure() {
    for mode in ["missing", "bad"] {
        let t = Temp::new();
        let config = setup(&t, mode);
        let out = config.output.clone();
        assert!(reconstruct(config).is_err());
        let m = inspect(&out).unwrap();
        assert_eq!(m.status, Status::Failed);
        assert!(m.diagnostic.is_some());
    }
}

#[test]
fn surfaces_and_derivations_use_registered_data_and_preserve_parent() {
    use noah_photogrammetry::surface::{self, Method};
    for dense in [false, true] {
        let t = Temp::new();
        let mut config = setup(&t, if dense { "dense" } else { "sparse" });
        config.mesh = true;
        let engine = config.engine.clone();
        let root = config.output.clone();
        reconstruct(config).unwrap();
        let original = fs::read(root.join("run.json")).unwrap();
        let info: serde_json::Value =
            serde_json::from_slice(&fs::read(root.join("exports/mesh.metadata.json")).unwrap())
                .unwrap();
        assert_eq!(info["face_count"], 4);
        assert_eq!(info["textured"], false);
        assert!(
            inspect(&root)
                .unwrap()
                .artifacts
                .iter()
                .any(|a| a.path == "exports/mesh.obj")
        );
        if dense {
            assert!(root.join("exports/solid.obj").is_file());
            assert!(inspect(&root).unwrap().artifacts.iter().any(|a| {
                a.path == "exports/solid.obj" && a.kind == "watertight_solid_obj"
            }));
            let solid = noah_storage::obj::parse(&fs::read(root.join("exports/solid.obj")).unwrap()).unwrap();
            assert_eq!(solid.triangles().len(), 4);
        } else {
            assert!(!root.join("exports/solid.obj").exists());
        }
        if dense {
            let cloud =
                noah_storage::ply::parse(&fs::read(root.join("exports/dense-view.ply")).unwrap())
                    .unwrap();
            assert_eq!(cloud.positions(), &[[1., 2., 3.]]);
        }
        let output = t.0.join("derived");
        surface::from_run(surface::Config {
            source: root.clone(),
            output: output.clone(),
            engine,
            method: if dense {
                Method::PoissonDense
            } else {
                Method::DelaunaySparse
            },
            timeout: Duration::from_secs(3),
        })
        .unwrap();
        let m = inspect(&output).unwrap();
        assert_eq!(m.status, Status::Succeeded);
        assert!(
            !m.steps
                .iter()
                .any(|s| s.name == "features" || s.name == "matching" || s.name == "mapping")
        );
        assert!(m.steps.iter().any(|s| s.name == "restore_model"));
        assert!(m.parameters.contains_key("parent_run"));
        assert_eq!(fs::read(root.join("run.json")).unwrap(), original);
    }
}
#[test]
fn invalid_surfaces_do_not_mask_sparse_and_poisons_are_not_inferred() {
    use noah_photogrammetry::surface::{self, Method};
    for mode in ["no_mesh", "bad_mesh"] {
        let t = Temp::new();
        let mut c = setup(&t, mode);
        c.mesh = true;
        let out = c.output.clone();
        reconstruct(c).unwrap_err();
        let m = inspect(&out).unwrap();
        assert_eq!(m.status, Status::Failed);
        assert!(m.artifacts.iter().any(|a| a.path == "exports/sparse.ply"));
        assert!(!m.artifacts.iter().any(|a| a.path == "exports/mesh.obj"));
    }
    let t = Temp::new();
    let c = setup(&t, "sparse");
    let root = c.output.clone();
    let engine = c.engine.clone();
    reconstruct(c).unwrap();
    let out = t.0.join("unsupported");
    assert!(
        surface::from_run(surface::Config {
            source: root.clone(),
            output: out.clone(),
            engine: engine.clone(),
            method: Method::PoissonDense,
            timeout: Duration::from_secs(3)
        })
        .is_err()
    );
    assert!(!out.exists());
    fs::write(root.join("model-0/points3D.txt"), "tampered").unwrap();
    assert!(
        surface::from_run(surface::Config {
            source: root,
            output: out.clone(),
            engine,
            method: Method::DelaunaySparse,
            timeout: Duration::from_secs(3)
        })
        .is_err()
    );
    assert!(!out.exists());
}

#[test]
fn cleaned_model_keeps_ids_and_observation_positions_and_removes_stale_links() {
    let t = Temp::new();
    fs::write(t.0.join("cameras.txt"), CAMERAS).unwrap();
    let images = "1 1 0 0 0 0 0 0 1 0000.jpg\n10 20 1 30 40 2 50 60 3\n2 1 0 0 0 1 0 0 1 0001.jpg\n10 20 1 30 40 2 50 60 3\n";
    let points =
        "1 0 0 0 255 0 0 0.1 1 0 2 0\n2 1 0 0 0 255 0 0.1 1 1 2 1\n3 0 1 0 0 0 255 0.1 1 2 2 2\n";
    fs::write(t.0.join("images.txt"), images).unwrap();
    fs::write(t.0.join("points3D.txt"), points).unwrap();
    model::filter_points(&t.0, &[1, 3].into_iter().collect()).unwrap();
    let r = model::parse(&t.0).unwrap();
    assert_eq!(r.point_ids, vec![1, 3]);
    let result = fs::read_to_string(t.0.join("images.txt")).unwrap();
    assert!(result.contains("10 20 1 30 40 -1 50 60 3"));
    let result = fs::read_to_string(t.0.join("points3D.txt")).unwrap();
    assert!(result.contains("1 2 2 2"));
    assert!(!result.lines().any(|l| l.starts_with("2 ")));
}

#[test]
fn clean_revision_derives_surface_with_provenance_and_rejects_tamper() {
    use noah_photogrammetry::surface::{self, Method};
    use noah_storage::cloud_revision::{self, SourceRef};
    let t = Temp::new();
    let config = setup(&t, "sparse");
    let root = config.output.clone();
    let engine = config.engine.clone();
    let points =
        "1 0 0 0 255 0 0 0.1 1 0 2 0\n2 1 0 0 0 255 0 0.1 1 1 2 1\n3 0 1 0 0 0 255 0.1 1 2 2 2\n";
    let images = "1 1 0 0 0 0 0 0 1 0000.jpg\n10 20 1 30 40 2 50 60 3\n2 1 0 0 0 1 0 0 1 0001.jpg\n10 20 1 30 40 2 50 60 3\n";
    let script = fs::read_to_string(&engine)
        .unwrap()
        .replace(&format!("{POINTS:?}"), &format!("{points:?}"))
        .replace(&format!("{IMAGES:?}"), &format!("{images:?}"));
    fs::write(&engine, script).unwrap();
    reconstruct(config).unwrap();
    let manifest = inspect(&root).unwrap();
    let hash = noah_pipeline::hash_file(&root.join("run.json"), 64 * 1024 * 1024)
        .unwrap()
        .0;
    let cloud = model::parse(&root.join("model-0")).unwrap().cloud;
    let source = SourceRef {
        path: root.clone(),
        kind: "run".into(),
        sha256: hash.clone(),
        item_id: format!("run:{}", manifest.run_id),
        unit: "unknown".into(),
        frame: "sfm".into(),
    };
    let revision = t.0.join("clean");
    cloud_revision::create(&revision, source, &cloud, vec![0, 2], vec![]).unwrap();
    let output = t.0.join("surface");
    let cfg = |output| surface::Config {
        source: root.clone(),
        engine: engine.clone(),
        output,
        method: Method::DelaunaySparse,
        timeout: Duration::from_secs(3),
    };
    surface::from_clean_revision(cfg(output.clone()), &revision).unwrap();
    assert_eq!(
        model::parse(&output.join("model-0")).unwrap().point_ids,
        vec![1, 3]
    );
    assert!(
        fs::read_to_string(output.join("model-0/images.txt"))
            .unwrap()
            .contains("30 40 -1")
    );
    assert_eq!(
        hash,
        noah_pipeline::hash_file(&root.join("run.json"), 64 * 1024 * 1024)
            .unwrap()
            .0
    );
    let m = inspect(&output).unwrap();
    assert!(
        m.artifacts
            .iter()
            .any(|a| a.kind == "cleaned_sparse_selection")
    );
    assert!(!m.steps.iter().any(|s| s.name == "mapping"));
    fs::write(revision.join("cloud.ply"), b"tampered").unwrap();
    let bad = t.0.join("rejected");
    assert!(surface::from_clean_revision(cfg(bad.clone()), &revision).is_err());
    assert!(!bad.exists());
}

#[test]
fn refinement_adds_unique_images_traces_parent_and_preserves_sources() {
    let t = Temp::new();
    let config = setup(&t, "sparse");
    let root = config.output.clone();
    let engine = config.engine.clone();
    reconstruct(config).unwrap();
    let original = fs::read(root.join("run.json")).unwrap();
    let extras = t.0.join("additional");
    fs::create_dir(&extras).unwrap();
    fs::write(extras.join("duplicate.jpg"), b"\xff\xd8\xfftest").unwrap();
    fs::write(extras.join("new-a.jpg"), b"\xff\xd8\xffnew-a").unwrap();
    fs::write(extras.join("new-b.jpg"), b"\xff\xd8\xffnew-b").unwrap();
    let out = t.0.join("revised");
    noah_photogrammetry::refinement::refine(
        &root,
        Config {
            images: extras.clone(),
            engine: engine.clone(),
            output: out.clone(),
            dense: false,
            mesh: false,
            timeout: Duration::from_secs(3),
        },
    )
    .unwrap();
    let m = inspect(&out).unwrap();
    assert_eq!(m.inputs.len(), 3);
    assert_eq!(m.parameters["new_unique_images"], "2");
    assert_eq!(m.parameters["duplicate_images_ignored"], "1");
    assert!(
        m.artifacts
            .iter()
            .any(|a| a.kind == "capture_revision_provenance")
    );
    assert_eq!(fs::read(root.join("run.json")).unwrap(), original);
    assert_eq!(fs::read(out.join("parent-run.json")).unwrap(), original);
    let only_duplicates = t.0.join("duplicates");
    fs::create_dir(&only_duplicates).unwrap();
    fs::write(only_duplicates.join("old.jpg"), b"\xff\xd8\xfftest").unwrap();
    let rejected = t.0.join("rejected");
    assert!(
        noah_photogrammetry::refinement::refine(
            &root,
            Config {
                images: only_duplicates,
                engine,
                output: rejected.clone(),
                dense: false,
                mesh: false,
                timeout: Duration::from_secs(3)
            }
        )
        .is_err()
    );
    assert!(!rejected.exists());
}

#[test]
fn colmap_311_resource_options_are_recorded_in_manifest() {
    let t = Temp::new();
    let config = setup(&t, "sparse");
    let out = config.output.clone();
    noah_photogrammetry::reconstruct_with_options(
        config,
        noah_photogrammetry::ColmapOptions {
            feature_extraction_threads: 3,
            feature_matching_threads: 1,
            max_num_features: Some(8192),
            gpu: noah_photogrammetry::GpuMode::Cpu,
        },
    ).unwrap();
    let manifest = inspect(&out).unwrap();
    assert_eq!(manifest.parameters.get("feature_extraction_threads").map(String::as_str), Some("3"));
    assert_eq!(manifest.parameters.get("feature_matching_threads").map(String::as_str), Some("1"));
    assert_eq!(manifest.parameters.get("max_num_features").map(String::as_str), Some("8192"));
}

#[test]
fn colmap_43_uses_feature_extraction_and_matching_options() {
    let t = Temp::new();
    let config = setup(&t, "sparse");
    let engine = config.engine.clone();
    let script = fs::read_to_string(&engine).unwrap()
        .replace("COLMAP 3.11.1 test-double", "COLMAP 4.3.0.dev0 (with CUDA)")
        .replace("if a[0]=='mapper' and mode!='missing':", "if a[0]=='feature_extractor':\n assert '--FeatureExtraction.use_gpu' in a\n assert '--FeatureExtraction.num_threads' in a\nif a[0]=='exhaustive_matcher':\n assert '--FeatureMatching.use_gpu' in a\n assert '--FeatureMatching.num_threads' in a\nif a[0]=='mapper' and mode!='missing':");
    fs::write(&engine, script).unwrap();
    let out = config.output.clone();
    noah_photogrammetry::reconstruct_with_options(config, noah_photogrammetry::ColmapOptions::default()).unwrap();
    let manifest = inspect(&out).unwrap();
    assert_eq!(manifest.status, Status::Succeeded);
    assert!(manifest.engine_version.as_deref().unwrap_or_default().contains("COLMAP 4.3.0.dev0"));
}
