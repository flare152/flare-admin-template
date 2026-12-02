//! Kernel-owned dashboard counts on a supplied snapshot/cutoff; no second pool/TX.
pub async fn jobs_and_failed_runs_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    authenticated_tenant: Option<&str>,
    failed_run_cutoff_ms: i64,
) -> Result<(i64, i64), sqlx::Error> {
    sqlx::query_as(
        "SELECT \
         (SELECT count(*) FROM platform_kernel.flare_jobs WHERE tenant_id=$1), \
         (SELECT count(*) FROM platform_kernel.flare_job_runs WHERE tenant_id=$1 \
          AND status IN ('failed','timed_out') AND started_at>$2)",
    )
    // Scheduler ownership uses `*`, never NULL, for true platform jobs.
    // A scoped overview must not include those or another tenant's jobs.
    .bind(authenticated_tenant.unwrap_or("*"))
    .bind(failed_run_cutoff_ms)
    .fetch_one(&mut **tx)
    .await
}
