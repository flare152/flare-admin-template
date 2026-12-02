use super::{Plan, WorkspaceRepository};
use crate::Result;
pub struct CommandHandler<W>(pub W);
impl<W: WorkspaceRepository> CommandHandler<W> {
    pub fn generate(&self, plan: Plan) -> Result<()> {
        self.0.apply(plan)
    }
}
