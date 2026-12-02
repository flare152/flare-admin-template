//! 从 JWT 解析出的调用主体（不含 exp），供上层绑定用户 / 角色。

use flare_admin_kernel::AccessTokenClaims;

#[derive(Debug, Clone)]
pub struct IamSubject {
    pub user_id: String,
    pub role: String,
}

impl From<AccessTokenClaims> for IamSubject {
    fn from(c: AccessTokenClaims) -> Self {
        Self {
            user_id: c.sub,
            role: c.role,
        }
    }
}
