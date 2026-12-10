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

#[tokio::test]
async fn stopped_requests_preserve_validation_priority() {
    let (mut owner, identity) = IdentityService::start(
        IdentityConfig::Ephemeral,
        IdentityOptions {
            max_signing_bytes: 1,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let scheme = identity.public_identity().signature_schemes[0];
    owner.shutdown().await.unwrap();

    assert_eq!(
        identity.sign(scheme, vec![0; 2]).await.unwrap_err(),
        Error::InvalidInput
    );
    assert_eq!(
        identity.sign_blocking(scheme, &[0; 2]).unwrap_err(),
        Error::Stopped
    );
    let mut sealed = SealedSecret {
        version: 2,
        nonce: [0; 24],
        ciphertext: Vec::new(),
    };
    let invalid_context = SecretContext {
        purpose: String::new(),
        associated_data: Vec::new(),
    };
    assert_eq!(
        identity
            .open(invalid_context, sealed.clone())
            .await
            .unwrap_err(),
        Error::InvalidInput
    );
    assert_eq!(
        identity
            .open(context("v1"), sealed.clone())
            .await
            .unwrap_err(),
        Error::UnsupportedVersion
    );
    sealed.version = 1;
    assert_eq!(
        identity
            .open(context("v1"), sealed.clone())
            .await
            .unwrap_err(),
        Error::InvalidInput
    );
    sealed.ciphertext.resize(16, 0);
    assert_eq!(
        identity.open(context("v1"), sealed).await.unwrap_err(),
        Error::Stopped
    );
}

#[tokio::test]
async fn system_profile_is_validated_before_storage_selection() {
    for profile in [String::new(), "a\nb".to_owned(), "a".repeat(257)] {
        let result =
            IdentityService::start(IdentityConfig::System { profile }, Default::default()).await;
        assert_eq!(result.err().unwrap(), Error::InvalidInput);
    }
    #[cfg(not(feature = "native-credentials"))]
    {
        let config = IdentityConfig::System {
            profile: "valid-profile".into(),
        };
        let result = IdentityService::start(config, Default::default()).await;
        assert_eq!(result.err().unwrap(), Error::UnsupportedStorage);
    }
}
