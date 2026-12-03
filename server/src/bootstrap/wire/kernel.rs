//! Root composition of Kernel settings and IAM-owned login domains; no business SQL.
use crate::AppState;
use std::sync::Arc;

pub fn settings(
    s: &AppState,
) -> flare_admin_settings::api::QueryHandler<flare_admin_settings::api::Postgres> {
    flare_admin_settings::api::QueryHandler::new(
        flare_admin_settings::api::Postgres {
            pool: s.pool.clone(),
        },
        settings_defaults(),
    )
}

/// The product name and sign-in text, before any stored setting.
pub fn settings_defaults() -> flare_admin_settings::api::SettingsDefaults {
    use crate::bootstrap::project::{SITE_NAME, SITE_NAME_EN};
    use flare_admin_kernel::api::localization::Translations;
    flare_admin_settings::api::SettingsDefaults {
        site_name: SITE_NAME.into(),
        site_name_i18n: SITE_NAME_EN
            .map(|en| Translations::from([("en-US".into(), en.into())]))
            .unwrap_or_default(),
        login_title: "登录工作台".into(),
        login_title_i18n: Translations::from([(
            "en-US".into(),
            "Sign in to your workspace".into(),
        )]),
        login_description: "使用你的管理账号，进入专属空间。".into(),
        login_description_i18n: Translations::from([(
            "en-US".into(),
            "Use your administrator account to enter your workspace.".into(),
        )]),
        captcha_enabled: false,
    }
}

pub fn settings_commands(
    s: &AppState,
) -> flare_admin_settings::api::CommandHandler<flare_admin_settings::api::Writer> {
    flare_admin_settings::api::CommandHandler(settings_writer(s.pool.clone()))
}

pub fn login_domains(
    s: &AppState,
) -> flare_admin_iam::api::login_domains::QueryHandler<flare_admin_iam::api::login_domains::Postgres>
{
    flare_admin_iam::api::login_domains::QueryHandler(
        flare_admin_iam::api::login_domains::Postgres {
            pool: s.pool.clone(),
        },
    )
}

pub fn login_domain_commands(
    s: &AppState,
) -> flare_admin_iam::api::login_domains::CommandHandler<flare_admin_iam::api::Writer> {
    flare_admin_iam::api::login_domains::CommandHandler(login_domain_writer(s.pool.clone()))
}

fn settings_writer(pool: sqlx::PgPool) -> flare_admin_settings::api::Writer {
    flare_admin_settings::api::Writer::new(pool)
        .with_tenant_parent_guard(Arc::new(TenantParentGuard))
}

fn login_domain_writer(pool: sqlx::PgPool) -> flare_admin_iam::api::Writer {
    flare_admin_iam::api::Writer::new(pool).with_tenant_parent_guard(Arc::new(TenantParentGuard))
}

pub struct TenantParentGuard;

#[async_trait::async_trait]
impl flare_admin_settings::api::TenantParentGuard for TenantParentGuard {
    async fn lock_existing_parent(
        &self,
        tx: &mut flare_admin_kernel::api::InTx<'_>,
        tenant_id: &str,
    ) -> flare_admin_kernel::api::Result<()> {
        use flare_admin_tenancy::api::TenantParentError;
        flare_admin_tenancy::api::tenant_parent::lock_existing_tenant(tx, tenant_id)
            .await
            .map_err(|error| match error {
                TenantParentError::Missing => flare_admin_kernel::api::Error::NotFound,
                TenantParentError::NotReadCommitted => flare_admin_kernel::api::Error::bad(
                    "settings parent guard requires READ COMMITTED",
                ),
                TenantParentError::Unavailable => flare_admin_kernel::api::Error::Unavailable,
            })
    }
}

#[async_trait::async_trait]
impl flare_admin_iam::api::TenantParentGuard for TenantParentGuard {
    async fn lock_existing_parent(
        &self,
        tx: &mut flare_admin_kernel::api::InTx<'_>,
        tenant_id: &str,
    ) -> flare_admin_kernel::api::Result<()> {
        use flare_admin_tenancy::api::TenantParentError;
        flare_admin_tenancy::api::tenant_parent::lock_existing_tenant(tx, tenant_id)
            .await
            .map_err(|error| match error {
                // Preserve the old directory foreign-key failure's Validation category.
                TenantParentError::Missing => {
                    flare_admin_kernel::api::Error::bad("error.record.referenced")
                }
                TenantParentError::NotReadCommitted => flare_admin_kernel::api::Error::bad(
                    "login domain parent guard requires READ COMMITTED",
                ),
                TenantParentError::Unavailable => flare_admin_kernel::api::Error::Unavailable,
            })
    }
}

/// Catalog implementation of Kernel's consumer-owned borrowed-TX seam.
/// Composition only: SQL remains in Catalog; no alternate pool or NoOp guard.
pub struct JobTenantParent;

#[async_trait::async_trait]
impl flare_admin_kernel::api::scheduler::infrastructure::tenant_parent::TenantParentFence
    for JobTenantParent
{
    async fn lock_existing(
        &self,
        tx: &mut flare_admin_kernel::api::InTx<'_>,
        tenant: &flare_admin_kernel::api::TenantId,
    ) -> flare_admin_kernel::api::Result<bool> {
        flare_admin_tenancy::api::job_parent::lock_existing(tx, tenant.as_str())
            .await
            .map_err(job_parent_error)
    }

    async fn lock_active_claim_candidate(
        &self,
        tx: &mut flare_admin_kernel::api::InTx<'_>,
        tenant: &flare_admin_kernel::api::TenantId,
    ) -> flare_admin_kernel::api::Result<bool> {
        flare_admin_tenancy::api::job_parent::lock_active_claim_candidate(tx, tenant.as_str())
            .await
            .map_err(job_parent_error)
    }
}

fn job_parent_error(
    error: flare_admin_tenancy::api::job_parent::JobParentError,
) -> flare_admin_kernel::api::Error {
    match error {
        flare_admin_tenancy::api::job_parent::JobParentError::NotReadCommitted => {
            flare_admin_kernel::api::Error::bad("任务写入事务必须使用 READ COMMITTED")
        }
        flare_admin_tenancy::api::job_parent::JobParentError::Unavailable => {
            flare_admin_kernel::api::Error::Unavailable
        }
    }
}

pub fn job_repository(
    pool: sqlx::PgPool,
) -> flare_admin_kernel::api::scheduler::infrastructure::Postgres {
    flare_admin_kernel::api::scheduler::infrastructure::Postgres::new(pool)
        .with_tenant_parent(std::sync::Arc::new(JobTenantParent))
        .with_run_evidence(std::sync::Arc::new(flare_admin_audit::api::jobs::Evidence))
}

#[cfg(test)]
mod parent_factory_tests {
    use super::*;
    use flare_admin_kernel::api::Error;
    use std::{str::FromStr, time::Duration};

    fn closed_pool() -> sqlx::PgPool {
        let options = sqlx::postgres::PgConnectOptions::from_str(
            "postgresql://fixture_only@127.0.0.1:1/fixture_only?sslmode=disable",
        )
        .expect("valid fixed lazy fixture options");
        sqlx::postgres::PgPoolOptions::new()
            .max_connections(1)
            .connect_lazy_with(options)
    }

    #[tokio::test]
    async fn actual_settings_factory_has_required_parent_adapter() {
        let pool = closed_pool();
        pool.close().await;
        let configured = flare_admin_settings::api::CommandHandler(settings_writer(pool.clone()));
        let result = tokio::time::timeout(
            Duration::from_millis(250),
            configured.save(None, Default::default(), 0),
        )
        .await
        .expect("closed pool resolves without network");
        assert!(matches!(result, Err(Error::Unavailable)));
        let bare =
            flare_admin_settings::api::CommandHandler(flare_admin_settings::api::Writer::new(pool));
        let result = bare.save(None, Default::default(), 0).await;
        assert!(matches!(result,Err(Error::Business(ref fault))
        if fault.message_key=="error.service.unavailable"
        &&matches!(fault.kind,flare_admin_kernel::api::fault::FaultKind::Unavailable)));
    }

    #[tokio::test]
    async fn actual_domain_factory_has_required_parent_adapter() {
        let pool = closed_pool();
        pool.close().await;
        let deployment = flare_admin_iam::api::Deployment {
            mode: flare_admin_iam::api::AppMode::Multi,
            default_tenant_code: "fixture".into(),
            entry_hosts: vec!["fixture.localhost".into()],
        };
        let configured =
            flare_admin_iam::api::login_domains::CommandHandler(login_domain_writer(pool.clone()));
        let result = tokio::time::timeout(
            Duration::from_millis(250),
            configured.replace_domains(Vec::new(), &deployment),
        )
        .await
        .expect("closed pool resolves without network");
        assert!(matches!(result, Err(Error::Unavailable)));
        let bare = flare_admin_iam::api::login_domains::CommandHandler(
            flare_admin_iam::api::Writer::new(pool),
        );
        let result = bare.replace_domains(Vec::new(), &deployment).await;
        assert!(matches!(result,Err(Error::Business(ref fault))
        if fault.message_key=="error.service.unavailable"
        &&matches!(fault.kind,flare_admin_kernel::api::fault::FaultKind::Unavailable)));
    }
}
