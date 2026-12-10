use nooboard_identity::*;

fn context(binding: &str) -> SecretContext {
    SecretContext {
        purpose: "terminal.ssh-auth".into(),
        associated_data: binding.as_bytes().to_vec(),
    }
}
async fn service() -> (IdentityService, Identity) {
    IdentityService::start(IdentityConfig::Ephemeral, IdentityOptions::default())
        .await
        .unwrap()
}

#[tokio::test]
async fn ciphertext_is_randomized_and_bound_to_identity_purpose_and_associated_data() {
    let (mut owner, identity) = service().await;
    let binding = context("config-uuid/password/v1");
    let secret = b"a synthetic test password\0with binary bytes";
    let a = identity
        .seal(binding.clone(), SecretBytes::new(secret.to_vec()))
        .await
        .unwrap();
    let b = identity
        .seal(binding.clone(), SecretBytes::new(secret.to_vec()))
        .await
        .unwrap();
    assert_ne!(a.nonce, b.nonce);
    assert_ne!(a.ciphertext, b.ciphertext);
    assert_eq!(
        identity
            .open(binding.clone(), a.clone())
            .await
            .unwrap()
            .expose_secret(),
        secret
    );
    for other in [
        context("another-config/password/v1"),
        context("config-uuid/private-key/v1"),
        SecretContext {
            purpose: "other-purpose".into(),
            ..binding.clone()
        },
    ] {
        assert_eq!(
            identity.open(other, a.clone()).await.unwrap_err(),
            Error::Authentication
        );
    }
    let (mut other_owner, other) = service().await;
    assert_eq!(
        other.open(binding.clone(), a.clone()).await.unwrap_err(),
        Error::Authentication
    );
    for change_nonce in [false, true] {
        let mut damaged = a.clone();
        if change_nonce {
            damaged.nonce[0] ^= 1;
        } else {
            damaged.ciphertext[0] ^= 1;
        }
        assert_eq!(
            identity.open(binding.clone(), damaged).await.unwrap_err(),
            Error::Authentication
        );
    }
    let mut future = a;
    future.version += 1;
    assert_eq!(
        identity.open(binding, future).await.unwrap_err(),
        Error::UnsupportedVersion
    );
    other_owner.shutdown().await.unwrap();
    owner.shutdown().await.unwrap();
}

#[cfg(not(feature = "native-credentials"))]
#[tokio::test]
async fn disabling_native_credentials_never_silently_generates_an_ephemeral_identity() {
    let error = IdentityService::start(
        IdentityConfig::System {
            profile: "not-opened-by-this-test".into(),
        },
        Default::default(),
    )
    .await
    .err()
    .unwrap();
    assert_eq!(error, Error::UnsupportedStorage);
}
