use crate::{
    Error, Result,
    application::{Plan, WorkspaceReadModel, WorkspaceRepository, WorkspaceSnapshot},
    registration::{IAM_ROUTES, PERMISSION_CATALOG, PLATFORM_ROUTES, SHARED, is_module_routes},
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
/// Files whose text the plan depends on: the shared registration files, the route tables, the
/// permission catalog, the locale catalogs and every context's SQL resources.
fn read(relative: &str) -> bool {
    let parts: Vec<_> = relative.split('/').collect();
    SHARED.contains(&relative)
        || relative == IAM_ROUTES
        || relative == PLATFORM_ROUTES
        || is_module_routes(relative)
        || relative == PERMISSION_CATALOG
        || matches!(parts[..], ["frontend", "admin", "src", "i18n", "locales", file] if file.ends_with(".json"))
        || matches!(parts[..], ["crates" | "modules", _, "resources", file] if file.ends_with(".sql"))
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
        } else if read(&relative) {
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
/// Formats the staged files with the project's own tools when they are installed. Rust goes
/// through stdin, so a module's `mod` children need not exist in the stage.
fn format_stage(root: &Path, stage: &Path, files: &BTreeMap<String, String>) -> Result<()> {
    let rustfmt = Command::new("rustfmt")
        .arg("--version")
        .current_dir(root)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    for path in files.keys().filter(|p| rustfmt && p.ends_with(".rs")) {
        let target = stage.join(path);
        let output = Command::new("rustfmt")
            .args(["--edition", "2024", "--emit", "stdout"])
            .current_dir(root)
            .stdin(fs::File::open(&target)?)
            .stderr(Stdio::inherit())
            .output()?;
        if !output.status.success() {
            return Err(Error(format!(
                "Generated Rust formatting failed for {path}; no files written"
            )));
        }
        fs::write(target, output.stdout)?;
    }
    let formatter = root.join("frontend/admin/node_modules/.bin/prettier");
    let web: Vec<_> = files
        .keys()
        .filter(|p| p.starts_with("frontend/admin/"))
        .filter(|p| {
            [".ts", ".vue", ".mjs", ".json"]
                .iter()
                .any(|e| p.ends_with(e))
        })
        .map(|p| stage.join(p))
        .collect();
    if formatter.exists()
        && !web.is_empty()
        && !Command::new(formatter)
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
        let Err(error) = result else {
            return Ok(());
        };
        // Attempt every restore; a failed one must not leave the rest half-applied.
        let mut failures = Vec::new();
        for (path, old) in originals.into_iter().rev() {
            let restored = match old {
                Some(bytes) if fs::read(&path).ok().as_deref() != Some(&bytes[..]) => {
                    fs::write(&path, bytes)
                }
                Some(_) => Ok(()),
                None if path.exists() => fs::remove_file(&path),
                None => Ok(()),
            };
            if let Err(e) = restored {
                failures.push(format!("{}: {e}", path.display()));
            }
        }
        for directory in created_dirs.into_iter().rev() {
            let _ = fs::remove_dir(directory);
        }
        if failures.is_empty() {
            Err(error)
        } else {
            Err(Error(format!(
                "{error}; rollback also failed for: {}",
                failures.join("; ")
            )))
        }
    }
}
