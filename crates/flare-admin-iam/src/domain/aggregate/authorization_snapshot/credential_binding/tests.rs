use super::*;
use crate::domain::aggregate::staff_session::{
    StaffSessionIdentity, StaffSessionSigner, StaffSessionVerifier,
};
use ed25519_dalek::{
    SigningKey,
    pkcs8::{EncodePrivateKey, EncodePublicKey},
};
use uuid::Uuid;

const SCOPE: ResourceCredentialScope<'static> = ResourceCredentialScope {
    subject: "300",
    tenant: "42",
    resource_id: "646",
    permission_epoch: 8,
};

#[test]
fn rotation_with_the_same_family_rejects_the_previous_request() {
    let key = SigningKey::generate(&mut rand_core::OsRng);
    let signer = StaffSessionSigner::from_ed25519_pem(
        "iam-1",
        key.to_pkcs8_pem(Default::default()).unwrap().as_bytes(),
    )
    .unwrap();
    let verifier = StaffSessionVerifier::from_ed25519_pem(
        "iam-1",
        key.verifying_key()
            .to_public_key_pem(Default::default())
            .unwrap()
            .as_bytes(),
    )
    .unwrap();
    let sid = Uuid::new_v4().to_string();
    let issue = |jti: &str| {
        let token = signer
            .issue_at(
                StaffSessionIdentity {
                    sub: "300".into(),
                    tenant_id: Some("42".into()),
                    roles: vec!["7".into()],
                    resources: StaffResources::List(vec!["646".into()]),
                    perm_v: 8,
                    must_change_password: false,
                },
                &sid,
                jti,
                &"A".repeat(43),
                1_800_000_000,
            )
            .unwrap();
        verifier.verify_at(&token, 1_800_000_001).unwrap()
    };
    let original = Uuid::new_v4().to_string();
    let rotated = Uuid::new_v4().to_string();
    let proof = issue(&original);
    let until = i64::try_from(proof.as_claims().exp).unwrap() * 1000;
    let first = SCOPE.session_reference(&proof).unwrap();
    let second = SCOPE.session_reference(&issue(&rotated)).unwrap();
    assert!(first.len() <= 256 && !first.contains(&original));
    assert!(SCOPE.matches(&first, &original, until, 8));
    assert!(!SCOPE.matches(&first, &rotated, until, 8));
    assert!(SCOPE.matches(&second, &rotated, until, 8));
    assert!(!SCOPE.matches(&first, &original, until + 1000, 8));
    assert!(!SCOPE.matches(&first, &original, until, 9));
    assert!(!SCOPE.matches(&first, "", until, 8));
    assert!(CredentialGeneration::parse(&format!("session:{sid}")).is_none());
    for other in [
        ResourceCredentialScope {
            subject: "301",
            ..SCOPE
        },
        ResourceCredentialScope {
            tenant: "43",
            ..SCOPE
        },
        ResourceCredentialScope {
            resource_id: "647",
            ..SCOPE
        },
        ResourceCredentialScope {
            permission_epoch: 7,
            ..SCOPE
        },
    ] {
        assert!(other.session_reference(&proof).is_none());
        assert!(!other.matches(&first, &original, until, other.permission_epoch));
    }
}

#[test]
fn personal_token_and_permission_changes_reject_the_original_binding() {
    let digest = [13; 32];
    let current = "0d".repeat(32);
    let reference = SCOPE.personal_token_reference("811", &digest, 999).unwrap();
    assert!(reference.len() <= 256 && !reference.contains(&current));
    assert!(SCOPE.matches(&reference, &current, 999, 8));
    assert!(!SCOPE.matches(&reference, &"0c".repeat(32), 999, 8));
    assert!(!SCOPE.matches(&reference, &current, 999, 0));
    assert!(!SCOPE.matches(&reference, &current, 1000, 8));
    assert!(!SCOPE.matches(&reference, &current, 999, 9));
    let changed = ResourceCredentialScope {
        permission_epoch: 9,
        ..SCOPE
    };
    assert!(!changed.matches(&reference, &current, 999, 9));
    assert!(SCOPE.personal_token_reference("", &digest, 999).is_none());
    assert!(SCOPE.personal_token_reference("811", &digest, 0).is_none());
    for invalid in [
        "",
        "pat:811",
        "bound:pat:811",
        "bound:pat:811:",
        "bound:unknown:811:x",
    ] {
        assert!(CredentialGeneration::parse(invalid).is_none());
    }
    assert!(!SCOPE.matches(&reference.replace(":811:", ":812:"), &current, 999, 8));
    assert!(!SCOPE.matches(&format!("{reference}:extra"), &current, 999, 8));
}
