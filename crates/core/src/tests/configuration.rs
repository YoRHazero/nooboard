use super::*;

#[tokio::test]
async fn rejected_persistence_does_not_publish_unsaved_settings_and_restart_requirement_is_honest()
{
    let clipboard = Clipboard::new();
    let (mut service, app) = start(&clipboard).await;
    let original = app.status().settings;
    let directory = tempfile::tempdir().unwrap();
    let mut oversized = original.clone();
    // A rooted `/...` path is not absolute on Windows. Pass configuration
    // validation on every platform, then exercise the storage value limit.
    oversized.receive_directory = Some(directory.path().join("a".repeat(1024 * 1024)));
    oversized.validate().unwrap();
    let error = app.set_settings(oversized).await.unwrap_err();
    assert!(
        matches!(
            &error,
            Error::Storage(error) if error.kind() == nooboard_storage::ErrorKind::InvalidInput
        ),
        "expected storage to reject the oversized setting: {error:?}"
    );
    assert_eq!(app.status().settings, original);
    app.set_settings(Settings {
        device_name: "new name".into(),
        ..original
    })
    .await
    .unwrap();
    assert!(app.status().restart_required);
    assert_eq!(app.status().settings.device_name, "new name");
    service.shutdown().await.unwrap();
}
#[tokio::test]
async fn concurrent_device_configuration_changes_merge_against_latest_document() {
    let a = Clipboard::new();
    let b = Clipboard::new();
    let c = Clipboard::new();
    let (mut sa, aa) = start(&a).await;
    let (mut sb, ab) = start(&b).await;
    let (mut sc, ac) = start(&c).await;
    let (x, y) = tokio::join!(aa.trust_peer(fixture(&ab)), aa.trust_peer(fixture(&ac)));
    x.unwrap();
    y.unwrap();
    wait(&aa, |s| s.status.peers.len() == 2).await;
    let (x, y) = tokio::join!(
        aa.select_targets(vec![ab.status().noob_id]),
        aa.set_settings(Settings {
            history_days: 9,
            ..aa.status().settings
        })
    );
    x.unwrap();
    y.unwrap();
    assert_eq!(aa.status().peers.len(), 2);
    assert_eq!(aa.status().manual_targets.len(), 1);
    assert_eq!(aa.status().settings.history_days, 9);
    sa.shutdown().await.unwrap();
    sb.shutdown().await.unwrap();
    sc.shutdown().await.unwrap();
}

#[tokio::test]
async fn legacy_registry_migrates_public_trust_atomically_and_corrupt_documents_are_preserved() {
    use nooboard_storage::{Setting, SettingsChanges, StorageService};
    let clipboard = Clipboard::new();
    let (mut service, app) = start(&clipboard).await;
    let peer = fixture(&app);
    let (owner, storage) = StorageService::start(
        BackendConfig::Sqlite(SqliteOptions::in_memory()),
        Default::default(),
    )
    .await
    .unwrap();
    let old = serde_json::json!({
        "version": 2, "settings": settings(),
        "peers": { peer.noob_id.clone(): {
            "noob_id": peer.noob_id, "device_name": peer.device_name,
            "certificate": peer.certificate, "settings": {"address": peer.address, "auto_send": true}
        }}, "manual_targets": [peer.noob_id]
    }).to_string();
    storage
        .settings()
        .apply(SettingsChanges {
            put: vec![Setting {
                key: "configuration_v2".into(),
                value: old.clone(),
            }],
            delete: vec![],
        })
        .await
        .unwrap();
    let config = crate::configuration::adapters::document::load(&storage, settings())
        .await
        .unwrap();
    assert_eq!(config.version, 4);
    assert_eq!(config.manual_targets, vec![peer.noob_id.clone()]);
    assert_eq!(
        config.peers[&peer.noob_id].trusted.identity.fingerprint,
        peer.confirmed_fingerprint
    );
    assert!(config.peers[&peer.noob_id].settings.auto_send);
    assert!(
        storage
            .settings()
            .get("configuration_v2")
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        storage
            .settings()
            .get(crate::configuration::adapters::document::KEY)
            .await
            .unwrap()
            .is_some()
    );
    let mut corrupt: serde_json::Value = serde_json::from_str(&old).unwrap();
    corrupt["peers"][&peer.noob_id]["noob_id"] = serde_json::Value::String("wrong identity".into());
    let corrupt = corrupt.to_string();
    storage
        .settings()
        .apply(SettingsChanges {
            put: vec![Setting {
                key: "configuration_v2".into(),
                value: corrupt.clone(),
            }],
            delete: vec![crate::configuration::adapters::document::KEY.into()],
        })
        .await
        .unwrap();
    assert!(
        crate::configuration::adapters::document::load(&storage, settings())
            .await
            .is_err()
    );
    assert_eq!(
        storage.settings().get("configuration_v2").await.unwrap(),
        Some(corrupt)
    );
    assert!(
        storage
            .settings()
            .get(crate::configuration::adapters::document::KEY)
            .await
            .unwrap()
            .is_none()
    );
    owner.shutdown().await.unwrap();
    service.shutdown().await.unwrap();
}

#[tokio::test]
async fn every_document_format_fills_only_a_missing_receive_directory_and_persists_it() {
    use crate::configuration::{adapters::document, domain::model::Configuration};
    use nooboard_storage::{Setting, SettingsChanges, StorageService};
    let directory = tempfile::tempdir().unwrap();
    let fallback = directory.path().join("host-default");
    let explicit = directory.path().join("user-selected");
    for key in [document::KEY, "configuration_v2", "settings"] {
        for user_selected in [false, true] {
            let (owner, storage) = StorageService::start(
                BackendConfig::Sqlite(SqliteOptions::in_memory()),
                Default::default(),
            )
            .await
            .unwrap();
            let original = Settings {
                receive_directory: user_selected.then(|| explicit.clone()),
                history_days: 12,
                ..settings()
            };
            let value = match key {
                "settings" => serde_json::to_string(&original).unwrap(),
                "configuration_v2" => serde_json::json!({
                    "version": 2, "settings": original,
                    "peers": {}, "manual_targets": []
                })
                .to_string(),
                _ => serde_json::to_string(&Configuration::new(original.clone())).unwrap(),
            };
            storage
                .settings()
                .apply(SettingsChanges {
                    put: vec![Setting {
                        key: key.into(),
                        value,
                    }],
                    delete: vec![],
                })
                .await
                .unwrap();
            let loaded = document::load(
                &storage,
                Settings {
                    receive_directory: Some(fallback.clone()),
                    ..settings()
                },
            )
            .await
            .unwrap();
            let expected = Settings {
                receive_directory: Some(if user_selected {
                    explicit.clone()
                } else {
                    fallback.clone()
                }),
                ..original
            };
            assert_eq!(loaded.settings, expected, "{key}");
            let saved: Configuration = serde_json::from_str(
                &storage
                    .settings()
                    .get(document::KEY)
                    .await
                    .unwrap()
                    .unwrap(),
            )
            .unwrap();
            assert_eq!(saved.settings, expected);
            let reopened = document::load(&storage, settings()).await.unwrap();
            assert_eq!(reopened.settings, expected);
            owner.shutdown().await.unwrap();
        }
    }
}

#[tokio::test]
async fn unavailable_pairing_port_is_rejected_and_startup_recovers_if_taken_later() {
    let root = tempfile::tempdir().unwrap();
    let db = || BackendConfig::Sqlite(SqliteOptions::file(root.path().join("test.db")));
    let clip = Clipboard::new();
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = taken.local_addr().unwrap().to_string();
    let (mut service, app) = start_with(&clip, db(), settings()).await.unwrap();
    let requested = Settings {
        pairing_listen_address: addr.clone(),
        ..settings()
    };
    assert!(matches!(
        app.set_settings(requested.clone()).await,
        Err(Error::PairingPortUnavailable)
    ));
    assert_eq!(app.status().settings, settings());
    drop(taken);
    app.set_settings(requested.clone()).await.unwrap();
    let _other = std::net::TcpListener::bind(&addr).unwrap();
    service.shutdown().await.unwrap();
    let (mut recovered, app) = start_with(&clip, db(), settings()).await.unwrap();
    wait(&app, |s| s.local_network.pairing_port != 0).await;
    assert!(app.status().restart_required);
    assert_eq!(app.status().settings, requested);
    let active = app.snapshot().onboarding.pairing_address;
    assert_ne!(active, addr);
    app.set_settings(Settings {
        pairing_listen_address: active,
        ..settings()
    })
    .await
    .unwrap();
    assert!(!app.status().restart_required);
    recovered.shutdown().await.unwrap();
}

#[tokio::test]
async fn bad_saved_address_does_not_prevent_other_peers_from_connecting() {
    use crate::configuration::domain::change::Change;
    bounded(async {
        let (mut owner, app) = start(&Clipboard::new()).await;
        let (mut b_owner, b) = start(&Clipboard::new()).await;
        let (mut c_owner, c) = start(&Clipboard::new()).await;
        let (bad, good) = if b.status().noob_id < c.status().noob_id {
            (&b, &c)
        } else {
            (&c, &b)
        };
        for (local, remote) in [(&app, bad), (&app, good), (good, &app)] {
            let mut passive = fixture(remote);
            passive.address = None;
            local.trust_peer(passive).await.unwrap();
        }
        let bad_id = bad.status().noob_id;
        let good_id = good.status().noob_id;
        // A syntactically valid saved address that resolves to no usable endpoint.
        app.configuration
            .change(Change::ConfigurePeer(
                bad_id.clone(),
                PeerSettings {
                    address: Some("0.0.0.0:1".into()),
                    auto_send: false,
                },
            ))
            .await
            .unwrap();
        wait(&app, |s| s.fault.is_some()).await;
        app.configure_peer(
            good_id.clone(),
            PeerSettings {
                address: Some(good.status().listen_address),
                auto_send: false,
            },
        )
        .await
        .unwrap();
        wait(&app, |s| {
            s.status
                .peers
                .iter()
                .any(|p| p.noob_id == good_id && p.accepting)
        })
        .await;
        assert!(app.status().effective_revision < app.status().configuration_revision);
        app.configure_peer(
            bad_id,
            PeerSettings {
                address: None,
                auto_send: false,
            },
        )
        .await
        .unwrap();
        wait(&app, |s| {
            s.status.configuration_revision == s.status.effective_revision && s.fault.is_none()
        })
        .await;
        owner.shutdown().await.unwrap();
        b_owner.shutdown().await.unwrap();
        c_owner.shutdown().await.unwrap();
    })
    .await;
}
