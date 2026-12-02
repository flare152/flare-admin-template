use crate::{
    Error, Result,
    application::{Plan, WorkspaceReadModel, WorkspaceRepository, WorkspaceSnapshot},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
};

#[derive(Clone)]
pub struct Workspace {
    root: PathBuf,
}
impl Workspace {
    pub fn new(root: impl AsRef<Path>) -> Result<Self> {
        Ok(Self {
            root: fs::canonicalize(root)?,
        })
    }
    fn safe_path(&self, relative: &str) -> Result<PathBuf> {
        let mut path = self.root.clone();
        for component in Path::new(relative).components() {
            let Component::Normal(name) = component else {
                return Err(Error(format!("Unsafe output path: {relative}")));
            };
            path.push(name);
            if fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink()) {
                return Err(Error(format!("Symlink output path: {relative}")));
            }
        }
        Ok(path)
    }
}
fn walk(root: &Path, dir: &Path, snapshot: &mut WorkspaceSnapshot) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if [
            ".git",
            "target",
            "node_modules",
            "dist",
            ".local",
            "__pycache__",
        ]
        .contains(&name.as_ref())
        {
            continue;
        }
        let path = entry.path();
        let relative = path
            .strip_prefix(root)
            .map_err(|e| Error(e.to_string()))?
            .to_string_lossy()
            .replace('\\', "/");
        snapshot.paths.insert(relative.clone());
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            walk(root, &path, snapshot)?;
        } else if relative == "Cargo.toml"
            || (relative.starts_with("src/") && relative.ends_with(".rs"))
            || (relative.starts_with("migrations/") && relative.ends_with(".sql"))
        {
            snapshot.sources.insert(relative, fs::read_to_string(path)?);
        }
    }
    Ok(())
}
impl WorkspaceReadModel for Workspace {
    fn snapshot(&self) -> Result<WorkspaceSnapshot> {
        let mut result = WorkspaceSnapshot {
            sources: BTreeMap::new(),
            paths: BTreeSet::new(),
        };
        walk(&self.root, &self.root, &mut result)?;
        Ok(result)
    }
}
struct Stage(PathBuf);
impl Stage {
    fn new() -> Result<Self> {
        let base = std::env::temp_dir();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| Error(e.to_string()))?
            .as_nanos();
        let path = base.join(format!("flare-codegen-{}-{now}", std::process::id()));
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
}
impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn format_stage(root: &Path, stage: &Path, files: &BTreeMap<String, String>) -> Result<()> {
    let rust: Vec<_> = files
        .keys()
        .filter(|p| p.ends_with(".rs"))
        .map(|p| stage.join(p))
        .collect();
    if Command::new("rustfmt")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
        && !Command::new("rustfmt")
            .args(["--edition", "2024", "--config", "skip_children=true"])
            .args(rust)
            .status()?
            .success()
    {
        return Err(Error(
            "Generated Rust formatting failed; no files written".into(),
        ));
    }
    let formatter = root.join("frontend/admin/node_modules/.bin/prettier");
    if formatter.exists() {
        let web: Vec<_> = files
            .keys()
            .filter(|p| p.ends_with(".vue") || p.ends_with(".ts"))
            .map(|p| stage.join(p))
            .collect();
        if !Command::new(formatter)
            .arg("--config")
            .arg(root.join("frontend/admin/.prettierrc.json"))
            .arg("--write")
            .args(web)
            .stdout(Stdio::null())
            .status()?
            .success()
        {
            return Err(Error(
                "Generated frontend formatting failed; no files written".into(),
            ));
        }
    }
    Ok(())
}
impl WorkspaceRepository for Workspace {
    fn apply(&self, plan: Plan) -> Result<()> {
        let lock_path = self.safe_path(".local/codegen.lock")?;
        fs::create_dir_all(
            lock_path
                .parent()
                .ok_or_else(|| Error("Invalid lock path".into()))?,
        )?;
        let lock = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(lock_path)?;
        lock.lock()?;
        if self.snapshot()? != plan.baseline {
            return Err(Error(
                "Workspace changed after preview; generate a fresh plan".into(),
            ));
        }
        for relative in plan.files.keys() {
            self.safe_path(relative)?;
        }
        let stage = Stage::new()?;
        for (relative, content) in &plan.files {
            let target = stage.0.join(relative);
            fs::create_dir_all(
                target
                    .parent()
                    .ok_or_else(|| Error("Invalid stage path".into()))?,
            )?;
            fs::write(target, content)?;
        }
        format_stage(&self.root, &stage.0, &plan.files)?;
        // A caller editing files while formatting also invalidates the plan.
        if self.snapshot()? != plan.baseline {
            return Err(Error("Workspace changed during generation".into()));
        }
        let mut originals: Vec<(PathBuf, Option<Vec<u8>>)> = Vec::new();
        let mut created_dirs = Vec::new();
        let result = (|| -> Result<()> {
            for relative in plan.files.keys() {
                let target = self.safe_path(relative)?;
                let old = if target.exists() {
                    Some(fs::read(&target)?)
                } else {
                    None
                };
                originals.push((target.clone(), old));
                let parent = target
                    .parent()
                    .ok_or_else(|| Error("Invalid output path".into()))?;
                let mut missing = Vec::new();
                let mut current = parent;
                while !current.exists() {
                    missing.push(current.to_path_buf());
                    current = current
                        .parent()
                        .ok_or_else(|| Error("Invalid parent".into()))?;
                }
                for directory in missing.into_iter().rev() {
                    fs::create_dir(&directory)?;
                    created_dirs.push(directory);
                }
                fs::write(target, fs::read(stage.0.join(relative))?)?;
            }
            Ok(())
        })();
        if result.is_err() {
            for (path, old) in originals.into_iter().rev() {
                match old {
                    Some(bytes) => {
                        fs::write(path, bytes)?;
                    }
                    None => {
                        if path.exists() {
                            fs::remove_file(path)?;
                        }
                    }
                }
            }
            for directory in created_dirs.into_iter().rev() {
                let _ = fs::remove_dir(directory);
            }
        }
        result
    }
}
