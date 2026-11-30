use crate::context::factory::infrastructure::processes::workspaces;
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::path::{Component, Path, PathBuf};

struct ArtifactRoots {
    workspace: PathBuf,
    memory: PathBuf,
}

impl ArtifactRoots {
    // Check every component before canonicalizing: canonicalization alone hides
    // links pointing back into an authorized directory.
    fn checked(&self, path: &Path) -> Result<Option<(PathBuf, std::fs::Metadata)>> {
        let root = [&self.workspace, &self.memory]
            .into_iter()
            .filter(|root| path.starts_with(root))
            .max_by_key(|root| root.components().count())
            .context("Artifact escaped authorized workspace/memory")?;
        let mut current = root.clone();
        let mut metadata = std::fs::symlink_metadata(&current)?;
        ensure!(
            !metadata.file_type().is_symlink(),
            "Artifact symlink forbidden: {}",
            current.display()
        );
        for component in path.strip_prefix(root)?.components() {
            current.push(component);
            metadata = match std::fs::symlink_metadata(&current) {
                Ok(metadata) => metadata,
                Err(error)
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                    ) =>
                {
                    return Ok(None)
                }
                Err(error) => {
                    return Err(error)
                        .with_context(|| format!("Cannot inspect artifact: {}", current.display()))
                }
            };
            ensure!(
                !metadata.file_type().is_symlink(),
                "Artifact symlink forbidden: {}",
                current.display()
            );
        }
        let resolved = current.canonicalize()?;
        ensure!(
            resolved.starts_with(root),
            "Artifact escaped authorized workspace/memory"
        );
        Ok(Some((resolved, metadata)))
    }

    fn resolve(&self, raw: &str) -> Result<(PathBuf, std::fs::Metadata)> {
        let path = Path::new(raw);
        ensure!(
            !path.components().any(|part| part == Component::ParentDir),
            "Artifact parent traversal forbidden: {raw}"
        );
        ensure!(
            !raw.trim().is_empty()
                && path
                    .components()
                    .any(|part| matches!(part, Component::Normal(_))),
            "Artifact path must name a file or directory"
        );
        let path: PathBuf = path.components().collect();
        let candidates = if path.is_absolute() {
            vec![path]
        } else {
            vec![self.workspace.join(&path), self.memory.join(&path)]
        };
        let mut matches = Vec::new();
        for candidate in candidates {
            if let Some(found) = self.checked(&candidate)? {
                if !matches.iter().any(|(path, _)| path == &found.0) {
                    matches.push(found);
                }
            }
        }
        ensure!(
            matches.len() <= 1,
            "Ambiguous artifact path: {raw}; exists in both workspace and memory; use an absolute path"
        );
        matches.pop().with_context(|| {
            format!("Artifact does not exist: {raw}; checked workspace and memory")
        })
    }

    fn collect_files(&self, path: &Path, files: &mut Vec<PathBuf>) -> Result<()> {
        let (path, metadata) = self
            .checked(path)?
            .with_context(|| format!("Artifact does not exist: {}", path.display()))?;
        if metadata.is_dir() {
            let mut children = std::fs::read_dir(&path)?
                .map(|entry| entry.map(|entry| entry.path()))
                .collect::<std::io::Result<Vec<_>>>()?;
            children.sort();
            for child in children {
                self.collect_files(&child, files)?;
            }
        } else {
            ensure!(
                metadata.is_file(),
                "Artifact must be a regular file: {}",
                path.display()
            );
            files.push(path);
        }
        Ok(())
    }
}

struct PlannedArtifact {
    file: PathBuf,
    expected: String,
    kind: Value,
}

fn plan(
    value: &Value,
    workspace: &Path,
    memory: &Path,
) -> Result<(ArtifactRoots, Vec<PlannedArtifact>)> {
    let roots = ArtifactRoots {
        workspace: workspace.canonicalize()?,
        memory: memory.canonicalize()?,
    };
    let mut planned = Vec::new();
    for artifact in value["artifacts"]
        .as_array()
        .context("Artifact array missing")?
    {
        let raw = artifact["path"].as_str().context("Artifact path missing")?;
        let expected = artifact["sha256"]
            .as_str()
            .context("Artifact hash missing")?;
        let (path, metadata) = roots.resolve(raw)?;
        let mut files = Vec::new();
        if metadata.is_dir() {
            ensure!(
                expected.is_empty(),
                "Directory artifact cannot declare a file hash: {raw}; declare individual files or an empty hash"
            );
            roots.collect_files(&path, &mut files)?;
            ensure!(
                !files.is_empty(),
                "Artifact directory contains no files: {raw}"
            );
        } else {
            ensure!(metadata.is_file(), "Artifact must be a regular file: {raw}");
            files.push(path);
        }
        for file in files {
            planned.push(PlannedArtifact {
                file,
                expected: expected.to_owned(),
                kind: artifact["kind"].clone(),
            });
        }
    }
    Ok((roots, planned))
}

pub(in super::super) fn preflight(value: &Value, workspace: &Path, memory: &Path) -> Result<()> {
    plan(value, workspace, memory)?;
    Ok(())
}

pub(in super::super) fn archive(
    value: &mut Value,
    workspace: &Path,
    memory: &Path,
    node: &str,
) -> Result<()> {
    super::artifact_hashes::ensure_artifact_hash_formats(value)?;
    let (roots, planned) = plan(value, workspace, memory)?;
    // Resolve the whole manifest before writing into the archive.
    // Otherwise expanding a memory directory can consume its own new copies.
    // File contents are streamed, never retained for the whole directory.
    let mut archived = Vec::new();
    for PlannedArtifact {
        file,
        expected,
        kind,
    } in planned
    {
        roots
            .checked(&file)?
            .context("Artifact disappeared before archival")?;
        let mut source = std::fs::File::open(&file)
            .with_context(|| format!("Cannot read artifact: {}", file.display()))?;
        let (path, hash) = workspaces::archive_artifact(
            memory,
            node,
            file.file_name().context("Artifact file name missing")?,
            &mut source,
            &expected,
        )
        .with_context(|| format!("Cannot archive artifact: {}", file.display()))?;
        archived.push(json!({"path":path,"sha256":hash,"kind":kind}));
    }
    value["artifacts"] = json!(archived);
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn peak_memory_bytes() -> u64 {
        let mut usage = std::mem::MaybeUninit::<libc::rusage>::uninit();
        assert_eq!(
            unsafe { libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) },
            0
        );
        let peak = unsafe { usage.assume_init() }.ru_maxrss as u64;
        if cfg!(target_os = "macos") {
            peak
        } else {
            peak * 1024
        }
    }

    #[test]
    fn directory_archival_memory_does_not_grow_with_total_file_bytes() {
        const CHILD: &str = "AI_FACTORY_ARTIFACT_MEMORY_TEST_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    std::thread::current().name().unwrap(),
                    "--nocapture",
                ])
                .env(CHILD, "1")
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            return;
        }
        let temp = tempfile::tempdir().unwrap();
        let workspace = temp.path().join("workspace");
        let memory = temp.path().join("memory");
        std::fs::create_dir_all(workspace.join("logs")).unwrap();
        std::fs::create_dir(&memory).unwrap();
        for name in ["one.log", "two.log", "three.log"] {
            std::fs::File::create(workspace.join("logs").join(name))
                .unwrap()
                .set_len(32 * 1024 * 1024)
                .unwrap();
        }
        let mut expected = Sha256::new();
        for _ in 0..512 {
            expected.update([0; 64 * 1024]);
        }
        let expected = format!("{:x}", expected.finalize());
        let mut value = json!({"artifacts":[{"path":"logs","sha256":"","kind":"log"}]});
        let before = peak_memory_bytes();
        archive(
            &mut value,
            &workspace,
            &memory.canonicalize().unwrap(),
            "builder",
        )
        .unwrap();
        let growth = peak_memory_bytes().saturating_sub(before);
        assert!(
            growth < 32 * 1024 * 1024,
            "Archiving 96 MiB raised peak memory by {growth} bytes"
        );
        assert_eq!(value["artifacts"].as_array().unwrap().len(), 3);
        for artifact in value["artifacts"].as_array().unwrap() {
            assert_eq!(artifact["sha256"], expected);
            assert_eq!(
                std::fs::metadata(artifact["path"].as_str().unwrap())
                    .unwrap()
                    .len(),
                32 * 1024 * 1024
            );
        }
    }
}

#[cfg(test)]
mod archive_tests {
    use super::*;
    use sha2::{Digest, Sha256};

    #[test]
    fn long_artifact_names_can_be_archived_repeatedly() {
        let temp = tempfile::tempdir().unwrap();
        let workspace = temp.path().join("workspace");
        let memory = temp.path().join("memory");
        let legacy_archive = memory.join("artifacts/architect");
        std::fs::create_dir(&workspace).unwrap();
        std::fs::create_dir_all(&legacy_archive).unwrap();
        let memory = memory.canonicalize().unwrap();
        let originals = [
            (
                legacy_archive.join(format!(
                    "{}issue-19-refactor-ui-spec-r2.md",
                    "39b8e8de-74e6-40b6-970b-6891e84ee840-".repeat(6)
                )),
                "issue-19-refactor-ui-spec-r2.md",
            ),
            (workspace.join(format!("{}b.md", "界".repeat(83))), "界b.md"),
        ];
        let hash = format!("{:x}", Sha256::digest(b"spec"));
        for (original, suffix) in originals {
            std::fs::write(&original, b"spec").unwrap();
            let original = original.canonicalize().unwrap();
            let mut previous = original.clone();
            let mut value = json!({"artifacts":[{"path":original,"sha256":hash,"kind":"spec"}]});
            for node in ["architect", "builder", "architect"] {
                archive(&mut value, &workspace, &memory, node).unwrap();
                let artifact = &value["artifacts"][0];
                let path = PathBuf::from(artifact["path"].as_str().unwrap());
                let name = path.file_name().unwrap().to_str().unwrap();
                assert_eq!(path.parent().unwrap(), memory.join("artifacts").join(node));
                assert_ne!(path, previous);
                assert!(name.len() <= 255);
                assert!(name.ends_with(suffix));
                assert_eq!(std::fs::read(&path).unwrap(), b"spec");
                assert_eq!(artifact["sha256"], hash);
                assert_eq!(artifact["kind"], "spec");
                previous = path;
            }
            assert_eq!(std::fs::read(original).unwrap(), b"spec");
        }
    }

    #[test]
    fn malformed_late_hash_is_reported_before_any_archive_copy() {
        let temp = tempfile::tempdir().unwrap();
        let workspace = temp.path().join("workspace");
        let memory = temp.path().join("memory");
        std::fs::create_dir(&workspace).unwrap();
        std::fs::create_dir(&memory).unwrap();
        std::fs::write(workspace.join("first.md"), b"first").unwrap();
        std::fs::write(workspace.join("issue-65-tests-verification.md"), b"report").unwrap();
        let memory = memory.canonicalize().unwrap();
        let mut value = json!({"artifacts":[
            {"path":"first.md","sha256":format!("{:x}", Sha256::digest(b"first")),"kind":"report"},
            {"path":"issue-65-tests-verification.md","sha256":"47452e8575b83bef2aa9e37c1a0a90b??","kind":"report"}
        ]});
        let error = archive(&mut value, &workspace, &memory, "builder").unwrap_err();
        let diagnostic = format!("{error:#}");
        assert!(
            diagnostic.contains("Invalid artifact sha256 format"),
            "{diagnostic}"
        );
        assert!(diagnostic.contains("issue-65-tests-verification.md"));
        assert!(diagnostic.contains("length="));
        assert!(diagnostic.contains("non_hex=true"));
        assert!(!memory.join("artifacts").exists());
    }
}
