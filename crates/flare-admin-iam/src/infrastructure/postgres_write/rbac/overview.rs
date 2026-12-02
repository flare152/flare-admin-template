//! IAM-owned employee count on a caller's existing read snapshot.
pub async fn employees_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    authenticated_tenant: Option<&str>,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT count(*) FROM platform_iam.flare_iam_employees \
         WHERE tenant_id IS NOT DISTINCT FROM $1",
    )
    .bind(authenticated_tenant)
    .fetch_one(&mut **tx)
    .await
}
