#[path = "support/identity.rs"]
mod identity;
use nooboard_network::{NetworkService, *};
use std::{future::Future, time::Duration};

fn options(name: &str) -> Options {
    Options {
        device_name: name.into(),
        listen: "127.0.0.1:0".parse().unwrap(),
        pairing_listen: "127.0.0.1:0".parse().unwrap(),
        discovery: false,
        operation_timeout: Duration::from_secs(2),
        ..Options::default()
    }
}
async fn bounded<T>(future: impl Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(15), future)
        .await
        .expect("operation timed out")
}
async fn start(name: &str) -> (NetworkService, Network, NetworkEvents) {
    bounded(NetworkService::start(options(name), dependencies()))
        .await
        .unwrap()
}
async fn wait(service: &Network, condition: impl Fn(&NetworkStatus) -> bool) -> NetworkStatus {
    let mut status = service.subscribe();
    tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            let current = status.borrow_and_update().clone();
            if condition(&current) {
                return current;
            }
            status
                .changed()
                .await
                .unwrap_or_else(|_| panic!("service stopped: {:?}", status.borrow().state));
        }
    })
    .await
    .unwrap_or_else(|_| {
        let s = service.status();
        panic!(
            "state did not converge: {:?}, connections={:?}, transfers={:?}",
            s.state, s.connections, s.transfers
        )
    })
}
fn trust(service: &Network) -> TrustedPeer {
    let status = service.status();
    TrustedPeer {
        identity: status.identity,
        addresses: vec![status.listen_address],
    }
}
async fn link(a: &Network, b: &Network) {
    let mut passive = trust(b);
    passive.addresses.clear();
    a.trust_peer(passive).await.unwrap();
    b.trust_peer(trust(a)).await.unwrap();
    a.trust_peer(trust(b)).await.unwrap();
    let aid = a.status().identity.id;
    let bid = b.status().identity.id;
    wait(a, |s| {
        s.connections.iter().any(|p| p.peer == bid && p.accepting)
    })
    .await;
    wait(b, |s| {
        s.connections.iter().any(|p| p.peer == aid && p.accepting)
    })
    .await;
}
async fn event(events: &mut NetworkEvents) -> NetworkEvent {
    bounded(events.next_event()).await.unwrap()
}
async fn stage(service: &Network, id: &TransferId, peer: &str, expected: TransferStage) {
    wait(service, |s| {
        s.transfers
            .iter()
            .any(|t| &t.id == id && t.peer == peer && !t.incoming && t.stage == expected)
    })
    .await;
}

#[tokio::test]
async fn facade_delivers_exact_text_only_reports_applied_after_application_and_closes_listeners() {
    let (a_service, a, _a_events) = start("sender").await;
    let (b_service, b, mut b_events) = start("receiver").await;
    link(&a, &b).await;
    let peer = b.status().identity.id.clone();
    let text = "  中文🦀\r\n private content ";
    let id = a
        .send(SendRequest::text(vec![peer.clone()], text))
        .await
        .unwrap();
    let NetworkEvent::ContentReady {
        id: incoming,
        content: ReceivedContent::Text(received),
        ..
    } = event(&mut b_events).await
    else {
        panic!("expected text")
    };
    assert_eq!(received, text);
    assert!(
        !a.status()
            .transfers
            .iter()
            .any(|t| t.stage == TransferStage::Applied)
    );
    assert!(!format!("{:?}", b.status()).contains(text));
    b.complete_incoming(incoming, ApplicationOutcome::Applied)
        .await
        .unwrap();
    stage(&a, &id, &peer, TransferStage::Applied).await;
    let address = a.status().listen_address;
    let pairing = a.status().pairing_address;
    let status = a.subscribe();
    bounded(a_service.shutdown()).await.unwrap();
    assert_eq!(status.borrow().state, ServiceState::Stopped);
    let _listener = tokio::net::TcpListener::bind(address).await.unwrap();
    let _pairing = tokio::net::TcpListener::bind(pairing).await.unwrap();
    bounded(b_service.shutdown()).await.unwrap();
}

#[tokio::test]
async fn real_pairing_retries_code_and_requires_persistence_before_activating_trust() {
    let (a_service, a, mut a_events) = start("a").await;
    let (b_service, b, mut b_events) = start("b").await;
    let aid = a
        .start_pairing(vec![b.status().pairing_address])
        .await
        .unwrap();
    let NetworkEvent::PairingOffered { id: bid, .. } = event(&mut b_events).await else {
        panic!("expected pairing offer")
    };
    b.accept_pairing(bid.clone()).await.unwrap();
    let snapshot = wait(&b, |s| {
        s.pairings
            .iter()
            .any(|p| p.id == bid && p.stage == PairingStage::ShowingCode)
    })
    .await;
    let code = snapshot
        .pairings
        .iter()
        .find(|p| p.id == bid)
        .unwrap()
        .code
        .clone()
        .unwrap();
    assert!(!format!("{snapshot:?}").contains(&code));
    wait(&a, |s| {
        s.pairings
            .iter()
            .any(|p| p.id == aid && p.stage == PairingStage::EnteringCode)
    })
    .await;
    a.submit_pairing_code(
        aid.clone(),
        if code == "00000000" {
            "11111111"
        } else {
            "00000000"
        }
        .into(),
    )
    .await
    .unwrap();
    wait(&a, |s| {
        s.pairings
            .iter()
            .any(|p| p.id == aid && p.stage == PairingStage::EnteringCode && p.attempts_left == 2)
    })
    .await;
    a.submit_pairing_code(aid.clone(), code).await.unwrap();
    let NetworkEvent::PairingVerified { id, peer } = event(&mut b_events).await else {
        panic!("expected verified record")
    };
    assert_eq!(id, bid);
    assert_eq!(peer.identity.id, a.status().identity.id);
    assert!(b.status().connections.is_empty());
    // Model the caller persisting the public record as text, without a storage dependency.
    let document = serde_json::to_string(&peer).unwrap();
    assert_eq!(
        serde_json::from_str::<TrustedPeer>(&document).unwrap(),
        peer
    );
    b.complete_pairing(id, true).await.unwrap();
    let NetworkEvent::PairingVerified { id, .. } = event(&mut a_events).await else {
        panic!("expected verified record")
    };
    // A slow local save must not be interpreted by the other side as unpairing.
    tokio::time::sleep(Duration::from_millis(1200)).await;
    assert!(
        b.status()
            .connections
            .iter()
            .all(|p| !p.connected && p.unpaired_notice.is_none())
    );
    a.complete_pairing(id, true).await.unwrap();
    wait(&a, |s| {
        s.pairings
            .iter()
            .any(|p| p.id == aid && p.stage == PairingStage::Completed)
    })
    .await;
    wait(&b, |s| {
        s.pairings
            .iter()
            .any(|p| p.id == bid && p.stage == PairingStage::Completed)
    })
    .await;
    wait(&a, |s| s.connections.iter().any(|p| p.accepting)).await;
    for (service, id) in [(&a, &aid), (&b, &bid)] {
        assert_eq!(
            service.cancel_pairing(id.clone()).await.unwrap_err().kind(),
            ErrorKind::NotFound
        );
    }
    let a_final = a.subscribe();
    let b_final = b.subscribe();
    bounded(a_service.shutdown()).await.unwrap();
    bounded(b_service.shutdown()).await.unwrap();
    for (status, id) in [(a_final, aid), (b_final, bid)] {
        let snapshot = status.borrow();
        let pairing = snapshot.pairings.iter().find(|p| p.id == id).unwrap();
        assert_eq!(
            pairing.stage,
            PairingStage::Completed,
            "rejected cancellation changed a completed pairing"
        );
        assert_eq!(pairing.error, None);
    }
}

#[tokio::test]
async fn failed_pairing_persistence_never_activates_trust() {
    let (a_service, a, _a_events) = start("a").await;
    let (b_service, b, mut b_events) = start("b").await;
    let aid = a
        .start_pairing(vec![b.status().pairing_address])
        .await
        .unwrap();
    let NetworkEvent::PairingOffered { id: bid, .. } = event(&mut b_events).await else {
        panic!()
    };
    b.accept_pairing(bid.clone()).await.unwrap();
    let snapshot = wait(&b, |s| {
        s.pairings.iter().any(|p| p.id == bid && p.code.is_some())
    })
    .await;
    let code = snapshot
        .pairings
        .iter()
        .find(|p| p.id == bid)
        .unwrap()
        .code
        .clone()
        .unwrap();
    wait(&a, |s| {
        s.pairings
            .iter()
            .any(|p| p.id == aid && p.stage == PairingStage::EnteringCode)
    })
    .await;
    a.submit_pairing_code(aid, code).await.unwrap();
    let NetworkEvent::PairingVerified { id, .. } = event(&mut b_events).await else {
        panic!()
    };
    b.complete_pairing(id, false).await.unwrap();
    wait(&b, |s| {
        s.pairings
            .iter()
            .any(|p| p.id == bid && p.stage == PairingStage::Failed)
    })
    .await;
    assert!(a.status().connections.is_empty());
    assert!(b.status().connections.is_empty());
    let original_error = b
        .status()
        .pairings
        .iter()
        .find(|p| p.id == bid)
        .unwrap()
        .error;
    assert_eq!(
        b.cancel_pairing(bid.clone()).await.unwrap_err().kind(),
        ErrorKind::NotFound
    );
    let b_final = b.subscribe();
    bounded(a_service.shutdown()).await.unwrap();
    bounded(b_service.shutdown()).await.unwrap();
    let snapshot = b_final.borrow();
    let pairing = snapshot.pairings.iter().find(|p| p.id == bid).unwrap();
    assert_eq!(pairing.stage, PairingStage::Failed);
    assert_eq!(
        pairing.error, original_error,
        "rejected cancellation replaced the original failure"
    );
}

#[tokio::test]
async fn shutdown_after_file_publication_reports_saved_and_waits_for_workers() {
    let (a_service, a, _a_events) = start("a").await;
    let (b_service, b, mut b_events) = start("b").await;
    link(&a, &b).await;
    let source = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(source.path(), b"published content").unwrap();
    let destination = tempfile::tempdir().unwrap();
    a.send(SendRequest {
        targets: vec![b.status().identity.id],
        content: OutgoingContent::Files(vec![source.path().into()]),
        queue: QueuePolicy::Append,
    })
    .await
    .unwrap();
    let NetworkEvent::IncomingOffer { id, .. } = event(&mut b_events).await else {
        panic!()
    };
    b.decide_incoming(
        id,
        ReceiveDecision::Accept {
            directory: Some(destination.path().into()),
        },
    )
    .await
    .unwrap();
    let NetworkEvent::ContentReady {
        content: ReceivedContent::Files(paths),
        ..
    } = event(&mut b_events).await
    else {
        panic!()
    };
    let status = b.subscribe();
    bounded(b_service.shutdown()).await.unwrap();
    assert!(
        status
            .borrow()
            .transfers
            .iter()
            .any(|t| t.incoming && t.stage == TransferStage::Saved)
    );
    assert_eq!(std::fs::read(&paths[0]).unwrap(), b"published content");
    assert_eq!(std::fs::read_dir(destination.path()).unwrap().count(), 1);
    bounded(a_service.shutdown()).await.unwrap();
}

#[tokio::test]
async fn cancelling_one_destination_keeps_shared_content_available_to_the_other() {
    let (a_service, a, _a_events) = start("sender").await;
    let (b_service, b, _b_events) = start("cancelled").await;
    let (c_service, c, mut c_events) = start("receiver").await;
    link(&a, &b).await;
    link(&a, &c).await;
    let source = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(source.path(), vec![7u8; 1024 * 1024]).unwrap();
    let b_id = b.status().identity.id;
    let c_id = c.status().identity.id;
    let id = a
        .send(SendRequest {
            targets: vec![b_id.clone(), c_id.clone()],
            content: OutgoingContent::Files(vec![source.path().into()]),
            queue: QueuePolicy::Append,
        })
        .await
        .unwrap();
    a.cancel_delivery(b_id.clone(), id.clone()).await.unwrap();
    let NetworkEvent::IncomingOffer {
        id: incoming,
        transfer_id,
        ..
    } = event(&mut c_events).await
    else {
        panic!("expected offer")
    };
    assert_eq!(transfer_id, id);
    let destination = tempfile::tempdir().unwrap();
    c.decide_incoming(
        incoming,
        ReceiveDecision::Accept {
            directory: Some(destination.path().into()),
        },
    )
    .await
    .unwrap();
    let NetworkEvent::ContentReady {
        id: incoming,
        transfer_id,
        ..
    } = event(&mut c_events).await
    else {
        panic!("expected content")
    };
    assert_eq!(transfer_id, id);
    c.complete_incoming(incoming, ApplicationOutcome::Applied)
        .await
        .unwrap();
    stage(&a, &id, &b_id, TransferStage::Cancelled).await;
    stage(&a, &id, &c_id, TransferStage::Applied).await;
    a_service.shutdown().await.unwrap();
    b_service.shutdown().await.unwrap();
    c_service.shutdown().await.unwrap();
}

#[tokio::test]
async fn online_unpair_notifies_the_peer_and_keeps_information_until_removed() {
    let (sa, a, mut ae) = start("a").await;
    let (sb, b, mut be) = start("b").await;
    // B has no dial address, so the first receipt must travel over the live session.
    let mut passive = trust(&a);
    passive.addresses.clear();
    b.trust_peer(passive).await.unwrap();
    a.trust_peer(trust(&b)).await.unwrap();
    wait(&a, |s| s.connections.iter().any(|p| p.accepting)).await;
    wait(&b, |s| s.connections.iter().any(|p| p.accepting)).await;
    let aid = a.status().identity.id;
    let bid = b.status().identity.id;
    // An unrelated trust update must not invalidate a revocation on this live session.
    let (sc, c, _ce) = start("c").await;
    let mut other = trust(&c);
    other.addresses.clear();
    b.trust_peer(other).await.unwrap();
    sc.shutdown().await.unwrap();
    a.revoke_peer(bid).await.unwrap();
    let status = wait(&b, |s| {
        s.connections
            .iter()
            .any(|p| p.peer == aid && p.unpaired_notice.is_some())
    })
    .await;
    let peer = status.connections.iter().find(|p| p.peer == aid).unwrap();
    assert!(!peer.connected);
    let notice = peer.unpaired_notice;
    tokio::time::sleep(Duration::from_millis(1200)).await;
    assert_eq!(
        b.status()
            .connections
            .iter()
            .find(|p| p.peer == aid)
            .unwrap()
            .unpaired_notice,
        notice
    );
    // A caller-authorized new pairing clears the receipt and restores connectivity.
    let pair_id = a
        .start_pairing(vec![b.status().pairing_address])
        .await
        .unwrap();
    let NetworkEvent::PairingOffered { id: offered, .. } = event(&mut be).await else {
        panic!("pairing offer")
    };
    b.accept_pairing(offered.clone()).await.unwrap();
    let status = wait(&b, |s| {
        s.pairings
            .iter()
            .any(|p| p.id == offered && p.code.is_some())
    })
    .await;
    let code = status
        .pairings
        .iter()
        .find(|p| p.id == offered)
        .unwrap()
        .code
        .clone()
        .unwrap();
    wait(&a, |s| {
        s.pairings
            .iter()
            .any(|p| p.id == pair_id && p.stage == PairingStage::EnteringCode)
    })
    .await;
    a.submit_pairing_code(pair_id, code).await.unwrap();
    let NetworkEvent::PairingVerified { id, .. } = event(&mut be).await else {
        panic!("verified")
    };
    b.complete_pairing(id, true).await.unwrap();
    let NetworkEvent::PairingVerified { id, .. } = event(&mut ae).await else {
        panic!("verified")
    };
    a.complete_pairing(id, true).await.unwrap();
    wait(&a, |s| s.connections.iter().any(|p| p.accepting)).await;
    wait(&b, |s| s.connections.iter().any(|p| p.accepting)).await;
    assert!(
        b.status()
            .connections
            .iter()
            .find(|p| p.peer == aid)
            .unwrap()
            .unpaired_notice
            .is_none()
    );
    bounded(sa.shutdown()).await.unwrap();
    bounded(sb.shutdown()).await.unwrap();
}

fn dependencies() -> NetworkDependencies {
    NetworkDependencies {
        identity: identity::generate(),
    }
}
