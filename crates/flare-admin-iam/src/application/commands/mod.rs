//! Commands of this context: only the fields a caller may send; updates are patches (coding §1.1 M4).
#![allow(unused_imports)]
use crate::domain::aggregate::jit::*;
use crate::domain::aggregate::staff_management::*;
use flare_admin_kernel::{Error, Result};
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub struct SavePermissionCommand {
    pub permission_codes: Vec<String>,
}

pub struct ChangePasswordCommand {
    pub password: String,
}
