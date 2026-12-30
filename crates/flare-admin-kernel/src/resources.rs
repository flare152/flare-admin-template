//! Tenant-owned resources: the host's generic answer to "which resources does this tenant own"
//! and "who owns this resource". The template owns no resource kind, so its host wires
//! [`NoResources`]; a product (for example applications of a data plane) provides its own.
use crate::{InTx, Result};
use async_trait::async_trait;

/// The most resource ids a tenant's staff session carries.
pub const MAX_OWNED_RESOURCES: usize = 64;

/// Read inside the caller's transaction, so the answer belongs to the caller's snapshot.
#[async_trait]
pub trait TenantResources: Send + Sync {
    /// The tenant's resource ids, sorted ascending, unique, at most [`MAX_OWNED_RESOURCES`].
    async fn owned_by(&self, tx: &mut InTx<'_>, tenant: &str) -> Result<Vec<String>>;
    /// The currently usable subset. No host evidence means no active resources.
    async fn active_owned_by(&self, _tx: &mut InTx<'_>, _tenant: &str) -> Result<Vec<String>> {
        Ok(Vec::new())
    }
    /// The tenant that owns `resource`; `None` when no tenant does.
    async fn owner(&self, tx: &mut InTx<'_>, resource: &str) -> Result<Option<String>>;
}

/// No tenant owns any resource: sessions carry no resource ids and every resource-scoped
/// audit event is refused.
pub struct NoResources;

#[async_trait]
impl TenantResources for NoResources {
    async fn owned_by(&self, _tx: &mut InTx<'_>, _tenant: &str) -> Result<Vec<String>> {
        Ok(Vec::new())
    }
    async fn owner(&self, _tx: &mut InTx<'_>, _resource: &str) -> Result<Option<String>> {
        Ok(None)
    }
}

/// [`TenantResources::owned_by`] with its contract checked: an implementation that returns an
/// unsorted, duplicated or oversized list fails closed instead of reaching a session.
pub async fn owned_by(
    resources: &dyn TenantResources,
    tx: &mut InTx<'_>,
    tenant: &str,
) -> Result<Vec<String>> {
    checked(resources.owned_by(tx, tenant).await?)
}

/// Validate the active resource directory with the same bounds as session resources.
pub async fn active_owned_by(
    resources: &dyn TenantResources,
    tx: &mut InTx<'_>,
    tenant: &str,
) -> Result<Vec<String>> {
    checked(resources.active_owned_by(tx, tenant).await?)
}

/// A resource id as every boundary accepts it: 1 to 64 bytes, no control characters. Used for
/// the ids a host port returns and for a resource named in an audit scope.
pub fn resource_id(id: &str) -> Result<&str> {
    if id.is_empty() || id.len() > 64 || id.chars().any(char::is_control) {
        return Err(crate::Error::bad("invalid resource id"));
    }
    Ok(id)
}

fn checked(owned: Vec<String>) -> Result<Vec<String>> {
    if owned.len() > MAX_OWNED_RESOURCES
        || owned.windows(2).any(|pair| pair[0] >= pair[1])
        || owned.iter().any(|id| resource_id(id).is_err())
    {
        return Err(crate::Error::Unavailable);
    }
    Ok(owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owned_lists_must_be_sorted_unique_and_bounded() {
        let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(checked(ids(&["a", "b"])).unwrap(), ids(&["a", "b"]));
        assert!(checked(Vec::new()).unwrap().is_empty());
        let long = "x".repeat(65);
        for bad in [
            ids(&["b", "a"]),
            ids(&["a", "a"]),
            ids(&[""]),
            ids(&["a\nb"]),
            ids(&[long.as_str()]),
        ] {
            assert!(checked(bad).is_err());
        }
        let many: Vec<String> = (0..=MAX_OWNED_RESOURCES)
            .map(|i| format!("{i:03}"))
            .collect();
        assert!(checked(many).is_err());
        assert_eq!(resource_id(&"x".repeat(64)).unwrap().len(), 64);
    }
}
