//! HS256 Bearer access token：签发、校验、在过期后宽限窗口内续签。

use chrono::{Duration, Utc};
use jsonwebtoken::{DecodingKey, EncodingKey, Header, Validation, decode, encode};
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AccessTokenClaims {
    pub sub: String,
    pub jti: String,
    pub exp: i64,
    pub iat: i64,
    pub role: String,
    /// 管理端多租户上下文；旧 token 缺省字段时反序列化为 `None`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tenant_id: Option<String>,
}

impl AccessTokenClaims {
    pub fn tenant_id_trimmed(&self) -> Option<&str> {
        self.tenant_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }
}

#[derive(Debug, thiserror::Error)]
pub enum JwtError {
    #[error(transparent)]
    Token(#[from] jsonwebtoken::errors::Error),
    #[error("token expired beyond refresh grace window")]
    RefreshDenied,
    /// 除平台 `super_admin` 外，access token 必须携带非空 `tenant_id`。
    #[error("tenant_id claim required except for platform super_admin role")]
    MissingTenantClaim,
}

/// HS256 access token 签发器。
#[derive(Clone)]
pub struct Hs256AccessJwt {
    secret: String,
    ttl_secs: i64,
}

impl Hs256AccessJwt {
    pub fn new(secret: impl Into<String>, ttl_secs: i64) -> Self {
        Self {
            secret: secret.into(),
            ttl_secs,
        }
    }

    pub fn ttl_secs(&self) -> i64 {
        self.ttl_secs
    }

    fn encoding_key(&self) -> EncodingKey {
        EncodingKey::from_secret(self.secret.as_bytes())
    }

    fn decoding_key(&self) -> DecodingKey {
        DecodingKey::from_secret(self.secret.as_bytes())
    }

    pub fn issue(
        &self,
        sub: &str,
        role: &str,
        tenant_id: Option<&str>,
    ) -> Result<String, JwtError> {
        let role_trim = role.trim();
        if role_trim != "super_admin" {
            let tid = tenant_id.map(str::trim).filter(|s| !s.is_empty());
            if tid.is_none() {
                return Err(JwtError::MissingTenantClaim);
            }
        }
        let now = Utc::now();
        let exp = now + Duration::seconds(self.ttl_secs);
        let tenant_id = tenant_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let claims = AccessTokenClaims {
            sub: sub.to_string(),
            jti: uuid::Uuid::new_v4().to_string(),
            exp: exp.timestamp(),
            iat: now.timestamp(),
            role: role.to_string(),
            tenant_id,
        };
        encode(&Header::default(), &claims, &self.encoding_key()).map_err(JwtError::Token)
    }

    pub fn validate(&self, token: &str) -> Result<AccessTokenClaims, jsonwebtoken::errors::Error> {
        decode::<AccessTokenClaims>(token, &self.decoding_key(), &Validation::default())
            .map(|data| data.claims)
    }

    /// 校验签名后，若当前时间未超过 `exp + grace_secs_after_exp`，则签发新 access。
    /// 用于滑动续签：已过 `exp` 但在宽限内仍可换新 token。
    pub fn refresh_within(
        &self,
        token: &str,
        grace_secs_after_exp: i64,
    ) -> Result<String, JwtError> {
        let mut validation = Validation::default();
        validation.validate_exp = false;
        let claims = decode::<AccessTokenClaims>(token, &self.decoding_key(), &validation)
            .map_err(JwtError::Token)?
            .claims;
        let now = Utc::now().timestamp();
        if claims.exp + grace_secs_after_exp < now {
            return Err(JwtError::RefreshDenied);
        }
        self.issue(&claims.sub, &claims.role, claims.tenant_id.as_deref())
    }
}
