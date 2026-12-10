use crate::{connections::transport::tls_tcp::TlsConfig, error::Failure};
use tokio::net::TcpListener;

#[tokio::test]
async fn untrusted_identity_cannot_establish_a_business_connection() {
    let a = crate::test_identity::generate();
    let b = crate::test_identity::generate();
    let stranger = crate::test_identity::generate();
    for (server_certificate, client_certificate, client_is_unpaired) in [
        (b.certificate(), stranger.certificate(), true),
        (stranger.certificate(), a.certificate(), false),
    ] {
        let client = TlsConfig::new(&a, server_certificate).unwrap();
        let server = TlsConfig::new(&b, client_certificate).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let accept =
            tokio::spawn(async move { server.accept(listener.accept().await.unwrap().0).await });
        let connected = client.connect(&address).await;
        let accepted = accept.await.unwrap();
        if client_is_unpaired {
            assert!(matches!(connected, Err(Failure::Unpaired)));
            assert!(matches!(accepted, Err(Failure::Unpaired)));
        } else {
            assert!(connected.is_err());
            assert!(accepted.is_err());
        }
    }
}

#[tokio::test]
async fn another_trusted_server_cannot_revoke_the_expected_peer() {
    let client = crate::test_identity::generate();
    let expected = crate::test_identity::generate();
    let other = crate::test_identity::generate();
    let cc = TlsConfig::with_peers(
        &client,
        &[
            expected.certificate().to_vec(),
            other.certificate().to_vec(),
        ],
    )
    .unwrap();
    let server = TlsConfig::with_peers(&other, &[]).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let accept =
        tokio::spawn(async move { server.accept(listener.accept().await.unwrap().0).await });
    assert!(matches!(
        cc.connect_peer(&address, &expected.noob_id().unwrap())
            .await,
        Err(Failure::Identity)
    ));
    assert!(accept.await.unwrap().is_err());
}
