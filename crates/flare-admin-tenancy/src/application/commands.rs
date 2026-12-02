//! Commands of this context: only the fields a caller may send; updates are patches (coding §1.1 M4).
use crate::domain::aggregate::{CreateTenant, InitialOwner, UpdateTenant};

/// A new tenant with its owner; replayed by its request key.
pub struct CreateTenantCommand {
    pub code: String,
    pub name: String,
    pub owner: InitialOwner,
}
pub struct UpdateTenantCommand {
    pub name: Option<String>,
    pub is_active: Option<bool>,
    pub revision: i32,
}

impl From<CreateTenantCommand> for CreateTenant {
    fn from(c: CreateTenantCommand) -> Self {
        Self {
            code: c.code,
            name: c.name,
            owner: c.owner,
        }
    }
}
impl From<UpdateTenantCommand> for UpdateTenant {
    fn from(c: UpdateTenantCommand) -> Self {
        Self {
            name: c.name,
            is_active: c.is_active,
            revision: c.revision,
        }
    }
}
