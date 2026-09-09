//! Shared adapter error mapping. Domain crates never depend on SQLx errors.
pub fn map_error(e: sqlx::Error) -> flare_kernel::Error {
    if let sqlx::Error::Database(d) = &e {
        if d.is_unique_violation() {
            return flare_kernel::Error::Conflict("编码或名称已存在".into());
        }
        if d.is_foreign_key_violation() {
            return flare_kernel::Error::bad("记录仍被引用或关联记录不存在");
        }
    }
    tracing::error!(error=%e,"database operation failed");
    flare_kernel::Error::Unavailable
}
