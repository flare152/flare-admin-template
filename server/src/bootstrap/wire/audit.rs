//! Composition-only construction of the Audit context's existing adapter.
pub(crate) fn postgres(pool: sqlx::PgPool) -> flare_admin_audit::api::Postgres {
    flare_admin_audit::api::Postgres { pool }
}
