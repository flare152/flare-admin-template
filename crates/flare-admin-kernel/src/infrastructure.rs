//! Shared adapter error mapping. Domain crates never depend on SQLx errors.
pub fn map_error(e: sqlx::Error) -> crate::Error {
    if let sqlx::Error::Database(d) = &e {
        if d.is_unique_violation() {
            return crate::Error::Conflict("编码或名称已存在".into());
        }
        if d.is_foreign_key_violation() {
            return crate::Error::bad("记录仍被引用或关联记录不存在");
        }
    }
    tracing::error!(error=%e,"database operation failed");
    crate::Error::Unavailable
}
