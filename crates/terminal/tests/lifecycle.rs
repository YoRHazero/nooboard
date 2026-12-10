#![cfg(unix)]
use nooboard_terminal::*;
use std::{sync::Arc, time::Duration};
struct Reject;
impl SshHostVerifier for Reject {
    fn verify(
        &self,
        _: SshHostVerificationRequest,
        _: CancellationToken,
    ) -> BoxFuture<'_, Result<()>> {
        Box::pin(async {
            Err(TerminalError::new(
                TerminalErrorKind::HostKeyRejected,
                "test does not allow SSH",
            ))
        })
    }
}
fn service() -> (TerminalService, Terminal) {
    let mut options = TerminalServiceOptions::default();
    options.stop.stop_grace_timeout = Duration::from_millis(150);
    options.stop.force_stop_timeout = Duration::from_secs(2);
    options.stop.shutdown_timeout = Duration::from_secs(5);
    let service = TerminalService::start(
        options,
        TerminalServiceDependencies {
            host_verifier: Arc::new(Reject),
        },
    )
    .unwrap();
    let terminal = service.handle();
    (service, terminal)
}
fn command(text: &str) -> CommandStartSpec {
    CommandStartSpec {
        auto_inputs: vec![],
        config_id: CommandConfigId::new(),
        config_name: "test command".into(),
        target: CommandStartTarget::Local,
        command: text.into(),
    }
}
fn root(dependencies: Vec<DependencyStartSpec>) -> StartTerminalRequest {
    StartTerminalRequest {
        config_id: Some(TerminalConfigId::new()),
        name: "test terminal".into(),
        target: TerminalStartTarget::Local,
        dependencies,
    }
}
fn dependency(command: CommandStartSpec) -> DependencyStartSpec {
    DependencyStartSpec {
        command,
        reuse_policy: CommandReusePolicy::Shared,
    }
}
async fn state(terminal: &Terminal, predicate: impl Fn(&TerminalSnapshot) -> bool) {
    let mut subscription = terminal.subscribe();
    tokio::time::timeout(Duration::from_secs(6), async {
        if predicate(&subscription.initial_snapshot) {
            return;
        }
        while let Some(snapshot) = subscription.snapshots.next().await {
            if predicate(&snapshot) {
                return;
            }
        }
        panic!("service closed before expected state");
    })
    .await
    .unwrap_or_else(|_| panic!("unexpected state: {:?}", terminal.snapshot()));
}
async fn command_end(events: &mut TerminalEventStream, id: CommandRunId) -> CommandRun {
    tokio::time::timeout(Duration::from_secs(6), async {
        loop {
            if let Some(TerminalEvent::CommandEnded { run }) = events.next().await.unwrap()
                && run.id == id
            {
                return run;
            }
        }
    })
    .await
    .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dependency_commands_accept_automatic_input_and_preserve_command_echo() {
    let (mut service, terminal) = service();
    let mut spec = command(
        "printf 'Answer:'; IFS= read -r answer; [ \"$answer\" = 'test-value' ] || exit 9; printf '::nooboard:v1:ready::\\n'; exec sleep 30",
    );
    spec.auto_inputs = vec![CommandAutoInput {
        prefix: "Answer:".into(),
        value: SecretString::new("test-value"),
    }];
    // Command text may contain test values; the rule's Debug must not expose its value.
    assert!(!format!("{:?}", spec.auto_inputs).contains("test-value"));
    let owner = terminal
        .start_terminal(root(vec![dependency(spec)]))
        .await
        .unwrap();
    state(&terminal, |s| {
        s.terminal_runs
            .iter()
            .any(|run| run.id == owner && matches!(run.state, TerminalRunState::Running))
    })
    .await;
    let snapshot = terminal.snapshot();
    assert!(snapshot.command_runs[0].ready_marker_received);
    let output = terminal
        .subscribe_output(TerminalIoTarget::Command(snapshot.command_runs[0].id))
        .await
        .unwrap();
    assert!(String::from_utf8_lossy(&output.initial_output.data).contains("Answer:test-value"));
    service.shutdown().await.unwrap();
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shared_dependencies_are_single_instance_and_release_on_last_owner() {
    let (mut service, terminal) = service();
    let spec = command("printf '::nooboard:v1:ready::\\n'; exec sleep 30");
    let (a, b) = tokio::join!(
        terminal.start_terminal(root(vec![dependency(spec.clone())])),
        terminal.start_terminal(root(vec![dependency(spec)]))
    );
    let (a, b) = (a.unwrap(), b.unwrap());
    state(&terminal, |s| {
        s.terminal_runs.len() == 2
            && s.terminal_runs
                .iter()
                .all(|r| matches!(r.state, TerminalRunState::Running))
    })
    .await;
    let snapshot = terminal.snapshot();
    assert_eq!(snapshot.command_runs.len(), 1);
    assert!(snapshot.command_runs[0].ready_marker_received);
    let mut output = terminal
        .subscribe_output(TerminalIoTarget::Command(snapshot.command_runs[0].id))
        .await
        .unwrap();
    let mut bytes = output.initial_output.data;
    terminal.stop_terminal(a).await.unwrap();
    assert_eq!(terminal.snapshot().command_runs.len(), 1);
    terminal.stop_terminal(b).await.unwrap();
    state(&terminal, TerminalSnapshot::is_empty).await;
    // Stopping the PTY can produce a final chunk before EOF.
    tokio::time::timeout(Duration::from_secs(2), async {
        while let Some(chunk) = output.stream.next().await.unwrap() {
            bytes.extend(chunk.data);
        }
    })
    .await
    .unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("::nooboard"));
    service.shutdown().await.unwrap();
}

fn service_with_grace(stop_grace_timeout: Duration) -> (TerminalService, Terminal) {
    let mut options = TerminalServiceOptions::default();
    options.stop.stop_grace_timeout = stop_grace_timeout;
    let service = TerminalService::start(
        options,
        TerminalServiceDependencies {
            host_verifier: Arc::new(Reject),
        },
    )
    .unwrap();
    let terminal = service.handle();
    (service, terminal)
}
/// Starts the user's default shell, as a terminal tab runs it.
async fn local_shell(stop_grace_timeout: Duration) -> (TerminalService, Terminal, TerminalRunId) {
    let (service, terminal) = service_with_grace(stop_grace_timeout);
    let id = terminal
        .start_terminal(StartTerminalRequest {
            config_id: None,
            name: "local shell".into(),
            target: TerminalStartTarget::Local,
            dependencies: vec![],
        })
        .await
        .unwrap();
    state(&terminal, |s| {
        s.terminal_runs
            .iter()
            .any(|r| r.id == id && r.state == TerminalRunState::Running)
    })
    .await;
    (service, terminal, id)
}
/// Types `line` into a local shell and waits until `ready` appears in the output.
/// `ready` must not occur in `line`, because the terminal echoes what is typed.
async fn run_in_shell(terminal: &Terminal, target: TerminalIoTarget, line: &str, ready: &str) {
    let mut output = terminal.subscribe_output(target).await.unwrap();
    terminal
        .write_input(target, format!("{line}\r").into_bytes())
        .await
        .unwrap();
    let mut data = output.initial_output.data;
    tokio::time::timeout(Duration::from_secs(6), async {
        while !String::from_utf8_lossy(&data).contains(ready) {
            data.extend(output.stream.next().await.unwrap().unwrap().data);
        }
    })
    .await
    .unwrap_or_else(|_| panic!("no {ready:?} in {:?}", String::from_utf8_lossy(&data)));
}
/// Stops a terminal and returns its ended run, whose `stop_method` says whether it was forced.
async fn stop_and_end(terminal: &Terminal, id: TerminalRunId) -> TerminalRun {
    let mut events = terminal.subscribe().events;
    terminal.stop_terminal(id).await.unwrap();
    loop {
        if let Some(TerminalEvent::TerminalEnded { run }) = events.next().await.unwrap()
            && run.id == id
        {
            return run;
        }
    }
}

const HANGUP_MARKER: &str = "NOOBOARD_TEST_HANGUP_MARKER";
/// Run inside a terminal by `stopping_a_local_shell_lets_hangup_handlers_finish`.
/// Like an editor's emergency save, a hang-up starts a short cleanup that SIGTERM cuts short.
#[test]
#[ignore = "helper process for the hang-up test"]
fn hangup_cleanup_helper() {
    let Some(marker) = std::env::var_os(HANGUP_MARKER) else {
        return;
    };
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            use tokio::signal::unix::{SignalKind, signal};
            let mut hangup = signal(SignalKind::hangup()).unwrap();
            let mut terminate = signal(SignalKind::terminate()).unwrap();
            println!("hangup-helper-ready");
            hangup.recv().await;
            let outcome = tokio::select! {
                _ = tokio::time::sleep(Duration::from_millis(300)) => "saved",
                _ = terminate.recv() => "interrupted",
            };
            std::fs::write(marker, outcome).unwrap();
        });
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stopping_a_local_shell_lets_hangup_handlers_finish() {
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("outcome");
    // SIGTERM may follow after 2 s, long after the helper's 300 ms cleanup.
    let (mut service, terminal, id) = local_shell(Duration::from_secs(4)).await;
    let helper = std::env::current_exe().unwrap();
    let line = format!(
        "{HANGUP_MARKER}='{}' '{}' --exact hangup_cleanup_helper --ignored --nocapture",
        marker.display(),
        helper.display()
    );
    run_in_shell(
        &terminal,
        TerminalIoTarget::Terminal(id),
        &line,
        "hangup-helper-ready",
    )
    .await;
    let run = stop_and_end(&terminal, id).await;
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), "saved");
    assert_eq!(run.stop_method, Some(StopMethod::Graceful));
    service.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stopping_a_command_that_ignores_every_request_kills_it_when_forced() {
    // The runtime forces the stop after the grace period; the driver keeps no deadline of its own.
    let (mut service, terminal) = service_with_grace(Duration::from_millis(500));
    let id = terminal
        .start_command(
            StartCommandRequest {
                command: command(
                    "trap '' HUP TERM; printf '::nooboard:v1:ready::\\n'; while :; do sleep 1; done",
                ),
                reuse_policy: CommandReusePolicy::Shared,
            },
            CancellationToken::new(),
        )
        .await
        .unwrap();
    state(&terminal, |s| {
        s.command_runs
            .iter()
            .any(|r| r.id == id && r.ready_marker_received)
    })
    .await;
    let mut events = terminal.subscribe().events;
    terminal.stop_command(id).await.unwrap();
    let run = command_end(&mut events, id).await;
    assert_eq!(run.stop_method, Some(StopMethod::Forced));
    service.shutdown().await.unwrap();
}

#[tokio::test]
async fn subscriptions_publish_unchanged_snapshots_and_stay_closed_after_shutdown() {
    let (mut service, terminal) = service();
    let mut sub = terminal.subscribe();
    terminal.stop_command(CommandRunId::new()).await.unwrap();
    assert_eq!(
        sub.snapshots.next().await,
        Some(sub.initial_snapshot.clone())
    );
    service.shutdown().await.unwrap();
    for mut stream in [sub, terminal.subscribe()] {
        for _ in 0..2 {
            assert_eq!(stream.snapshots.next().await, None);
            assert_eq!(stream.events.next().await.unwrap(), None);
        }
    }
}

#[tokio::test]
async fn manager_failure_survives_another_shutdown_attempt() {
    struct FailingLease;
    impl RunLeaseProvider for FailingLease {
        fn acquire(&self, _: RunId, _: &[TerminalConfigReference]) -> Box<dyn RunLease> {
            panic!("injected manager failure")
        }
    }
    let mut service = TerminalService::start_with_leases(
        TerminalServiceOptions::default(),
        TerminalServiceDependencies {
            host_verifier: Arc::new(Reject),
        },
        Arc::new(FailingLease),
    )
    .unwrap();
    let terminal = service.handle();
    assert_eq!(
        terminal
            .start_terminal(root(vec![]))
            .await
            .unwrap_err()
            .kind,
        TerminalErrorKind::ServiceShuttingDown
    );
    let error = service.shutdown().await.unwrap_err();
    assert!(error.pending_runs.is_empty());
    assert_eq!(error.errors[0].kind, TerminalErrorKind::StopFailed);
    assert_eq!(service.shutdown().await.unwrap_err(), error);
}
