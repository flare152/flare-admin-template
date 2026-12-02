pub mod commands;
pub mod queries;
use crate::Result;
use std::collections::{BTreeMap, BTreeSet};
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceSnapshot {
    pub sources: BTreeMap<String, String>,
    pub paths: BTreeSet<String>,
}
#[derive(Clone, Debug)]
pub struct Plan {
    pub(crate) baseline: WorkspaceSnapshot,
    pub(crate) files: BTreeMap<String, String>,
}
impl Plan {
    pub fn files(&self) -> &BTreeMap<String, String> {
        &self.files
    }
    pub fn is_update(&self, path: &str) -> bool {
        self.baseline.paths.contains(path)
    }
}
pub trait WorkspaceReadModel {
    fn snapshot(&self) -> Result<WorkspaceSnapshot>;
}
pub trait WorkspaceRepository {
    fn apply(&self, plan: Plan) -> Result<()>;
}
