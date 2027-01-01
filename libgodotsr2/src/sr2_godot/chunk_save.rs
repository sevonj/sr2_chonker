use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use v_types::{Chunk, ChunkGeometry, VolitionError};

static STAGING_COUNTER: AtomicU64 = AtomicU64::new(0);

struct StagingDir(PathBuf);

impl Drop for StagingDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct SaveAction {
    target: PathBuf,
    staged: Option<PathBuf>,
    backup: Option<PathBuf>,
}

/// Serializes the document without implicitly replacing its parsed geometry.
/// Geometry edits must be marked explicitly before their serialized bytes are used.
pub(crate) fn data_for_save(data: &Chunk, geometry: &ChunkGeometry, geometry_dirty: bool) -> Chunk {
    let mut output = data.clone();
    if geometry_dirty {
        output.static_geom = geometry.to_bytes();
    }
    output
}

/// Writes a chunk and its companion set without exposing partially staged output.
/// Existing target companions are removed when the current source does not have them.
pub(crate) fn write_chunk_set(
    data: &Chunk,
    output: &Path,
    source_companions: &[PathBuf; 3],
    target_companions: &[PathBuf; 3],
) -> Result<(), VolitionError> {
    if output.extension().and_then(|extension| extension.to_str()) != Some("chunk_pc") {
        return Err(VolitionError::UnexpectedValue {
            desc: "Chunk output must use the .chunk_pc extension",
            got: 0,
        });
    }

    let parent = match output.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let staging = create_staging_dir(parent)?;
    stage_and_commit(
        data,
        output,
        source_companions,
        target_companions,
        &staging.0,
    )
}

fn create_staging_dir(parent: &Path) -> Result<StagingDir, VolitionError> {
    for _ in 0..100 {
        let id = STAGING_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = parent.join(format!(".chonker-save-{}-{id}", std::process::id()));
        match fs::create_dir(&path) {
            Ok(()) => return Ok(StagingDir(path)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.into()),
        }
    }
    Err(VolitionError::UnexpectedValue {
        desc: "Could not allocate a temporary save directory",
        got: 0,
    })
}

fn stage_and_commit(
    data: &Chunk,
    output: &Path,
    source_companions: &[PathBuf; 3],
    target_companions: &[PathBuf; 3],
    staging: &Path,
) -> Result<(), VolitionError> {
    let chunk_staging = staging.join("chunk");
    fs::write(&chunk_staging, data.to_bytes())?;
    let mut actions = vec![SaveAction {
        target: output.to_path_buf(),
        staged: Some(chunk_staging),
        backup: None,
    }];

    for index in 0..3 {
        let source = &source_companions[index];
        let target = &target_companions[index];
        if source.exists() {
            let staged = staging.join(format!("companion-{index}"));
            fs::copy(source, &staged)?;
            actions.push(SaveAction {
                target: target.clone(),
                staged: Some(staged),
                backup: None,
            });
        } else if source != target && target.exists() {
            // Save As mirrors the current companion set; do not leave stale
            // companions from an earlier file at the destination basename.
            actions.push(SaveAction {
                target: target.clone(),
                staged: None,
                backup: None,
            });
        }
    }

    commit_actions(&mut actions, staging)
}

fn commit_actions(actions: &mut [SaveAction], staging: &Path) -> Result<(), VolitionError> {
    for action in actions.iter() {
        if action.target.exists() && !action.target.is_file() {
            return Err(VolitionError::UnexpectedValue {
                desc: "Chunk output target is not a regular file",
                got: 0,
            });
        }
    }

    if let Err(error) = backup_targets(actions, staging) {
        restore_backups(actions);
        return Err(error);
    }

    let result = install_targets(actions);
    if result.is_err() {
        rollback_installed(actions);
    }
    result
}

fn backup_targets(actions: &mut [SaveAction], staging: &Path) -> Result<(), VolitionError> {
    for (index, action) in actions.iter_mut().enumerate() {
        if !action.target.exists() {
            continue;
        }
        let backup = staging.join(format!("backup-{index}"));
        fs::rename(&action.target, &backup)?;
        action.backup = Some(backup);
    }
    Ok(())
}

fn install_targets(actions: &[SaveAction]) -> Result<(), VolitionError> {
    for action in actions {
        if let Some(staged) = &action.staged {
            fs::rename(staged, &action.target)?;
        }
    }
    Ok(())
}

fn rollback_installed(actions: &[SaveAction]) {
    for action in actions.iter().rev() {
        if action.staged.is_none() {
            continue;
        }
        match fs::remove_file(&action.target) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => eprintln!(
                "Could not roll back chunk output {}: {error}",
                action.target.display()
            ),
        }
    }
    restore_backups(actions);
}

fn restore_backups(actions: &[SaveAction]) {
    for action in actions.iter().rev() {
        let Some(backup) = &action.backup else {
            continue;
        };
        if !backup.exists() {
            continue;
        }
        if let Err(error) = fs::rename(backup, &action.target) {
            eprintln!(
                "Could not restore chunk output {}: {error}",
                action.target.display()
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestDir(PathBuf);

    impl TestDir {
        fn new(label: &str) -> Self {
            let id = STAGING_COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "godotsr2-chunk-save-{label}-{}-{id}",
                std::process::id()
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn join(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn fixture() -> Chunk {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../project/tests/fixtures/synthetic_chunk.chunk_pc");
        let bytes = fs::read(path).unwrap();
        Chunk::from_bytes(&bytes).unwrap()
    }

    fn companions(path: &Path) -> [PathBuf; 3] {
        [
            path.with_extension("g_chunk_pc"),
            path.with_extension("peg_pc"),
            path.with_extension("g_peg_pc"),
        ]
    }

    #[test]
    fn light_only_save_preserves_non_light_blocks_and_header() {
        let data = fixture();
        let mut edited = data.clone();
        edited.lights = Some(b"edited light block".to_vec());
        let dir = TestDir::new("preserve");
        let output = dir.join("output.chunk_pc");

        write_chunk_set(
            &edited,
            &output,
            &companions(&dir.join("source.chunk_pc")),
            &companions(&output),
        )
        .unwrap();

        let written = fs::read(output).unwrap();
        let reparsed = Chunk::from_bytes(&written).unwrap();
        assert_eq!(reparsed.static_geom, data.static_geom);
        assert_eq!(reparsed.lights, edited.lights);
        assert_eq!(reparsed.player_starts, data.player_starts);
        assert_eq!(reparsed.mckh, data.mckh);
        assert_eq!(reparsed.dtnc, data.dtnc);
        assert_eq!(reparsed.ltnc, data.ltnc);
        assert_eq!(reparsed.mopp, data.mopp);
        assert_eq!(reparsed.block_22, data.block_22);
        assert_eq!(reparsed.block_25, data.block_25);
        assert_eq!(reparsed.extra_blocks, data.extra_blocks);
        assert_eq!(reparsed.header.to_bytes(), data.header.to_bytes());
    }

    #[test]
    fn geometry_serialization_is_explicit() {
        let data = fixture();
        let mut geometry = data.static_geometry().unwrap();
        geometry.texture_names.push("new_texture".to_string());

        let light_only = data_for_save(&data, &geometry, false);
        assert_eq!(light_only.static_geom, data.static_geom);

        let with_geometry_edit = data_for_save(&data, &geometry, true);
        assert_ne!(with_geometry_edit.static_geom, data.static_geom);
        let reparsed = ChunkGeometry::from_bytes(&with_geometry_edit.static_geom, 0)
            .unwrap()
            .0;
        assert!(reparsed.texture_names.contains(&"new_texture".to_string()));

        let next_light_only = data_for_save(&with_geometry_edit, &geometry, false);
        assert_eq!(next_light_only.static_geom, with_geometry_edit.static_geom);
    }

    #[test]
    fn failed_companion_copy_leaves_existing_output_untouched() {
        let data = fixture();
        let dir = TestDir::new("rollback");
        let output = dir.join("output.chunk_pc");
        let target_companions = companions(&output);
        fs::write(&output, b"old chunk").unwrap();
        fs::write(&target_companions[0], b"old gpu").unwrap();
        fs::write(&target_companions[1], b"old peg").unwrap();

        let source_companions = companions(&dir.join("source.chunk_pc"));
        fs::create_dir(&source_companions[0]).unwrap();
        let result = write_chunk_set(&data, &output, &source_companions, &target_companions);

        assert!(result.is_err());
        assert_eq!(fs::read(&output).unwrap(), b"old chunk");
        assert_eq!(fs::read(&target_companions[0]).unwrap(), b"old gpu");
        assert_eq!(fs::read(&target_companions[1]).unwrap(), b"old peg");
    }

    #[test]
    fn save_as_uses_the_latest_companion_source() {
        let data = fixture();
        let dir = TestDir::new("chained");
        let first = dir.join("first.chunk_pc");
        let second = dir.join("second.chunk_pc");
        let third = dir.join("third.chunk_pc");
        fs::write(first.with_extension("g_chunk_pc"), b"gpu-v1").unwrap();
        fs::write(first.with_extension("peg_pc"), b"peg-v1").unwrap();

        write_chunk_set(&data, &first, &companions(&first), &companions(&first)).unwrap();
        write_chunk_set(&data, &second, &companions(&first), &companions(&second)).unwrap();
        fs::write(second.with_extension("g_chunk_pc"), b"gpu-v2").unwrap();
        write_chunk_set(&data, &third, &companions(&second), &companions(&third)).unwrap();

        assert_eq!(
            fs::read(third.with_extension("g_chunk_pc")).unwrap(),
            b"gpu-v2"
        );
        assert_eq!(fs::read(third.with_extension("peg_pc")).unwrap(), b"peg-v1");
    }
}
