//! Routes flagged `Idempotent` in the route table pass through the kernel's command idempotency
//! store (C16): a retry with the same key replays the first successful answer, the same key with
//! another body is a conflict. The command reserves its key inside its own unit of work, so a
//! failed command leaves the key free for a retry.
use crate::{
    error::ApiError, guard::access::AuditTenant, guard::audit_reason::AuditReason, host::AdminHost,
};
use axum::{
    Json,
    body::{Body, to_bytes},
    extract::{FromRequestParts, RawPathParams, Request, State},
    http::{Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use flare_admin_iam::api::Actor;
use flare_admin_kernel::api::TenantId;
use flare_admin_kernel::api::persistence::idempotency::{
    CommandKey, IdempotencyStore, Lookup, OwnedCommandKey,
};
use flare_admin_kernel::api::persistence::unit_of_work::with_command;
use sha2::{Digest, Sha256};

const HEADER: &str = "idempotency-key";
/// Matches the router's `DefaultBodyLimit`.
const MAX_REQUEST: usize = 1024 * 1024;

fn digest(query: Option<&str>, reason: Option<&str>, bytes: &[u8]) -> String {
    let mut hash = Sha256::new();
    for field in [query, reason] {
        let field = field.unwrap_or_default().as_bytes();
        hash.update((field.len() as u64).to_be_bytes());
        hash.update(field);
    }
    hash.update(bytes);
    hash.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

pub async fn idempotent<S: AdminHost>(
    State(state): State<S>,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let key = {
        let mut values = request.headers().get_all(HEADER).iter();
        match (values.next(), values.next()) {
            (Some(value), None) => value.to_str().ok().map(str::to_owned),
            _ => None,
        }
    };
    // Reads, and writes without one key, go to the handler, which refuses a missing key.
    let (Some(key), false) = (key, matches!(*request.method(), Method::GET | Method::HEAD)) else {
        return Ok(next.run(request).await);
    };
    let Some(actor) = request.extensions().get::<Actor>().cloned() else {
        return Err(ApiError::forbidden());
    };
    let operation = format!("{} {}", request.method(), request.uri().path());
    let scope = format!(
        "{}@{}",
        actor.id,
        actor.tenant_id.as_deref().unwrap_or("platform")
    );
    let reason = request
        .extensions()
        .get::<AuditReason>()
        .and_then(AuditReason::text)
        .map(str::to_owned);
    let (mut parts, body) = request.into_parts();
    let params: Vec<(String, String)> = RawPathParams::from_request_parts(&mut parts, &state)
        .await
        .map(|params| {
            params
                .iter()
                .map(|(key, value)| (key.to_owned(), value.to_owned()))
                .collect()
        })
        .unwrap_or_default();
    let bytes = to_bytes(body, MAX_REQUEST)
        .await
        .map_err(|_| ApiError::bad("request body too large"))?;
    let request_digest = digest(parts.uri.query(), reason.as_deref(), &bytes);
    let command = CommandKey {
        scope: &scope,
        operation: &operation,
        key: &key,
        digest: &request_digest,
    };
    let store = IdempotencyStore::new(state.pool().clone());
    if let Lookup::Replay { status, body } = store.lookup(&command).await? {
        return replay(&state, &actor, &params, status, body).await;
    }
    let owned = OwnedCommandKey {
        scope: scope.clone(),
        operation: operation.clone(),
        key: key.clone(),
        digest: request_digest.clone(),
    };
    let (response, staged) = with_command(
        owned,
        next.run(Request::from_parts(parts, Body::from(bytes))),
    )
    .await;
    if !response.status().is_success() {
        // The claimant may have committed between the first lookup and this attempt.
        if let Lookup::Replay { status, body } = store.lookup(&command).await? {
            return replay(&state, &actor, &params, status, body).await;
        }
    } else if !staged {
        tracing::error!(%operation, "successful idempotent command returned without a receipt");
        return Err(flare_admin_kernel::api::Error::Unavailable.into());
    }
    Ok(response)
}

/// The stored answer, after the scope check the handler would have made (see
/// [`AdminHost::replay_scope`]).
async fn replay<S: AdminHost>(
    state: &S,
    actor: &Actor,
    params: &[(String, String)],
    status: u16,
    body: serde_json::Value,
) -> Result<Response, ApiError> {
    let status = StatusCode::from_u16(status)
        .map_err(|_| ApiError::from(flare_admin_kernel::api::Error::Unavailable))?;
    let target = match state.replay_scope(actor, params).await {
        Some(decision) => decision?,
        None => {
            let tenant = params.iter().find(|(key, _)| key == "tenant_id");
            match tenant {
                Some((_, tenant)) if actor.tenant_id.is_none() => Some(TenantId::new(tenant)?),
                None if actor.tenant_id.is_none() => None,
                _ => return Err(ApiError::forbidden()),
            }
        }
    };
    let mut response = (status, Json(body)).into_response();
    if let Some(tenant) = target {
        response
            .extensions_mut()
            .insert(AuditTenant(tenant.as_str().to_owned()));
    }
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{FakeHost, actor};

    async fn decide(
        host: &FakeHost,
        tenant: Option<&str>,
        params: &[(&str, &str)],
    ) -> Result<Option<String>, ApiError> {
        let params: Vec<_> = params
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        let response = replay(
            host,
            &actor("7", tenant),
            &params,
            201,
            serde_json::json!({"code":200}),
        )
        .await?;
        assert_eq!(response.status(), StatusCode::CREATED);
        Ok(response
            .extensions()
            .get::<AuditTenant>()
            .map(|t| t.0.clone()))
    }

    #[tokio::test]
    async fn a_replay_rechecks_the_scope_the_handler_would_have_checked() {
        let host = FakeHost::new(Vec::new());
        assert_eq!(decide(&host, None, &[]).await.unwrap(), None);
        assert_eq!(decide(&host, None, &[("id", "9")]).await.unwrap(), None);
        assert_eq!(
            decide(&host, None, &[("tenant_id", "42")]).await.unwrap(),
            Some("42".into())
        );
        assert_eq!(
            decide(&host, None, &[("tenant_id", "x")])
                .await
                .unwrap_err()
                .status,
            StatusCode::BAD_REQUEST
        );
        for params in [&[][..], &[("tenant_id", "42")][..]] {
            assert_eq!(
                decide(&host, Some("42"), params).await.unwrap_err().status,
                StatusCode::FORBIDDEN
            );
        }
    }

    #[tokio::test]
    async fn a_host_decides_the_replay_of_its_own_parameters() {
        let mut host = FakeHost::new(Vec::new());
        host.replay = Some(Ok(Some(TenantId::new("5").unwrap())));
        assert_eq!(
            decide(&host, Some("5"), &[("app_id", "3")]).await.unwrap(),
            Some("5".into())
        );
        host.replay = Some(Ok(None));
        assert_eq!(
            decide(&host, Some("5"), &[("app_id", "3")]).await.unwrap(),
            None
        );
        host.replay = Some(Err(ApiError::forbidden()));
        assert_eq!(
            decide(&host, None, &[("app_id", "3")])
                .await
                .unwrap_err()
                .status,
            StatusCode::FORBIDDEN
        );
    }

    #[test]
    fn digests_are_lowercase_sha256_hex() {
        assert_eq!(
            super::digest(None, None, b""),
            "374708fff7719dd5979ec875d56cd2286f6d3cf7ec317a3b25632aab28ec37bb"
        );
    }
}
