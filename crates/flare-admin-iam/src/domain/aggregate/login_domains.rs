use flare_admin_kernel::{Error, Result};
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DomainBinding {
    pub hostname: String,
    pub tenant_id: String,
}

impl DomainBinding {
    pub fn validate(&self) -> Result<()> {
        flare_admin_kernel::TenantId::new(&self.tenant_id)?;
        if self.hostname != normalize_host(&self.hostname)? {
            return Err(Error::bad("error.domain.lowercase"));
        }
        Ok(())
    }
}

pub fn normalize_host(value: &str) -> Result<String> {
    let name = value.trim_end_matches('.').to_ascii_lowercase();
    if name.is_empty()
        || name.len() > 253
        || !name.split('.').all(|l| {
            !l.is_empty()
                && l.len() <= 63
                && !l.starts_with('-')
                && !l.ends_with('-')
                && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
    {
        return Err(Error::bad("error.domain.invalid"));
    }
    Ok(name)
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AppMode {
    Single,
    Multi,
}

#[derive(Clone)]
pub struct Deployment {
    pub mode: AppMode,
    pub default_tenant_code: String,
    pub entry_hosts: Vec<String>,
}

#[derive(Clone)]
pub struct Realm {
    pub tenant_id: String,
    pub tenant_code: String,
    pub dedicated: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    // Moved, not a new assertion or an executed receipt.
    #[test]
    fn rejects_domain_paths() {
        assert!(normalize_host("https://a.example.com/path").is_err());
        assert_eq!(normalize_host("A.Example.com.").unwrap(), "a.example.com");
    }
}
