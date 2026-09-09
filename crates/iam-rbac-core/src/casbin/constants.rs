//! Casbin 内存模型用的主体 / 资源常量与静态策略表。
//!
//! 与 JWT `role`、IAM 库表角色 **无关**；仅供纯内存 RBAC 演示或兼容路径。

pub const SUB_MEMBER: &str = "member";
pub const SUB_MANAGER: &str = "manager";
pub const SUB_ADMIN: &str = "admin";

pub const ACT_READ: &str = "read";
pub const ACT_WRITE: &str = "write";

pub const OBJ_ADMIN_ME: &str = "admin:me";
pub const OBJ_RBAC_TENANTS: &str = "admin:rbac:tenants";
pub const OBJ_RBAC_ROLES: &str = "admin:rbac:roles";
pub const OBJ_RBAC_PERMISSIONS: &str = "admin:rbac:permissions";
pub const OBJ_RBAC_ASSIGNMENTS: &str = "admin:rbac:assignments";
pub const OBJ_ADMIN_SETTINGS: &str = "admin:settings";

pub(super) const MODEL_CONF: &str = r#"
[request_definition]
r = sub, obj, act

[policy_definition]
p = sub, obj, act

[role_definition]
g = _, _

[policy_effect]
e = some(where (p.eft == allow))

[matchers]
m = g(r.sub, p.sub) && r.obj == p.obj && r.act == p.act
"#;

pub(super) const RBAC_POLICIES: &[(&str, &str, &str)] = &[
    (SUB_MEMBER, OBJ_ADMIN_ME, ACT_READ),
    (SUB_MANAGER, OBJ_RBAC_ROLES, ACT_READ),
    (SUB_MANAGER, OBJ_RBAC_PERMISSIONS, ACT_READ),
    (SUB_MANAGER, OBJ_RBAC_ASSIGNMENTS, ACT_READ),
    (SUB_ADMIN, OBJ_RBAC_TENANTS, ACT_READ),
    (SUB_ADMIN, OBJ_RBAC_TENANTS, ACT_WRITE),
    (SUB_ADMIN, OBJ_RBAC_ROLES, ACT_READ),
    (SUB_ADMIN, OBJ_RBAC_ROLES, ACT_WRITE),
    (SUB_ADMIN, OBJ_RBAC_PERMISSIONS, ACT_READ),
    (SUB_ADMIN, OBJ_RBAC_PERMISSIONS, ACT_WRITE),
    (SUB_ADMIN, OBJ_RBAC_ASSIGNMENTS, ACT_READ),
    (SUB_ADMIN, OBJ_RBAC_ASSIGNMENTS, ACT_WRITE),
    (SUB_ADMIN, OBJ_ADMIN_SETTINGS, ACT_READ),
    (SUB_ADMIN, OBJ_ADMIN_SETTINGS, ACT_WRITE),
];

pub(super) const ROLE_INHERITS: &[(&str, &str)] =
    &[(SUB_MANAGER, SUB_MEMBER), (SUB_ADMIN, SUB_MANAGER)];
