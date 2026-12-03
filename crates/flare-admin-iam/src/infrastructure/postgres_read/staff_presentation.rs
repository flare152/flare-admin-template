//! Minimal actor projection for authorized business records, not a staff directory endpoint.
use flare_admin_kernel::{Error, Result};
use sqlx::PgPool;
use std::collections::{BTreeMap, BTreeSet};
#[derive(Debug)]
pub struct StaffPresentation {
    pub name: String,
    pub account: String,
    pub avatar: String,
}
pub struct ScopedStaffPresentation {
    pub identity: StaffPresentation,
    pub tenant_id: Option<String>,
}
#[derive(sqlx::FromRow)]
struct StaffRow {
    id: String,
    name: String,
    account: String,
    avatar: Option<String>,
    tenant_id: Option<String>,
}
pub async fn referenced_staff(
    pool: &PgPool,
    tenant: &str,
    ids: &BTreeSet<String>,
) -> Result<BTreeMap<String, StaffPresentation>> {
    if ids.len() > 100 || tenant.is_empty() {
        return Err(Error::bad("invalid actor references"));
    }
    let references = ids
        .iter()
        .map(|id| (id.clone(), Some(tenant.to_owned())))
        .collect();
    Ok(referenced_scoped_staff(pool, &references)
        .await?
        .into_iter()
        .map(|(id, summary)| (id, summary.identity))
        .collect())
}
/// Minimal batch projection of exact (employee, tenant) references from authorized records.
/// None denotes a platform employee, never a wildcard tenant.
pub async fn referenced_scoped_staff(
    pool: &PgPool,
    references: &BTreeSet<(String, Option<String>)>,
) -> Result<BTreeMap<String, ScopedStaffPresentation>> {
    if references.len() > 400
        || references
            .iter()
            .any(|(id, tenant)| id.is_empty() || tenant.as_deref() == Some(""))
    {
        return Err(Error::bad("invalid scoped actor references"));
    }
    let ids: Vec<_> = references.iter().map(|(id, _)| id.as_str()).collect();
    let tenants: Vec<_> = references
        .iter()
        .map(|(_, tenant)| tenant.as_deref())
        .collect();
    let rows:Vec<StaffRow>=sqlx::query_as("SELECT e.id,e.display_name AS name,e.username AS account,e.avatar,e.tenant_id AS tenant_id FROM unnest($1::text[],$2::text[]) refs(id,tenant) JOIN platform_iam.flare_iam_employees e ON e.id=refs.id AND e.tenant_id IS NOT DISTINCT FROM refs.tenant")
        .bind(ids).bind(tenants).fetch_all(pool).await.map_err(|_|Error::Unavailable)?;
    Ok(rows
        .into_iter()
        .map(|row| {
            (
                row.id,
                ScopedStaffPresentation {
                    identity: StaffPresentation {
                        name: row.name,
                        account: row.account,
                        avatar: row.avatar.unwrap_or_default(),
                    },
                    tenant_id: row.tenant_id,
                },
            )
        })
        .collect())
}
