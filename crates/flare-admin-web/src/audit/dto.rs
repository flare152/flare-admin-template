//! Query strings of the audit routes (wire DTOs, layout §3 C4).
use flare_admin_audit::api::AuditFilter;
use serde::Deserialize;

#[derive(Deserialize)]
pub struct LogQuery {
    pub page: Option<i64>,
    pub page_size: Option<i64>,
    pub keyword: Option<String>,
    pub status: Option<i32>,
    pub tenant_id: Option<String>,
}
impl From<LogQuery> for AuditFilter {
    fn from(q: LogQuery) -> Self {
        Self {
            page: q.page,
            page_size: q.page_size,
            keyword: q.keyword,
            status: q.status,
            tenant_id: q.tenant_id,
        }
    }
}
