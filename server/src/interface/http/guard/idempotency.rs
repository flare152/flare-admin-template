//! Routes flagged `Idempotent` in the route table pass through the kernel's command idempotency
//! store (C16): a retry with the same key replays the first successful answer, the same key with
//! another body is a conflict. The command reserves its key inside its own unit of work, so a
//! failed command leaves the key free for a retry.
use crate::{AppState, error::ApiError, interface::http::guard::audit_reason::AuditReason};
use axum::{
    Json,
    body::{Body, to_bytes},
    extract::{FromRequestParts, RawPathParams, Request, State},
    http::{Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use flare_admin_iam::api::Actor;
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

pub async fn idempotent(
    State(state): State<AppState>,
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
    let target = RawPathParams::from_request_parts(&mut parts, &state)
        .await
        .ok()
        .and_then(|params| {
            params
                .iter()
                .find(|(key, _)| matches!(*key, "tenant_id"))
                .map(|(key, value)| (key.to_owned(), value.to_owned()))
        });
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
    let store = IdempotencyStore::new(state.pool.clone());
    if let Lookup::Replay { status, body } = store.lookup(&command).await? {
        return replay(&actor, target.as_ref(), status, body).await;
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
            return replay(&actor, target.as_ref(), status, body).await;
        }
    } else if !staged {
        tracing::error!(%operation, "successful idempotent command returned without a receipt");
        return Err(flare_admin_kernel::api::Error::Unavailable.into());
    }
    Ok(response)
}

async fn replay(
    actor: &Actor,
    target: Option<&(String, String)>,
    status: u16,
    body: serde_json::Value,
) -> Result<Response, ApiError> {
    let status = StatusCode::from_u16(status)
        .map_err(|_| ApiError::from(flare_admin_kernel::api::Error::Unavailable))?;
    let mut response = (status, Json(body)).into_response();
    match target.map(|(key, value)| (key.as_str(), value.as_str())) {
        Some(("tenant_id", tenant)) if actor.tenant_id.is_none() => {
            let scope = crate::interface::http::guard::scope::scope(actor, tenant)?;
            response
                .extensions_mut()
                .insert(crate::interface::http::guard::access::AuditTenant(
                    scope.target().as_str().to_owned(),
                ));
        }
        None if actor.tenant_id.is_none() => {}
        _ => return Err(ApiError::forbidden()),
    }
    Ok(response)
}

#[cfg(test)]
mod tests {
    #[test]
    fn digests_are_lowercase_sha256_hex() {
        assert_eq!(
            super::digest(None, None, b""),
            "374708fff7719dd5979ec875d56cd2286f6d3cf7ec317a3b25632aab28ec37bb"
        );
    }
}
