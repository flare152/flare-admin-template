//! Audit-owned scoped history count. A missing Catalog parent does not erase history.
pub async fn operations_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    authenticated_tenant: Option<&str>,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT count(*) FROM platform_audit.operation_log_entries \
         WHERE tenant_id IS NOT DISTINCT FROM $1",
    )
    .bind(authenticated_tenant)
    .fetch_one(&mut **tx)
    .await
}
