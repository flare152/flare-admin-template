//! Pure evaluator for composition-authored role rules, not an authorization bypass.
//! Only migrate/provisioning may turn a selection into persisted role grants. Unknown
//! read semantics fail closed; tenant selections always intersect their pool.
use crate::IamCoreError;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ScopeType {
    Platform,
    Tenant,
}
impl ScopeType {
    /// The value `scope_type` columns store.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Platform => "platform",
            Self::Tenant => "tenant",
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoleRule {
    pub key: String,
    pub name: String,
    pub scope_type: ScopeType,
    pub restrict_to_pool: bool,
    allow: Vec<Selector>,
    deny: Vec<Selector>,
}

#[derive(Debug, Deserialize)]
#[serde(
    tag = "kind",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
enum Selector {
    Exact(String),
    Subtree(String),
    // Used only where the reviewed policy explicitly preserves a historical prefix.
    Prefix(String),
    ReadSubtree(String),
    Read,
    Pool,
    Pattern(String),
}

#[derive(Debug)]
enum CompiledSelector {
    Exact(String),
    Subtree(String),
    Prefix(String),
    ReadSubtree(String),
    Read,
    Pool,
    Pattern(regex::Regex),
}

/// Read facts must come from the compiler-executed directory, never from an
/// HTTP caller or a guessed `:read` suffix. `None` means not classified.
#[derive(Clone, Copy, Debug, Default)]
pub struct PermissionFacts {
    pub read_only: Option<bool>,
    pub platform_only: bool,
}

#[derive(Debug)]
struct CompiledRole {
    rule: RoleRule,
    allow: Vec<CompiledSelector>,
    deny: Vec<CompiledSelector>,
}

/// The rules in the order the catalog declares them, which is also their display priority.
#[derive(Debug)]
pub struct BuiltinRoles(Vec<CompiledRole>);

fn invalid() -> IamCoreError {
    IamCoreError::Validation("invalid builtin role rules".into())
}

fn valid_code(code: &str) -> bool {
    !code.is_empty()
        && code.len() <= 200
        && code.as_bytes()[0].is_ascii_alphanumeric()
        && code
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b":_-".contains(&b))
}

fn compile(selector: &Selector, scope: ScopeType) -> Result<CompiledSelector, IamCoreError> {
    let value = match selector {
        Selector::Exact(v)
        | Selector::Subtree(v)
        | Selector::Prefix(v)
        | Selector::ReadSubtree(v) => {
            if !valid_code(v) {
                return Err(invalid());
            }
            v.clone()
        }
        Selector::Read => return Ok(CompiledSelector::Read),
        Selector::Pool if scope == ScopeType::Tenant => return Ok(CompiledSelector::Pool),
        Selector::Pool => return Err(invalid()),
        Selector::Pattern(v) => {
            if v.is_empty() || v.len() > 2048 {
                return Err(invalid());
            }
            return regex::RegexBuilder::new(v)
                .size_limit(256 * 1024)
                .build()
                .map(CompiledSelector::Pattern)
                .map_err(|_| invalid());
        }
    };
    Ok(match selector {
        Selector::Exact(_) => CompiledSelector::Exact(value),
        Selector::Subtree(_) => CompiledSelector::Subtree(value),
        Selector::Prefix(_) => CompiledSelector::Prefix(value),
        Selector::ReadSubtree(_) => CompiledSelector::ReadSubtree(value),
        _ => return Err(invalid()),
    })
}

fn subtree(code: &str, root: &str) -> bool {
    code == root
        || code
            .strip_prefix(root)
            .is_some_and(|tail| tail.starts_with(':'))
}

impl CompiledSelector {
    fn matches(&self, code: &str, facts: PermissionFacts, in_pool: bool) -> bool {
        match self {
            Self::Exact(v) => code == v,
            Self::Subtree(v) => subtree(code, v),
            Self::Prefix(v) => code.starts_with(v),
            Self::ReadSubtree(v) => facts.read_only == Some(true) && subtree(code, v),
            Self::Read => facts.read_only == Some(true),
            Self::Pool => in_pool,
            Self::Pattern(v) => v.is_match(code),
        }
    }
}

impl BuiltinRoles {
    pub fn parse(rules: Vec<RoleRule>) -> Result<Self, IamCoreError> {
        if rules.is_empty() || rules.len() > 64 {
            return Err(invalid());
        }
        let mut compiled: Vec<CompiledRole> = Vec::with_capacity(rules.len());
        for rule in rules {
            // A key is a `platform_iam.builtin_roles` row: at most 64 bytes.
            if !valid_code(&rule.key)
                || rule.key.len() > 64
                || rule.name.is_empty()
                || rule.name.len() > 200
                || rule.restrict_to_pool != (rule.scope_type == ScopeType::Tenant)
                || rule.allow.is_empty()
                || rule.allow.len() > 64
                || rule.deny.len() > 64
            {
                return Err(invalid());
            }
            let allow = rule
                .allow
                .iter()
                .map(|s| compile(s, rule.scope_type))
                .collect::<Result<_, _>>()?;
            let deny = rule
                .deny
                .iter()
                .map(|s| compile(s, rule.scope_type))
                .collect::<Result<_, _>>()?;
            if compiled.iter().any(|role| role.rule.key == rule.key) {
                return Err(invalid());
            }
            compiled.push(CompiledRole { rule, allow, deny });
        }
        Ok(Self(compiled))
    }

    pub fn rules(&self) -> impl Iterator<Item = &RoleRule> {
        self.0.iter().map(|role| &role.rule)
    }

    /// `universe` is the complete persisted permission directory. No new code is
    /// invented by an allow rule; denial wins, including a tenant's platform fence.
    pub fn select(
        &self,
        key: &str,
        universe: &BTreeMap<String, PermissionFacts>,
        tenant_pool: &BTreeSet<String>,
    ) -> Result<BTreeSet<String>, IamCoreError> {
        let role = self
            .0
            .iter()
            .find(|role| role.rule.key == key)
            .ok_or_else(invalid)?;
        Ok(universe
            .iter()
            .filter_map(|(code, facts)| {
                let in_pool = tenant_pool.contains(code);
                let scope_allowed = role.rule.scope_type == ScopeType::Platform
                    || (in_pool && !facts.platform_only);
                (scope_allowed
                    && role
                        .allow
                        .iter()
                        .any(|s| s.matches(code.trim(), *facts, in_pool))
                    && !role
                        .deny
                        .iter()
                        .any(|s| s.matches(code.trim(), *facts, in_pool)))
                .then(|| code.clone())
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn rule(scope: &str, allow: Value, deny: Value) -> Value {
        json!({"key":"test","name":"test","scope_type":scope,
            "restrict_to_pool":scope=="tenant","allow":allow,"deny":deny})
    }
    fn catalog(rule: Value) -> BuiltinRoles {
        BuiltinRoles::parse(serde_json::from_value(json!([rule])).unwrap()).unwrap()
    }
    fn universe() -> BTreeMap<String, PermissionFacts> {
        BTreeMap::from([
            (
                "im:users".into(),
                PermissionFacts {
                    read_only: Some(true),
                    platform_only: false,
                },
            ),
            (
                "im:users:freeze".into(),
                PermissionFacts {
                    read_only: Some(false),
                    platform_only: false,
                },
            ),
            ("im:users-extra".into(), PermissionFacts::default()),
            ("im:users:read".into(), PermissionFacts::default()),
            (
                "platform:audit:read".into(),
                PermissionFacts {
                    read_only: Some(true),
                    platform_only: true,
                },
            ),
        ])
    }

    #[test]
    fn read_rules_do_not_guess_from_a_suffix_or_missing_metadata() {
        let roles = catalog(rule("platform", json!([{"kind":"read"}]), json!([])));
        assert_eq!(
            roles.select("test", &universe(), &BTreeSet::new()).unwrap(),
            BTreeSet::from(["im:users".into(), "platform:audit:read".into()])
        );
    }

    #[test]
    fn tenant_pool_and_platform_fence_apply_even_to_pool_all() {
        let roles = catalog(rule("tenant", json!([{"kind":"pool"}]), json!([])));
        let all = universe();
        let pool = BTreeSet::from(["im:users".into(), "platform:audit:read".into()]);
        assert_eq!(
            roles.select("test", &all, &pool).unwrap(),
            BTreeSet::from(["im:users".into()])
        );
        assert!(
            roles
                .select("test", &all, &BTreeSet::new())
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn subtree_is_bounded_and_deny_overrides_allow() {
        let roles = catalog(rule(
            "platform",
            json!([{"kind":"subtree","value":"im:users"}]),
            json!([{"kind":"exact","value":"im:users:freeze"}]),
        ));
        assert_eq!(
            roles.select("test", &universe(), &BTreeSet::new()).unwrap(),
            BTreeSet::from(["im:users".into(), "im:users:read".into()])
        );
    }

    #[test]
    fn unknown_roles_duplicate_keys_and_invalid_selectors_fail_closed() {
        let r = rule("platform", json!([{"kind":"read"}]), json!([]));
        let roles = catalog(r.clone());
        assert!(
            roles
                .select("missing", &universe(), &BTreeSet::new())
                .is_err()
        );
        assert!(
            BuiltinRoles::parse(serde_json::from_value(json!([r.clone(), r])).unwrap()).is_err()
        );
        for selector in [
            json!({"kind":"unknown"}),
            json!({"kind":"read","value":"unexpected"}),
            json!({"kind":"subtree","value":"im","unknown":true}),
        ] {
            assert!(
                serde_json::from_value::<Vec<RoleRule>>(json!([rule(
                    "platform",
                    json!([selector]),
                    json!([])
                )]))
                .is_err()
            );
        }
        for selector in [
            json!({"kind":"pool"}),
            json!({"kind":"pattern","value":"["}),
            json!({"kind":"exact","value":" space"}),
        ] {
            let rules =
                serde_json::from_value(json!([rule("platform", json!([selector]), json!([]))]))
                    .unwrap();
            assert!(BuiltinRoles::parse(rules).is_err());
        }
    }

    #[test]
    fn tenant_cannot_opt_out_of_pool_restriction() {
        let mut r = rule("tenant", json!([{"kind":"pool"}]), json!([]));
        r["restrict_to_pool"] = false.into();
        assert!(BuiltinRoles::parse(serde_json::from_value(json!([r])).unwrap()).is_err());
    }
}
