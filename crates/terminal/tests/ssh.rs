mod support;
use nooboard_terminal::*;
use std::{sync::atomic::Ordering, time::Duration};
use support::*;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

async fn file_end(events: &mut TerminalEventStream, id: FileOperationRunId) -> FileOperationRun {
    tokio::time::timeout(Duration::from_secs(8), async {
        loop {
            if let Some(TerminalEvent::FileOperationEnded { run }) = events.next().await.unwrap()
                && run.id == id
            {
                return run;
            }
        }
    })
    .await
    .unwrap()
}
fn single_upload(
    source: impl Into<std::path::PathBuf>,
    target: &str,
    conflict_policy: FileConflictPolicy,
) -> FileOperationSpec {
    FileOperationSpec::Upload {
        items: vec![FileTransferItem {
            local_path: source.into(),
            remote_path: RemotePath::new(target).unwrap(),
        }],
        conflict_policy,
    }
}
async fn transfer(
    client: &Terminal,
    parent: TerminalRunId,
    operation: FileOperationSpec,
) -> FileOperationRun {
    let mut events = client.subscribe().events;
    let id = client
        .start_file_operation(StartFileOperationRequest {
            terminal_run_id: parent,
            operation,
        })
        .await
        .unwrap();
    file_end(&mut events, id).await
}
fn succeeded(run: &FileOperationRun) {
    assert!(
        matches!(
            run.state,
            FileOperationRunState::Ended {
                result: FileOperationRunResult::Succeeded,
                ..
            }
        ),
        "{run:?}"
    );
}
#[tokio::test]
async fn host_trust_precedes_credentials_and_rejection_sends_no_password() {
    let server = Server::start(Settings::default()).await;
    let (mut service, client, auth) = service(&server, true);
    let mut events = client.subscribe().events;
    let id = client
        .start_terminal(StartTerminalRequest {
            config_id: Some(TerminalConfigId::new()),
            name: "rejected".into(),
            target: TerminalStartTarget::Ssh(server.target(auth.clone())),
            dependencies: vec![],
        })
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Some(TerminalEvent::TerminalEnded { run }) = events.next().await.unwrap()
                && run.id == id
            {
                assert!(matches!(
                    run.state,
                    TerminalRunState::Ended {
                        result: TerminalRunResult::Failed(TerminalError {
                            kind: TerminalErrorKind::HostKeyRejected,
                            ..
                        })
                    }
                ));
                break;
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(auth.prepared.load(Ordering::SeqCst), 0);
    assert_eq!(server.data.passwords.load(Ordering::SeqCst), 0);
    assert_eq!(auth.succeeded.load(Ordering::SeqCst), 0);
    service.shutdown().await.unwrap();
}
#[tokio::test]
async fn recursive_transfer_conflicts_safe_overwrite_and_delete() {
    let server = Server::start(Settings {
        atomic_replace: true,
        ..Default::default()
    })
    .await;
    let (mut service, client, auth) = service(&server, false);
    let id = terminal(&client, server.target(auth)).await;
    let local = tempfile::tempdir().unwrap();
    let source = local.path().join("source");
    std::fs::create_dir_all(source.join("nested")).unwrap();
    std::fs::write(source.join("a.txt"), b"alpha").unwrap();
    std::fs::write(source.join("nested/b.txt"), b"beta").unwrap();
    let remote = RemotePath::new("/project").unwrap();
    let item = FileTransferItem {
        local_path: source.clone(),
        remote_path: remote.clone(),
    };
    succeeded(
        &transfer(
            &client,
            id,
            FileOperationSpec::Upload {
                items: vec![item.clone()],
                conflict_policy: FileConflictPolicy::Fail,
            },
        )
        .await,
    );
    assert_eq!(
        std::fs::read(server.directory.path().join("project/nested/b.txt")).unwrap(),
        b"beta"
    );
    let failed = transfer(
        &client,
        id,
        FileOperationSpec::Upload {
            items: vec![item.clone()],
            conflict_policy: FileConflictPolicy::Fail,
        },
    )
    .await;
    assert!(matches!(
        failed.state,
        FileOperationRunState::Ended {
            result: FileOperationRunResult::Failed(TerminalError {
                kind: TerminalErrorKind::Conflict,
                ..
            }),
            ..
        }
    ));
    let skipped = transfer(
        &client,
        id,
        FileOperationSpec::Upload {
            items: vec![item.clone()],
            conflict_policy: FileConflictPolicy::Skip,
        },
    )
    .await;
    succeeded(&skipped);
    assert_eq!(skipped.progress.skipped_entries, 2);
    std::fs::write(source.join("a.txt"), b"replaced").unwrap();
    succeeded(
        &transfer(
            &client,
            id,
            FileOperationSpec::Upload {
                items: vec![item],
                conflict_policy: FileConflictPolicy::Overwrite,
            },
        )
        .await,
    );
    let destination = local.path().join("download");
    succeeded(
        &transfer(
            &client,
            id,
            FileOperationSpec::Download {
                items: vec![FileTransferItem {
                    local_path: destination.clone(),
                    remote_path: remote.clone(),
                }],
                conflict_policy: FileConflictPolicy::Fail,
            },
        )
        .await,
    );
    assert_eq!(
        std::fs::read(destination.join("a.txt")).unwrap(),
        b"replaced"
    );
    client
        .rename_path(
            id,
            RemotePath::new("/project/a.txt").unwrap(),
            RemotePath::new("/project/renamed.txt").unwrap(),
        )
        .await
        .unwrap();
    client
        .create_directory(id, RemotePath::new("/empty").unwrap())
        .await
        .unwrap();
    succeeded(
        &transfer(
            &client,
            id,
            FileOperationSpec::Delete {
                paths: vec![remote, RemotePath::new("/empty").unwrap()],
            },
        )
        .await,
    );
    assert_eq!(
        std::fs::read_dir(server.directory.path()).unwrap().count(),
        0
    );
    assert_eq!(server.data.transports.load(Ordering::SeqCst), 1);
    assert_eq!(server.data.subsystems.load(Ordering::SeqCst), 1);
    service.shutdown().await.unwrap();
}
#[cfg(unix)]
#[tokio::test]
async fn symlinks_fail_transfer_but_delete_only_removes_the_link() {
    let server = Server::start(Settings::default()).await;
    let (mut service, client, auth) = service(&server, false);
    let id = terminal(&client, server.target(auth)).await;
    let local = tempfile::tempdir().unwrap();
    let original = local.path().join("original");
    std::fs::write(&original, b"keep").unwrap();
    let link = local.path().join("link");
    std::os::unix::fs::symlink(&original, &link).unwrap();
    let upload = transfer(
        &client,
        id,
        single_upload(link, "/link", FileConflictPolicy::Skip),
    )
    .await;
    assert!(matches!(
        upload.state,
        FileOperationRunState::Ended {
            result: FileOperationRunResult::Failed(TerminalError {
                kind: TerminalErrorKind::Unsupported,
                ..
            }),
            ..
        }
    ));
    std::os::unix::fs::symlink(&original, server.directory.path().join("link")).unwrap();
    let download = transfer(
        &client,
        id,
        FileOperationSpec::Download {
            items: vec![FileTransferItem {
                local_path: local.path().join("download"),
                remote_path: RemotePath::new("/link").unwrap(),
            }],
            conflict_policy: FileConflictPolicy::Fail,
        },
    )
    .await;
    assert!(matches!(
        download.state,
        FileOperationRunState::Ended {
            result: FileOperationRunResult::Failed(TerminalError {
                kind: TerminalErrorKind::Unsupported,
                ..
            }),
            ..
        }
    ));
    succeeded(
        &transfer(
            &client,
            id,
            FileOperationSpec::Delete {
                paths: vec![RemotePath::new("/link").unwrap()],
            },
        )
        .await,
    );
    assert_eq!(std::fs::read(original).unwrap(), b"keep");
    service.shutdown().await.unwrap();
}
#[tokio::test]
async fn unconfirmed_temporary_create_reports_its_path_without_removing_it() {
    let server = Server::start(Settings {
        delay_create_reply: true,
        ..Default::default()
    })
    .await;
    let (mut service, client, auth) = service(&server, false);
    let parent = terminal(&client, server.target(auth)).await;
    let source = tempfile::NamedTempFile::new().unwrap();
    let target = server.directory.path().join("existing");
    std::fs::write(&target, b"old").unwrap();
    let run = transfer(
        &client,
        parent,
        single_upload(source.path(), "/existing", FileConflictPolicy::Overwrite),
    )
    .await;
    let FileOperationRunState::Ended {
        result: FileOperationRunResult::Failed(error),
        cleanup_issues,
    } = run.state
    else {
        panic!("expected unconfirmed temporary creation");
    };
    let [issue] = cleanup_issues.as_slice() else {
        panic!("expected one unconfirmed path");
    };
    assert_eq!(error.kind, TerminalErrorKind::Other);
    assert_eq!(issue.error.kind, TerminalErrorKind::Other);
    assert_eq!(error.path.as_ref(), Some(&issue.path));
    let FileOperationPath::Remote(temp) = &issue.path else {
        panic!("expected a remote temporary file");
    };
    let listing = client
        .list_directory(parent, None, CancellationToken::new())
        .await
        .unwrap();
    assert!(
        listing
            .entries
            .iter()
            .any(|entry| Some(entry.name.as_str()) == temp.as_str().strip_prefix('/'))
    );
    assert_eq!(std::fs::read(target).unwrap(), b"old");
    service.shutdown().await.unwrap();
}
#[tokio::test]
async fn lost_commit_acknowledgement_is_not_reported_as_an_untouched_target() {
    let server = Server::start(Settings {
        drop_commit_reply: true,
        ..Default::default()
    })
    .await;
    let (mut service, client, auth) = service(&server, false);
    let id = terminal(&client, server.target(auth)).await;
    let local = tempfile::tempdir().unwrap();
    let source = local.path().join("source");
    std::fs::write(&source, b"committed").unwrap();
    let result = transfer(
        &client,
        id,
        single_upload(source, "/target", FileConflictPolicy::Fail),
    )
    .await;
    let FileOperationRunState::Ended {
        result: FileOperationRunResult::Failed(error),
        ..
    } = &result.state
    else {
        panic!("expected an unconfirmed commit: {result:?}");
    };
    assert_eq!(error.kind, TerminalErrorKind::CommitUnconfirmed);
    assert_eq!(
        error.path,
        Some(FileOperationPath::Remote(
            RemotePath::new("/target").unwrap()
        ))
    );
    assert!(error.to_string().contains("/target"));
    assert_eq!(
        std::fs::read(server.directory.path().join("target")).unwrap(),
        b"committed"
    );
    service.shutdown().await.unwrap();
}
async fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    listener.local_addr().unwrap().port()
}
async fn echo_server() -> (u16, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let task = tokio::spawn(async move {
        let mut tasks = tokio::task::JoinSet::new();
        loop {
            tokio::select! {accepted=listener.accept()=>{let(stream,_)=accepted.unwrap();tasks.spawn(async move{let(mut read,mut write)=stream.into_split();let _=tokio::io::copy(&mut read,&mut write).await;});},_=tasks.join_next(),if !tasks.is_empty()=>{}}
        }
    });
    (port, task)
}
#[tokio::test]
async fn local_remote_and_dynamic_tunnels_forward_real_bytes() {
    let server = Server::start(Settings::default()).await;
    let (mut service, client, auth) = service(&server, false);
    let (destination, echo) = echo_server().await;
    for mode in 0..3 {
        let port = free_port().await;
        let listen = TunnelEndpoint {
            host: "127.0.0.1".into(),
            port,
        };
        let target = TunnelEndpoint {
            host: "127.0.0.1".into(),
            port: destination,
        };
        let forward = match mode {
            0 => TunnelForwardConfig::Local {
                listen,
                destination: target,
            },
            1 => TunnelForwardConfig::Remote {
                listen,
                destination: target,
            },
            _ => TunnelForwardConfig::Dynamic { listen },
        };
        let id = client
            .start_tunnel(StartTunnelRequest {
                config_id: TunnelConfigId::new(),
                config_name: "test forwarding".into(),
                target: server.target(auth.clone()),
                forward,
                dependencies: vec![],
            })
            .await
            .unwrap();
        wait(&client, |s| {
            s.tunnel_runs
                .iter()
                .any(|r| r.id == id && matches!(r.state, TunnelRunState::Running))
        })
        .await;
        tokio::time::timeout(Duration::from_secs(4), async {
            let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            if mode == 2 {
                stream.write_all(&[5, 1, 0]).await.unwrap();
                let mut reply = [0; 2];
                stream.read_exact(&mut reply).await.unwrap();
                assert_eq!(reply, [5, 0]);
                let mut connect = vec![5, 1, 0, 1, 127, 0, 0, 1];
                connect.extend(destination.to_be_bytes());
                stream.write_all(&connect).await.unwrap();
                let mut reply = [0; 10];
                stream.read_exact(&mut reply).await.unwrap();
                assert_eq!(reply[1], 0);
            }
            stream.write_all(b"forwarded").await.unwrap();
            let mut bytes = [0; 9];
            stream.read_exact(&mut bytes).await.unwrap();
            assert_eq!(&bytes, b"forwarded");
        })
        .await
        .unwrap();
        client.stop_tunnel(id).await.unwrap();
    }
    service.shutdown().await.unwrap();
    echo.abort();
    let _ = echo.await;
}

#[tokio::test]
async fn cancelling_upload_preserves_existing_target_and_cleans_owned_temporary_file() {
    let server = Server::start(Settings {
        atomic_replace: true,
        slow_writes: true,
        ..Default::default()
    })
    .await;
    std::fs::write(server.directory.path().join("target"), b"old contents").unwrap();
    let (mut service, client, auth) = service(&server, false);
    let parent = terminal(&client, server.target(auth)).await;
    let source = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(source.path(), vec![7; 1024 * 1024]).unwrap();
    let mut events = client.subscribe().events;
    let id = client
        .start_file_operation(StartFileOperationRequest {
            terminal_run_id: parent,
            operation: single_upload(source.path(), "/target", FileConflictPolicy::Overwrite),
        })
        .await
        .unwrap();
    wait(&client, |s| {
        s.file_operation_runs
            .iter()
            .any(|r| r.id == id && r.progress.transferred_bytes > 0)
    })
    .await;
    client.stop_file_operation(id).await.unwrap();
    let result = file_end(&mut events, id).await;
    assert!(
        matches!(result.state,FileOperationRunState::Ended{result:FileOperationRunResult::Stopped,ref cleanup_issues}if cleanup_issues.is_empty()),
        "{result:?}"
    );
    assert_eq!(
        std::fs::read(server.directory.path().join("target")).unwrap(),
        b"old contents"
    );
    assert_eq!(
        std::fs::read_dir(server.directory.path()).unwrap().count(),
        1
    );
    assert!(matches!(
        client.snapshot().terminal_runs[0].state,
        TerminalRunState::Running
    ));
    service.shutdown().await.unwrap();
}

#[tokio::test]
async fn conflicting_batch_targets_fail_before_writing_even_with_overwrite() {
    let server = Server::start(Settings::default()).await;
    let (mut service, client, auth) = service(&server, false);
    let id = terminal(&client, server.target(auth)).await;
    let local = tempfile::tempdir().unwrap();
    for policy in [
        FileConflictPolicy::Overwrite,
        FileConflictPolicy::Skip,
        FileConflictPolicy::Fail,
    ] {
        let items = ["/one/report.txt", "/two/report.txt"]
            .into_iter()
            .map(|remote| FileTransferItem {
                local_path: local.path().join("report.txt"),
                remote_path: RemotePath::new(remote).unwrap(),
            })
            .collect();
        let err = client
            .start_file_operation(StartFileOperationRequest {
                terminal_run_id: id,
                operation: FileOperationSpec::Download {
                    items,
                    conflict_policy: policy,
                },
            })
            .await
            .unwrap_err();
        assert_eq!(err.kind, TerminalErrorKind::Conflict);
        assert_eq!(std::fs::read_dir(local.path()).unwrap().count(), 0);
    }
    service.shutdown().await.unwrap();
}

#[tokio::test]
async fn stop_during_pty_confirmation_prevents_exec() {
    let server = Server::start(Settings {
        hold_pty: true,
        ..Default::default()
    })
    .await;
    let (mut service, client, auth) = service(&server, false);
    let id = client
        .start_command(
            StartCommandRequest {
                command: CommandStartSpec {
                    config_id: CommandConfigId::new(),
                    config_name: "test".into(),
                    target: CommandStartTarget::Ssh(server.target(auth)),
                    command: "test-command".into(),
                    auto_inputs: Vec::new(),
                },
                reuse_policy: CommandReusePolicy::AlwaysNew,
            },
            CancellationToken::new(),
        )
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(3), server.data.pty_pending.notified())
        .await
        .unwrap();
    let closing = tokio::spawn({
        let c = client.clone();
        async move { c.stop_command(id).await }
    });
    wait(&client, |s| {
        s.command_runs
            .iter()
            .filter(|r| r.id == id)
            .all(|r| matches!(r.state, CommandRunState::Stopping { .. }))
    })
    .await;
    assert_eq!(server.data.command_count.load(Ordering::SeqCst), 0);
    server.data.pty_ready.notify_one();
    closing.await.unwrap().unwrap();
    service.shutdown().await.unwrap();
    assert_eq!(
        server.data.command_count.load(Ordering::SeqCst),
        0,
        "new remote command issued after stopping"
    );
}

enum StopPoint {
    DeleteCheck,
    OverwriteCheck,
    CommitReply,
}

async fn stop_file_at(point: StopPoint) {
    let overwrite = !matches!(point, StopPoint::DeleteCheck);
    let committed = matches!(point, StopPoint::CommitReply);
    let server = Server::start(Settings {
        atomic_replace: overwrite,
        hold_lstat: match point {
            StopPoint::DeleteCheck => Some(1),
            StopPoint::OverwriteCheck => Some(2),
            StopPoint::CommitReply => None,
        },
        hold_commit_reply: committed,
        ..Default::default()
    })
    .await;
    let (mut service, client, auth) = service(&server, false);
    let parent = terminal(&client, server.target(auth)).await;
    let target = server.directory.path().join("target");
    std::fs::write(&target, "before").unwrap();
    let local = tempfile::tempdir().unwrap();
    let source = local.path().join("source");
    std::fs::write(&source, "after").unwrap();
    let operation = if overwrite {
        single_upload(source, "/target", FileConflictPolicy::Overwrite)
    } else {
        FileOperationSpec::Delete {
            paths: vec![RemotePath::new("/target").unwrap()],
        }
    };
    let mut events = client.subscribe().events;
    let id = client
        .start_file_operation(StartFileOperationRequest {
            terminal_run_id: parent,
            operation,
        })
        .await
        .unwrap();
    tokio::time::timeout(
        Duration::from_secs(3),
        server.data.request_pending.notified(),
    )
    .await
    .unwrap();
    let closing = tokio::spawn({
        let c = client.clone();
        async move { c.stop_file_operation(id).await }
    });
    wait(&client, |s| {
        s.file_operation_runs
            .iter()
            .any(|r| r.id == id && matches!(r.state, FileOperationRunState::Stopping { .. }))
    })
    .await;
    let expected = if committed { "after" } else { "before" };
    assert_eq!(std::fs::read_to_string(&target).unwrap(), expected);
    server.data.request_resume.notify_one();
    closing.await.unwrap().unwrap();
    let run = file_end(&mut events, id).await;
    service.shutdown().await.unwrap();
    assert_eq!(std::fs::read_to_string(&target).unwrap(), expected);
    assert_eq!(
        std::fs::read_dir(server.directory.path()).unwrap().count(),
        1
    );
    assert_eq!(run.progress.completed_entries, u64::from(committed));
    if committed {
        succeeded(&run);
    } else {
        assert!(
            matches!(run.state, FileOperationRunState::Ended {
            result: FileOperationRunResult::Stopped, ref cleanup_issues
        } if cleanup_issues.is_empty()),
            "{run:?}"
        );
    }
}

#[tokio::test]
async fn stop_during_lookup_prevents_delete() {
    stop_file_at(StopPoint::DeleteCheck).await;
}

#[tokio::test]
async fn stop_during_final_lookup_prevents_overwrite() {
    stop_file_at(StopPoint::OverwriteCheck).await;
}

#[tokio::test]
async fn stop_during_final_commit_preserves_confirmed_success() {
    stop_file_at(StopPoint::CommitReply).await;
}
