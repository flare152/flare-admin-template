//! 内存 Casbin 引擎（与 PostgreSQL IAM 并行存在；HTTP 中间件默认不走此路径）。

use std::sync::Mutex;

use casbin::{CoreApi, DefaultModel, Enforcer, MemoryAdapter, MgmtApi};

use crate::casbin::constants::{MODEL_CONF, RBAC_POLICIES, ROLE_INHERITS};
use iam_core::IamCoreError;

#[derive(Debug, Clone, serde::Serialize)]
pub struct Permission {
    pub obj: &'static str,
    pub act: &'static str,
}

pub struct RbacEngine {
    enforcer: Mutex<Enforcer>,
}

impl RbacEngine {
    pub async fn bootstrap() -> anyhow::Result<Self> {
        let model = DefaultModel::from_str(MODEL_CONF).await?;
        let adapter = MemoryAdapter::default();
        let mut enforcer = Enforcer::new(model, adapter).await?;

        for (sub, obj, act) in RBAC_POLICIES {
            enforcer
                .add_policy(vec![
                    (*sub).to_string(),
                    (*obj).to_string(),
                    (*act).to_string(),
                ])
                .await?;
        }
        for (parent, child) in ROLE_INHERITS {
            enforcer
                .add_grouping_policy(vec![(*parent).to_string(), (*child).to_string()])
                .await?;
        }

        Ok(Self {
            enforcer: Mutex::new(enforcer),
        })
    }

    pub fn enforce(&self, sub: &str, obj: &str, act: &str) -> Result<bool, IamCoreError> {
        let e = self
            .enforcer
            .lock()
            .map_err(|_| IamCoreError::ExternalService("rbac mutex poisoned".into()))?;
        e.enforce((sub, obj, act))
            .map_err(|err| IamCoreError::ExternalService(format!("casbin enforce failed: {err}")))
    }

    pub fn permissions_of_subject(&self, sub: &str) -> Vec<Permission> {
        RBAC_POLICIES
            .iter()
            .filter_map(|(_p_sub, obj, act)| {
                self.enforce(sub, obj, act)
                    .ok()
                    .and_then(|ok| ok.then_some(Permission { obj, act }))
            })
            .collect()
    }
}
