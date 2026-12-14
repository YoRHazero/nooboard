use super::*;
#[tokio::test]
async fn manual_text_preserves_bytes_and_reports_real_application_failure() {
    let a = Clipboard::new();
    let b = Clipboard::new();
    let (mut sa, aa) = start(&a).await;
    let (mut sb, ab) = start(&b).await;
    pair(&aa, &ab).await;
    let text = "  中文🦀\r\n exact text ";
    a.copy(Payload::Text(text.into()));
    let id = aa.send_current().await.unwrap();
    delivered(&aa, &id, DeliveryState::Applied).await;
    assert_eq!(b.text().as_deref(), Some(text));
    wait(&ab, |s| s.history_revision > 0).await;
    let rows = ab.history(String::new(), 20, 0).await.unwrap();
    assert_eq!(rows[0].text, text);
    assert_eq!(rows[0].source, aa.status().noob_id);
    b.fail.store(true, Ordering::SeqCst);
    a.copy(Payload::Text("cannot apply".into()));
    let id = aa.send_current().await.unwrap();
    delivered(&aa, &id, DeliveryState::Rejected).await;
    assert_eq!(b.text().as_deref(), Some(text));
    sa.shutdown().await.unwrap();
    sb.shutdown().await.unwrap();
}
#[tokio::test]
async fn automatic_routing_never_echoes_remote_or_history_writes_and_resume_does_not_replay() {
    let a = Clipboard::new();
    let b = Clipboard::new();
    let (mut sa, aa) = start(&a).await;
    let (mut sb, ab) = start(&b).await;
    pair(&aa, &ab).await;
    for (app, other) in [(&aa, &ab), (&ab, &aa)] {
        app.configure_peer(
            other.status().noob_id,
            PeerSettings {
                address: None,
                auto_send: true,
            },
        )
        .await
        .unwrap();
        app.set_settings(Settings {
            mode: Mode::Automatic,
            ..app.status().settings
        })
        .await
        .unwrap();
        wait(app, |s| {
            s.status.effective_revision == s.status.configuration_revision
        })
        .await;
    }
    a.copy(Payload::Text("automatic".into()));
    wait(&ab, |s| s.current.text.as_deref() == Some("automatic")).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(ab.status().transfers.is_empty());
    wait(&ab, |s| s.history_revision > 0).await;
    let id = ab.history(String::new(), 20, 0).await.unwrap()[0].id;
    ab.copy_history(id).await.unwrap();
    assert!(ab.status().transfers.is_empty());
    aa.set_settings(Settings {
        paused: true,
        ..aa.status().settings
    })
    .await
    .unwrap();
    wait(&aa, |s| {
        s.status.effective_revision == s.status.configuration_revision
    })
    .await;
    a.copy(Payload::Text("paused".into()));
    wait(&aa, |s| s.current.text.as_deref() == Some("paused")).await;
    aa.set_settings(Settings {
        paused: false,
        ..aa.status().settings
    })
    .await
    .unwrap();
    wait(&aa, |s| {
        s.status.effective_revision == s.status.configuration_revision
    })
    .await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(b.text().as_deref(), Some("automatic"));
    a.copy(Payload::Text("new copy".into()));
    wait(&ab, |s| s.current.text.as_deref() == Some("new copy")).await;
    sa.shutdown().await.unwrap();
    sb.shutdown().await.unwrap();
}
#[tokio::test]
async fn images_and_files_share_application_path_and_saved_files_survive_clipboard_failure() {
    let a = Clipboard::new();
    let b = Clipboard::new();
    let (mut sa, aa) = start(&a).await;
    let (mut sb, ab) = start(&b).await;
    pair(&aa, &ab).await;
    let directory = tempfile::tempdir().unwrap();
    ab.set_settings(Settings {
        receive_directory: Some(directory.path().into()),
        ..ab.status().settings
    })
    .await
    .unwrap();
    a.copy(Payload::Image(
        nooboard_clipboard::ImageData::new(
            nooboard_clipboard::ImageEncoding::Png,
            include_bytes!("fixtures/alpha.png").to_vec(),
        )
        .unwrap(),
    ));
    let id = aa.send_current().await.unwrap();
    wait(&aa, |s| {
        s.content_transfers
            .iter()
            .any(|t| t.id == id && t.stage == ContentStage::Completed)
    })
    .await;
    assert!(matches!(
        b.state.borrow().as_ref().unwrap().content,
        ReadState::Ready(Payload::Image(_))
    ));
    assert!(ab.history(String::new(), 20, 0).await.unwrap().is_empty());
    let source = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(source.path(), b"file body").unwrap();
    b.fail.store(true, Ordering::SeqCst);
    aa.send_files(vec![source.path().into()]).await.unwrap();
    wait(&ab, |s| {
        s.content_transfers
            .iter()
            .any(|t| t.stage == ContentStage::Saved)
    })
    .await;
    let received = ab
        .snapshot()
        .content_transfers
        .into_iter()
        .find(|t| t.stage == ContentStage::Saved)
        .unwrap();
    assert_eq!(
        std::fs::read(&received.saved_paths[0]).unwrap(),
        b"file body"
    );
    // Explicit copy remains possible even when the initial native write failed.
    b.fail.store(false, Ordering::SeqCst);
    ab.copy_received(received.key).await.unwrap();
    assert!(matches!(
        b.state.borrow().as_ref().unwrap().content,
        ReadState::Ready(Payload::Files(_))
    ));
    sa.shutdown().await.unwrap();
    sb.shutdown().await.unwrap();
}
#[tokio::test]
async fn selected_folders_arrive_as_files_but_clipboard_paths_never_recurse() {
    let (a, b) = (Clipboard::new(), Clipboard::new());
    let (mut sa, aa) = start(&a).await;
    let (mut sb, ab) = start(&b).await;
    pair(&aa, &ab).await;
    let source = tempfile::tempdir().unwrap();
    let destination = tempfile::tempdir().unwrap();
    ab.set_settings(Settings {
        receive_directory: Some(destination.path().into()),
        ..ab.status().settings
    })
    .await
    .unwrap();
    let folder = source.path().join("pictures");
    let plain = source.path().join("notes.txt");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("one"), b"picture").unwrap();
    std::fs::write(&plain, b"notes").unwrap();
    a.copy(Payload::Files(vec![folder.clone()]));
    let id = aa.send_current().await.unwrap();
    wait(&aa, |s| {
        s.content_transfers
            .iter()
            .any(|t| t.id == id && t.stage == ContentStage::Failed)
    })
    .await;
    assert_eq!(std::fs::read_dir(destination.path()).unwrap().count(), 0);

    aa.prepare_file_send(vec![ab.status().noob_id])
        .unwrap()
        .send_selection(vec![FileSource::File(plain), FileSource::ZipFolder(folder)])
        .await
        .unwrap();
    wait(&aa, |s| {
        s.content_transfers
            .iter()
            .any(|t| t.stage == ContentStage::Completed && t.names == ["notes.txt", "pictures.zip"])
    })
    .await;
    let snapshot = b.state.borrow().clone().unwrap();
    let ReadState::Ready(Payload::Files(paths)) = snapshot.content else {
        panic!("expected files")
    };
    assert_eq!(paths.len(), 2);
    assert_eq!(std::fs::read(&paths[0]).unwrap(), b"notes");
    assert_eq!(paths[1].file_name().unwrap(), "pictures.zip");
    assert!(std::fs::read(&paths[1]).unwrap().starts_with(b"PK\x03\x04"));
    sa.shutdown().await.unwrap();
    sb.shutdown().await.unwrap();
}

#[cfg(unix)]
#[tokio::test]
async fn archive_links_fail_before_any_part_of_a_mixed_batch_arrives() {
    let (a, b) = (Clipboard::new(), Clipboard::new());
    let (mut sa, aa) = start(&a).await;
    let (mut sb, ab) = start(&b).await;
    pair(&aa, &ab).await;
    let source = tempfile::tempdir().unwrap();
    let directory = source.path().join("album");
    std::fs::create_dir(&directory).unwrap();
    let file = source.path().join("notes.txt");
    std::fs::write(&file, b"notes").unwrap();
    std::os::unix::fs::symlink(&file, directory.join("link")).unwrap();
    aa.prepare_file_send(vec![ab.status().noob_id])
        .unwrap()
        .send_selection(vec![
            FileSource::File(file),
            FileSource::ZipFolder(directory),
        ])
        .await
        .unwrap();
    wait(&aa, |s| {
        s.content_transfers.iter().any(|row| {
            row.stage == ContentStage::Failed
                && row.error == Some(TransferFailure::ArchiveLink)
                && row.prepared_files.is_none()
                && row.completed_bytes == 0
        })
    })
    .await;
    assert!(ab.snapshot().content_transfers.is_empty());
    sa.shutdown().await.unwrap();
    sb.shutdown().await.unwrap();
}

#[tokio::test]
async fn real_pairing_persists_verified_identity_and_dismiss_does_not_revoke_success() {
    let a = Clipboard::new();
    let b = Clipboard::new();
    let (mut sa, aa) = start(&a).await;
    let (mut sb, ab) = start(&b).await;
    wait(&ab, |s| !s.onboarding.pairing_address.is_empty()).await;
    aa.begin_pairing(
        ab.snapshot().onboarding.pairing_address,
        Some(ab.status().noob_id),
    )
    .await
    .unwrap();
    wait(&ab, |s| {
        s.onboarding
            .session
            .as_ref()
            .is_some_and(|p| p.stage == PairingStage::AwaitingApproval)
    })
    .await;
    let approval = ab.snapshot().onboarding.session.unwrap();
    let bid = approval.id;
    let accepted_at = crate::clock::now_ms();
    ab.accept_pairing(bid.clone()).await.unwrap();
    wait(&ab, |s| {
        s.onboarding
            .session
            .as_ref()
            .is_some_and(|p| p.code.is_some())
    })
    .await;
    wait(&aa, |s| {
        s.onboarding
            .session
            .as_ref()
            .is_some_and(|p| p.stage == PairingStage::EnteringCode)
    })
    .await;
    let aid = aa.snapshot().onboarding.session.unwrap().id;
    let showing = ab.snapshot().onboarding.session.unwrap();
    let entering = aa.snapshot().onboarding.session.unwrap();
    assert!(showing.expires_at_ms >= accepted_at + 120_000);
    assert!(entering.expires_at_ms >= accepted_at + 120_000);
    assert!(showing.expires_at_ms > approval.expires_at_ms);
    let code = showing.code.unwrap();
    let wrong = if code == "00000000" {
        "11111111"
    } else {
        "00000000"
    };
    aa.submit_pairing_code(aid.clone(), wrong.into())
        .await
        .unwrap();
    for (app, expected) in [(&aa, entering.expires_at_ms), (&ab, showing.expires_at_ms)] {
        wait(app, |s| {
            s.onboarding.session.as_ref().is_some_and(|p| {
                p.attempts_left == 2
                    && matches!(
                        p.stage,
                        PairingStage::ShowingCode | PairingStage::EnteringCode
                    )
            })
        })
        .await;
        assert_eq!(
            app.snapshot().onboarding.session.unwrap().expires_at_ms,
            expected
        );
    }
    aa.submit_pairing_code(aid.clone(), code).await.unwrap();
    for app in [&aa, &ab] {
        wait(app, |s| {
            s.onboarding
                .session
                .as_ref()
                .is_some_and(|p| p.stage == PairingStage::Completed)
                && s.status.peers.len() == 1
        })
        .await;
        let status = app.status();
        let peer = &status.peers[0];
        assert!(!peer.settings.auto_send);
        assert!(peer.settings.address.is_none());
        assert!(
            peer.saved_address
                .as_ref()
                .is_some_and(|a| a.parse::<std::net::SocketAddr>().is_ok())
        );
    }
    aa.dismiss_pairing(aid).await.unwrap();
    assert_eq!(aa.status().peers.len(), 1);
    aa.unpair(ab.status().noob_id).await.unwrap();
    wait(&aa, |s| s.status.peers.is_empty()).await;
    sa.shutdown().await.unwrap();
    sb.shutdown().await.unwrap();
}

#[tokio::test]
async fn explicit_target_during_selection_change() {
    bounded(async {
        let (a, b, c) = (Clipboard::new(), Clipboard::new(), Clipboard::new());
        let (mut sa, aa) = start(&a).await;
        let (mut sb, ab) = start(&b).await;
        let (mut sc, ac) = start(&c).await;
        pair(&aa, &ab).await;
        pair(&aa, &ac).await;
        a.copy(Payload::Text("to B".into()));
        wait(&aa, |s| s.current.text.as_deref() == Some("to B")).await;
        a.block_read.store(true, Ordering::SeqCst);
        let from = aa.clone();
        let target = ab.status().noob_id;
        let task = tokio::spawn(async move { from.send_to(vec![target]).await });
        a.entered.notified().await;
        aa.select_targets(vec![ac.status().noob_id]).await.unwrap();
        a.release.notify_one();
        let id = task.await.unwrap().unwrap();
        delivered(&aa, &id, DeliveryState::Applied).await;
        assert_eq!(b.text().as_deref(), Some("to B"));
        assert!(c.text().is_none());
        assert_eq!(aa.status().manual_targets, vec![ac.status().noob_id]);
        sa.shutdown().await.unwrap();
        sb.shutdown().await.unwrap();
        sc.shutdown().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn content_changes_after_click() {
    bounded(async {
        let (a, b) = (Clipboard::new(), Clipboard::new());
        let (mut sa, aa) = start(&a).await;
        let (mut sb, ab) = start(&b).await;
        pair(&aa, &ab).await;
        let directory = tempfile::tempdir().unwrap();
        ab.set_settings(Settings {
            receive_directory: Some(directory.path().into()),
            ..ab.status().settings
        })
        .await
        .unwrap();
        a.copy(Payload::Text("previewed text".into()));
        wait(&aa, |s| s.current.text.as_deref() == Some("previewed text")).await;
        let source = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(source.path(), b"file selected later").unwrap();
        a.block_read.store(true, Ordering::SeqCst);
        let sender = aa.clone();
        let action = tokio::spawn(async move { sender.send_current().await });
        a.entered.notified().await;
        a.copy(Payload::Files(vec![source.path().into()]));
        a.release.notify_one();
        assert!(matches!(
            action.await.unwrap(),
            Err(Error::ClipboardChanged)
        ));
        wait(&aa, |s| s.current.kind == ClipboardKind::Files).await;
        assert!(aa.snapshot().content_transfers.is_empty());
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 0);
        let frame = aa.snapshot();
        assert!(matches!(
            aa.send_preview(
                "old-session",
                frame.current.revision,
                frame.status.manual_targets.clone()
            )
            .await,
            Err(Error::ClipboardChanged)
        ));
        let id = aa
            .send_preview(
                &frame.session,
                frame.current.revision,
                frame.status.manual_targets,
            )
            .await
            .unwrap();
        wait(&ab, |s| {
            s.content_transfers
                .iter()
                .any(|r| r.id == id && r.stage == ContentStage::Completed)
        })
        .await;
        sa.shutdown().await.unwrap();
        sb.shutdown().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn remote_pause_window() {
    bounded(async {
        let (a, b) = (Clipboard::new(), Clipboard::new());
        let (mut sa, aa) = start(&a).await;
        let (mut sb, ab) = start(&b).await;
        pair(&aa, &ab).await;
        aa.configure_peer(
            ab.status().noob_id,
            PeerSettings {
                address: None,
                auto_send: true,
            },
        )
        .await
        .unwrap();
        aa.set_settings(Settings {
            mode: Mode::Automatic,
            ..aa.status().settings
        })
        .await
        .unwrap();
        wait(&aa, |s| {
            s.status.effective_revision == s.status.configuration_revision
        })
        .await;
        a.copy(Payload::Text("baseline".into()));
        wait(&ab, |s| s.current.text.as_deref() == Some("baseline")).await;
        wait(&aa, |s| s.history_revision > 0).await;
        let id = aa.history(String::new(), 20, 0).await.unwrap()[0].id;
        a.block.store(true, Ordering::SeqCst);
        a.fail.store(true, Ordering::SeqCst);
        let writer = aa.clone();
        let work = tokio::spawn(async move { writer.copy_history(id).await });
        a.entered.notified().await;
        ab.set_settings(Settings {
            paused: true,
            ..ab.status().settings
        })
        .await
        .unwrap();
        wait(&aa, |s| {
            s.status.peers[0].paused && !s.status.peers[0].accepting
        })
        .await;
        a.copy(Payload::Text("copied while B paused".into()));
        ab.set_settings(Settings {
            paused: false,
            ..ab.status().settings
        })
        .await
        .unwrap();
        wait(&aa, |s| {
            !s.status.peers[0].paused && s.status.peers[0].accepting
        })
        .await;
        a.release.notify_one();
        assert!(work.await.unwrap().is_err());
        wait(&aa, |s| {
            s.current.text.as_deref() == Some("copied while B paused")
        })
        .await;
        assert_eq!(aa.status().transfers.len(), 1);
        assert_eq!(b.text().as_deref(), Some("baseline"));
        a.copy(Payload::Text("after resume".into()));
        wait(&ab, |s| s.current.text.as_deref() == Some("after resume")).await;
        wait(&aa, |s| s.status.transfers.len() == 2).await;
        sa.shutdown().await.unwrap();
        sb.shutdown().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn history_disabled_and_cleared_during_write() {
    bounded(async {
        let (a, b) = (Clipboard::new(), Clipboard::new());
        let (mut sa, aa) = start(&a).await;
        let (mut sb, ab) = start(&b).await;
        pair(&aa, &ab).await;
        for (disable, clear, enable) in [
            (true, true, false),
            (true, false, true),
            (false, true, true),
        ] {
            ab.set_settings(Settings {
                history: true,
                ..ab.status().settings
            })
            .await
            .unwrap();
            b.block.store(true, Ordering::SeqCst);
            let text = format!("in-flight {disable} {clear}");
            a.copy(Payload::Text(text.clone()));
            let id = aa.send_current().await.unwrap();
            b.entered.notified().await;
            if disable {
                ab.set_settings(Settings {
                    history: false,
                    ..ab.status().settings
                })
                .await
                .unwrap();
            }
            if clear {
                ab.clear_history().await.unwrap();
            }
            if enable {
                ab.set_settings(Settings {
                    history: true,
                    ..ab.status().settings
                })
                .await
                .unwrap();
            }
            b.release.notify_one();
            delivered(&aa, &id, DeliveryState::Applied).await;
            wait(&ab, |s| s.current.text.as_ref() == Some(&text)).await;
            assert!(ab.history(String::new(), 20, 0).await.unwrap().is_empty());
        }
        b.copy(Payload::Text("new".into()));
        wait(&ab, |s| s.current.text.as_deref() == Some("new")).await;
        assert_eq!(
            ab.history(String::new(), 20, 0).await.unwrap()[0].text,
            "new"
        );
        sa.shutdown().await.unwrap();
        sb.shutdown().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn receive_directory_failure_labels() {
    bounded(async {
        let (a, b) = (Clipboard::new(), Clipboard::new());
        let (mut sa, aa) = start(&a).await;
        let (mut sb, ab) = start(&b).await;
        pair(&aa, &ab).await;
        let directory = tempfile::tempdir().unwrap();
        ab.set_settings(Settings {
            receive_directory: Some(directory.path().join("missing").join("inbox")),
            ..ab.status().settings
        })
        .await
        .unwrap();
        let source = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(source.path(), b"example file").unwrap();
        aa.send_files(vec![source.path().into()]).await.unwrap();
        for app in [&aa, &ab] {
            wait(app, |s| {
                s.content_transfers
                    .iter()
                    .any(|r| r.stage == ContentStage::Failed)
            })
            .await;
            assert!(app.status().peers[0].online);
        }
        let sender = aa.snapshot().content_transfers[0].error;
        let receiver = ab.snapshot().content_transfers[0].error;
        assert_eq!(sender, Some(TransferFailure::Directory));
        assert_eq!(receiver, Some(TransferFailure::Directory));
        aa.send_files(vec![directory.path().join("missing-file")])
            .await
            .unwrap();
        wait(&aa, |s| {
            s.content_transfers
                .iter()
                .any(|r| r.error == Some(TransferFailure::Io))
        })
        .await;
        sa.shutdown().await.unwrap();
        sb.shutdown().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn pause_resume_during_manual_send() {
    let (a, b) = (Clipboard::new(), Clipboard::new());
    let (mut sa, aa) = start(&a).await;
    let (mut sb, ab) = start(&b).await;
    pair(&aa, &ab).await;
    a.copy(Payload::Text("message".into()));
    wait(&aa, |s| s.current.text.as_deref() == Some("message")).await;
    a.block_read.store(true, Ordering::SeqCst);
    let picker = aa.prepare_file_send(vec![ab.status().noob_id]).unwrap();
    let copy = aa.clone();
    let sender = tokio::spawn(async move { copy.send_current().await });
    bounded(a.entered.notified()).await;
    aa.set_settings(Settings {
        paused: true,
        ..aa.status().settings
    })
    .await
    .unwrap();
    assert!(aa.status().settings.paused);
    aa.set_settings(Settings {
        paused: false,
        ..aa.status().settings
    })
    .await
    .unwrap();
    assert!(!aa.status().settings.paused);
    a.release.notify_one();
    assert!(matches!(sender.await.unwrap(), Err(Error::Paused)));
    assert!(matches!(picker.send(vec![]).await, Err(Error::Paused)));
    assert!(b.text().is_none());
    let id = aa.send_current().await.unwrap();
    delivered(&aa, &id, DeliveryState::Applied).await;
    sa.shutdown().await.unwrap();
    sb.shutdown().await.unwrap();
}

#[tokio::test]
async fn resume_after_read_failure() {
    let (a, b) = (Clipboard::new(), Clipboard::new());
    let (mut sa, aa) = start(&a).await;
    let (mut sb, ab) = start(&b).await;
    pair(&aa, &ab).await;
    aa.configure_peer(
        ab.status().noob_id,
        PeerSettings {
            address: None,
            auto_send: true,
        },
    )
    .await
    .unwrap();
    aa.set_settings(Settings {
        paused: true,
        mode: Mode::Automatic,
        ..aa.status().settings
    })
    .await
    .unwrap();
    wait(&aa, |s| {
        s.status.effective_revision == s.status.configuration_revision
    })
    .await;
    wait(&ab, |s| {
        s.status.peers[0].paused && !s.status.peers[0].accepting
    })
    .await;
    a.fail_read.store(true, Ordering::SeqCst);
    aa.set_settings(Settings {
        paused: false,
        ..aa.status().settings
    })
    .await
    .unwrap();
    wait(&aa, |s| s.fault.is_some()).await;
    wait(&ab, |s| {
        s.status.peers[0].accepting && !s.status.peers[0].paused
    })
    .await;
    a.fail_read.store(false, Ordering::SeqCst);
    // No clipboard change or second settings update is needed for recovery.
    wait(&aa, |s| {
        s.status.effective_revision == s.status.configuration_revision && s.fault.is_none()
    })
    .await;
    a.copy(Payload::Text("post recovery".into()));
    wait(&ab, |s| s.current.text.as_deref() == Some("post recovery")).await;
    sa.shutdown().await.unwrap();
    sb.shutdown().await.unwrap();
}

#[tokio::test]
async fn multi_target_retirement() {
    let (a, b, c) = (Clipboard::new(), Clipboard::new(), Clipboard::new());
    let (mut sa, aa) = start(&a).await;
    let (mut sb, ab) = start(&b).await;
    let (mut sc, ac) = start(&c).await;
    pair(&aa, &ab).await;
    pair(&aa, &ac).await;
    let d = Clipboard::new();
    let (mut sd, ad) = start(&d).await;
    pair(&aa, &ad).await;
    b.fail.store(true, Ordering::SeqCst);
    a.copy(Payload::Text("test".into()));
    c.block.store(true, Ordering::SeqCst);
    let first = aa
        .send_to(vec![ab.status().noob_id, ac.status().noob_id])
        .await
        .unwrap();
    wait(&aa, |s| {
        s.status
            .transfers
            .iter()
            .find(|t| t.id == first)
            .is_some_and(|t| t.targets.iter().any(|d| d.state == DeliveryState::Rejected))
    })
    .await;
    c.release.notify_one();
    wait(&aa, |s| {
        s.status
            .transfers
            .iter()
            .find(|t| t.id == first)
            .is_some_and(|t| t.targets.iter().any(|d| d.state == DeliveryState::Applied))
    })
    .await;
    c.block.store(false, Ordering::SeqCst);
    b.fail.store(false, Ordering::SeqCst);
    for _ in 0..21 {
        let next = aa
            .send_to(vec![
                ab.status().noob_id,
                ac.status().noob_id,
                ad.status().noob_id,
            ])
            .await
            .unwrap();
        delivered(&aa, &next, DeliveryState::Applied).await;
    }
    assert!(
        aa.snapshot()
            .activities
            .iter()
            .any(|a| a.message_id.as_ref() == Some(&first))
    );
    sd.shutdown().await.unwrap();
    let row = aa
        .status()
        .transfers
        .into_iter()
        .find(|t| t.id == first)
        .unwrap();
    assert!(
        row.targets
            .iter()
            .any(|t| t.state == DeliveryState::Rejected)
    );
    assert!(
        row.targets
            .iter()
            .any(|t| t.state == DeliveryState::Applied)
    );
    sa.shutdown().await.unwrap();
    sb.shutdown().await.unwrap();
    sc.shutdown().await.unwrap();
    assert_eq!(row.targets.len(), 2);
}

#[tokio::test]
async fn stale_target_snapshot_cannot_start_a_desktop_send_or_file_picker() {
    bounded(async {
        let (a, b, c) = (Clipboard::new(), Clipboard::new(), Clipboard::new());
        let (mut sa, aa) = start(&a).await;
        let (mut sb, ab) = start(&b).await;
        let (mut sc, ac) = start(&c).await;
        pair(&aa, &ab).await;
        pair(&aa, &ac).await;
        a.copy(Payload::Text("new recipients".into()));
        wait(&aa, |s| s.current.text.as_deref() == Some("new recipients")).await;
        let frame = aa.snapshot();
        let old = frame.status.manual_targets;
        assert_eq!(old, [ac.status().noob_id]);
        let current = vec![ab.status().noob_id];
        aa.select_targets(current.clone()).await.unwrap();
        assert!(matches!(
            aa.send_preview(&frame.session, frame.current.revision, old.clone())
                .await,
            Err(Error::TargetsChanged)
        ));
        assert!(matches!(
            aa.prepare_file_send(old),
            Err(Error::TargetsChanged)
        ));
        let id = aa
            .send_preview(&frame.session, frame.current.revision, current)
            .await
            .unwrap();
        delivered(&aa, &id, DeliveryState::Applied).await;
        assert_eq!(b.text().as_deref(), Some("new recipients"));
        assert!(c.text().is_none());
        sa.shutdown().await.unwrap();
        sb.shutdown().await.unwrap();
        sc.shutdown().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn receive_window_closed_while_clipboard_busy_rejects_queued_text_after_resume() {
    bounded(async {
        let (a, b) = (Clipboard::new(), Clipboard::new());
        let (mut sa, aa) = start(&a).await;
        let (mut sb, ab) = start(&b).await;
        pair(&aa, &ab).await;
        for pause in [true, false] {
            let initial = format!("before-{pause}");
            b.block.store(true, Ordering::SeqCst);
            a.copy(Payload::Text(initial.clone()));
            let first = aa.send_current().await.unwrap();
            b.entered.notified().await;
            let settings = ab.status().settings;
            ab.set_settings(Settings {
                paused: pause,
                receive: pause,
                ..settings.clone()
            })
            .await
            .unwrap();
            a.copy(Payload::Text(format!("while disabled-{pause}")));
            let stale = aa.send_current().await.unwrap();
            delivered(&aa, &stale, DeliveryState::AwaitingReceipt).await;
            ab.set_settings(settings).await.unwrap();
            b.block.store(false, Ordering::SeqCst);
            b.release.notify_one();
            delivered(&aa, &first, DeliveryState::Applied).await;
            wait(&aa, |s| {
                s.status
                    .transfers
                    .iter()
                    .any(|t| t.id == stale && t.targets.iter().all(|d| !d.state.pending()))
            })
            .await;
            assert_eq!(b.text(), Some(initial));
            delivered(&aa, &stale, DeliveryState::Rejected).await;
            let fresh = format!("after-{pause}");
            a.copy(Payload::Text(fresh.clone()));
            let id = aa.send_current().await.unwrap();
            delivered(&aa, &id, DeliveryState::Applied).await;
            assert_eq!(b.text(), Some(fresh));
        }
        sa.shutdown().await.unwrap();
        sb.shutdown().await.unwrap();
    })
    .await;
}
