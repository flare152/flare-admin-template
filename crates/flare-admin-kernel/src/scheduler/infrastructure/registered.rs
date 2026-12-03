//! Startup check that the in-code job registry and `platform_kernel.job_handlers` agree, so a
//! missing seed row stops the process instead of failing a later save.
use crate::scheduler::{application::Registry, domain::JobScope};
use flare_admin_kernel::{Error, Result};
use sqlx::PgConnection;
use std::collections::BTreeSet;

/// Every registered handler has its row with the matching `platform` flag and every row has a
/// registered handler; otherwise `Error::Validation` names each missing and each extra row.
pub async fn verify_registered(conn: &mut PgConnection, registry: &Registry) -> Result<()> {
    let rows: Vec<(String, bool)> =
        sqlx::query_as("SELECT handler::text,platform FROM platform_kernel.job_handlers")
            .fetch_all(conn)
            .await
            .map_err(flare_admin_kernel::persistence::map_error)?;
    let expected = registry
        .handlers()
        .map(|(code, scope)| (code.to_owned(), scope == JobScope::Platform))
        .collect();
    mismatch(&expected, &rows.into_iter().collect()).map_or(Ok(()), |m| Err(Error::Validation(m)))
}

fn mismatch(
    registry: &BTreeSet<(String, bool)>,
    rows: &BTreeSet<(String, bool)>,
) -> Option<String> {
    let list = |set: Vec<&(String, bool)>| {
        set.iter()
            .map(|(code, platform)| {
                format!("{code} ({})", if *platform { "platform" } else { "tenant" })
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    let missing: Vec<_> = registry.difference(rows).collect();
    let extra: Vec<_> = rows.difference(registry).collect();
    if missing.is_empty() && extra.is_empty() {
        return None;
    }
    Some(format!(
        "job handler registry and platform_kernel.job_handlers differ; registered without a row: [{}]; rows without a registered handler: [{}]",
        list(missing),
        list(extra)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn set(items: &[(&str, bool)]) -> BTreeSet<(String, bool)> {
        items.iter().map(|(c, p)| ((*c).to_owned(), *p)).collect()
    }
    #[test]
    fn names_missing_and_extra_rows() {
        assert!(mismatch(&set(&[("a", true)]), &set(&[("a", true)])).is_none());
        let message = mismatch(&set(&[("a", true), ("b", false)]), &set(&[("a", false)])).unwrap();
        assert!(
            message.contains("without a row: [a (platform), b (tenant)]"),
            "{message}"
        );
        assert!(
            message.contains("registered handler: [a (tenant)]"),
            "{message}"
        );
    }
}
