//! Core integration: ephemeral identities, in-memory clipboard and loopback SSH only.
use super::{Clipboard, bounded, start};
use crate::{Error, features::terminal::domain::config::StartKind, terminal::*};
use std::sync::atomic::Ordering;
#[allow(dead_code)]
#[path = "../../../terminal/tests/support/mod.rs"]
mod ssh;

async fn state(
    workspace: &TerminalWorkspace,
    predicate: impl Fn(&TerminalWorkspaceSnapshot) -> bool,
) {
    let mut snapshots = workspace.subscribe();
    bounded(async {
        loop {
            if predicate(&snapshots.borrow_and_update()) {
                return;
            }
            snapshots.changed().await.unwrap();
        }
    })
    .await;
}
fn command(text: &str) -> CommandInput {
    CommandInput {
        auto_inputs: vec![],
        name: "test command".into(),
        target: CommandTarget::Local,
        command: text.into(),
    }
}
async fn ssh_target(workspace: &TerminalWorkspace, server: &ssh::Server) -> SshTargetConfigId {
    workspace
        .create_ssh_target(SshTargetInput {
            name: "test server".into(),
            address: SshAddressSource::Host(server.address.ip().to_string()),
            port: server.address.port(),
            username: "tester".into(),
            auth: SshAuthInput::Password,
        })
        .await
        .unwrap()
}
async fn ssh_terminal(
    workspace: &TerminalWorkspace,
    target: SshTargetConfigId,
) -> TerminalConfigId {
    workspace
        .create_terminal(TerminalInput {
            name: "remote".into(),
            target: TerminalTarget::Ssh(target),
            dependencies: vec![],
        })
        .await
        .unwrap()
}
async fn prompt(workspace: &TerminalWorkspace) -> TerminalPrompt {
    state(workspace, |s| !s.prompts.is_empty()).await;
    workspace.snapshot().prompts[0].clone()
}
async fn empty(workspace: &TerminalWorkspace) {
    state(workspace, |s| s.runs.is_empty()).await;
}

fn auto_input(prefix: &str, value: Option<&str>) -> CommandAutoInputEdit {
    CommandAutoInputEdit {
        prefix: prefix.into(),
        value: value
            .map(|text| AutoInputValue::Set(SecretInput::text(text.into())))
            .unwrap_or(AutoInputValue::Keep),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn command_auto_inputs_preserve_order_encrypt_values_and_bind_copies() {
    use crate::features::terminal::{
        adapters::{
            self,
            identity::SecretsAdapter,
            repository::{KEY, Repository},
        },
        ports::{
            repository::TerminalRepository,
            secrets::{SecretScope, SecretsPort},
        },
    };
    let (storage_owner, storage) = nooboard_storage::StorageService::start(
        crate::BackendConfig::Sqlite(crate::SqliteOptions::in_memory()),
        Default::default(),
    )
    .await
    .unwrap();
    let (mut identity_owner, identity) = nooboard_identity::IdentityService::start(
        nooboard_identity::IdentityConfig::Ephemeral,
        Default::default(),
    )
    .await
    .unwrap();
    let (network_owner, network, _) = super::start_network(nooboard_network::Options {
        listen: "127.0.0.1:0".parse().unwrap(),
        pairing_listen: "127.0.0.1:0".parse().unwrap(),
        discovery: false,
        ..Default::default()
    })
    .await;
    let mut owner = adapters::create(storage.clone(), identity.clone(), network.clone())
        .await
        .unwrap();
    let workspace = &owner.workspace;
    let mut input = command("exit 0");
    input.auto_inputs = vec![
        auto_input("Zulu:", Some(" original-secret ")),
        auto_input("Alpha:", Some("")),
    ];
    let id = workspace.create_command(input).await.unwrap();
    assert_eq!(
        workspace.snapshot().commands[0].auto_inputs,
        ["Zulu:", "Alpha:"]
    );
    let repo = Repository(storage.clone());
    let original = repo.load().await.unwrap().commands[&id].clone();
    let mut edit = command("exit 0");
    edit.auto_inputs = vec![
        auto_input("New:", Some("new-secret")),
        auto_input("Alpha:", None),
        auto_input("Zulu:", Some(" replacement-secret ")),
    ];
    workspace.update_command(id, edit).await.unwrap();
    assert_eq!(
        workspace.snapshot().commands[0].auto_inputs,
        ["Zulu:", "Alpha:", "New:"]
    );
    let updated = repo.load().await.unwrap().commands[&id].clone();
    assert_eq!(
        original.auto_inputs["Alpha:"],
        updated.auto_inputs["Alpha:"]
    );
    assert_ne!(original.auto_inputs["Zulu:"], updated.auto_inputs["Zulu:"]);

    for rules in [
        vec![auto_input("Missing:", None)],
        vec![auto_input("", Some("x"))],
        vec![auto_input("Bad\n", Some("x"))],
        vec![auto_input("Value:", Some("x\ny"))],
        vec![
            auto_input("Repeated:", Some("x")),
            auto_input("Repeated:", Some("y")),
        ],
    ] {
        let mut edit = command("exit 0");
        edit.auto_inputs = rules;
        assert!(workspace.update_command(id, edit).await.is_err());
    }
    assert_eq!(repo.load().await.unwrap().commands[&id], updated);
    let TerminalConfigReference::Command(copy) = workspace
        .copy_config(TerminalConfigReference::Command(id))
        .await
        .unwrap()
    else {
        panic!()
    };
    let catalog = repo.load().await.unwrap();
    let (plan, references) = catalog
        .freeze(StartKind::Command(copy, CommandReusePolicy::Shared))
        .unwrap();
    assert_eq!(references, [TerminalConfigReference::Command(copy)]);
    assert_eq!(plan.catalog.commands.len(), 1);
    let copied = &plan.catalog.commands[&copy];
    assert_eq!(copied, &catalog.commands[&copy]);
    let secrets = SecretsAdapter(identity.clone());
    for (key, encrypted) in &copied.auto_inputs {
        assert_ne!(encrypted, &updated.auto_inputs[key]);
        let opened = secrets
            .open(
                SecretScope::CommandInput(copy, key.clone()),
                encrypted.clone(),
            )
            .await
            .unwrap();
        let expected = secrets
            .open(
                SecretScope::CommandInput(id, key.clone()),
                updated.auto_inputs[key].clone(),
            )
            .await
            .unwrap();
        assert_eq!(opened.expose(), expected.expose());
        assert!(
            secrets
                .open(
                    SecretScope::CommandInput(id, key.clone()),
                    encrypted.clone()
                )
                .await
                .is_err()
        );
        assert!(
            secrets
                .open(
                    SecretScope::CommandInput(copy, "wrong-key".into()),
                    encrypted.clone()
                )
                .await
                .is_err()
        );
    }
    let persisted = storage.settings().get(KEY).await.unwrap().unwrap();
    let snapshot = serde_json::to_string(&workspace.snapshot()).unwrap();
    for secret in ["original-secret", "replacement-secret", "new-secret"] {
        assert!(!persisted.contains(secret));
        assert!(!snapshot.contains(secret));
    }
    assert!(!snapshot.contains("ciphertext"));
    bounded(owner.shutdown()).await.unwrap();
    let mut owner = adapters::create(storage.clone(), identity.clone(), network)
        .await
        .unwrap();
    assert_eq!(
        owner
            .workspace
            .snapshot()
            .commands
            .iter()
            .find(|c| c.id == id)
            .unwrap()
            .auto_inputs,
        ["Zulu:", "Alpha:", "New:"]
    );
    let mut edit = command("exit 0");
    edit.auto_inputs = vec![auto_input("Alpha:", None)];
    owner.workspace.update_command(id, edit).await.unwrap();
    assert_eq!(
        repo.load().await.unwrap().commands[&id]
            .auto_inputs
            .keys()
            .collect::<Vec<_>>(),
        [&"Alpha:".to_string()]
    );
    bounded(owner.shutdown()).await.unwrap();
    network_owner.shutdown().await.unwrap();
    identity_owner.shutdown().await.unwrap();
    storage_owner.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ssh_trust_precedes_password_and_success_remembers_without_exposing_secrets() {
    let server = ssh::Server::start(Default::default()).await;
    let (mut service, app) = start(&Clipboard::new()).await;
    let workspace = app.terminal();
    let target = ssh_target(&workspace, &server).await;
    let config = ssh_terminal(&workspace, target).await;
    let run = workspace.start_terminal(config).await.unwrap();
    let host = prompt(&workspace).await;
    assert!(matches!(host.kind, TerminalPromptKind::HostTrust { .. }));
    assert_eq!(server.data.passwords.load(Ordering::SeqCst), 0);
    workspace.confirm_host(host.id, true).await.unwrap();
    let password = prompt(&workspace).await;
    assert!(matches!(password.kind, TerminalPromptKind::Password { .. }));
    workspace
        .answer_password(password.id, SecretInput::text("test-password".into()), true)
        .await
        .unwrap();
    state(&workspace, |s| {
        s.runs
            .terminal_runs
            .iter()
            .any(|r| r.id == run && r.state == TerminalRunState::Running)
    })
    .await;
    assert!(matches!(
        workspace.snapshot().ssh_targets[0].auth,
        SshAuthSummary::Password { saved: true }
    ));
    let serialized = serde_json::to_string(&workspace.snapshot()).unwrap();
    assert!(!serialized.contains("test-password") && !serialized.contains("ciphertext"));
    // SFTP stays attached to the existing SSH transport.
    workspace
        .list_directory(run, None, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(server.data.transports.load(Ordering::SeqCst), 1);
    assert_eq!(server.data.subsystems.load(Ordering::SeqCst), 1);
    workspace.stop_terminal(run).await.unwrap();
    empty(&workspace).await;
    let next = workspace.start_terminal(config).await.unwrap();
    state(&workspace, |s| {
        s.runs
            .terminal_runs
            .iter()
            .any(|r| r.id == next && r.state == TerminalRunState::Running)
    })
    .await;
    assert!(workspace.snapshot().prompts.is_empty());
    // Explicit replacement is compare-and-set; mismatched host keys never prompt for a password.
    workspace.stop_terminal(next).await.unwrap();
    empty(&workspace).await;
    let wrong = SshPublicKey {
        algorithm: "ssh-ed25519".into(),
        bytes: vec![1, 2, 3],
    };
    workspace
        .replace_host_key(target, Some(server.key.clone()), wrong.clone())
        .await
        .unwrap();
    assert!(
        workspace
            .replace_host_key(target, Some(server.key.clone()), server.key.clone())
            .await
            .is_err()
    );
    workspace.start_terminal(config).await.unwrap();
    state(&workspace, |s| {
        matches!(s.issue, Some(TerminalIssue::HostKeyChanged { .. }))
    })
    .await;
    empty(&workspace).await;
    assert_eq!(server.data.passwords.load(Ordering::SeqCst), 2);
    bounded(service.shutdown()).await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rejected_password_and_cancelled_prompts_do_not_persist_credentials() {
    let server = ssh::Server::start(Default::default()).await;
    let (mut service, app) = start(&Clipboard::new()).await;
    let workspace = app.terminal();
    let target = ssh_target(&workspace, &server).await;
    let config = ssh_terminal(&workspace, target).await;
    workspace.start_terminal(config).await.unwrap();
    let host = prompt(&workspace).await;
    workspace.cancel_prompt(host.id).await.unwrap();
    empty(&workspace).await;
    workspace.cancel_prompt(host.id).await.unwrap();
    assert!(matches!(
        workspace.confirm_host(host.id, true).await,
        Err(Error::NotFound)
    ));
    assert!(workspace.snapshot().ssh_targets[0].trusted_key.is_none());
    workspace.start_terminal(config).await.unwrap();
    workspace
        .confirm_host(prompt(&workspace).await.id, true)
        .await
        .unwrap();
    workspace
        .answer_password(
            prompt(&workspace).await.id,
            SecretInput::text("wrong-password".into()),
            true,
        )
        .await
        .unwrap();
    empty(&workspace).await;
    assert!(matches!(
        workspace.snapshot().ssh_targets[0].auth,
        SshAuthSummary::Password { saved: false }
    ));
    bounded(service.shutdown()).await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn imported_private_keys_are_unlocked_encrypted_bound_to_id_and_copied_without_trust() {
    use crate::features::terminal::{
        adapters::{
            self,
            identity::SecretsAdapter,
            repository::{KEY, Repository},
        },
        domain::config::SshAuthConfig,
        ports::{
            repository::TerminalRepository,
            secrets::{SecretField, SecretScope, SecretsPort},
        },
    };
    let (storage_owner, storage) = nooboard_storage::StorageService::start(
        crate::BackendConfig::Sqlite(crate::SqliteOptions::in_memory()),
        Default::default(),
    )
    .await
    .unwrap();
    let (mut identity_owner, identity) = nooboard_identity::IdentityService::start(
        nooboard_identity::IdentityConfig::Ephemeral,
        Default::default(),
    )
    .await
    .unwrap();
    let (network_owner, network, _) = super::start_network(nooboard_network::Options {
        listen: "127.0.0.1:0".parse().unwrap(),
        pairing_listen: "127.0.0.1:0".parse().unwrap(),
        discovery: false,
        ..Default::default()
    })
    .await;
    let mut owner = adapters::create(storage.clone(), identity.clone(), network)
        .await
        .unwrap();
    let workspace = &owner.workspace;
    let private =
        russh::keys::PrivateKey::random(&mut rand::rng(), russh::keys::Algorithm::Ed25519).unwrap();
    let encrypted = private
        .encrypt(&mut rand::rng(), "import-passphrase")
        .unwrap()
        .to_openssh(russh::keys::ssh_key::LineEnding::LF)
        .unwrap();
    let make = |password: &str| SshTargetInput {
        name: "key".into(),
        address: SshAddressSource::Host("127.0.0.1".into()),
        port: 22,
        username: "test".into(),
        auth: SshAuthInput::ImportPrivateKey {
            private_key: SecretInput::text(encrypted.to_string()),
            passphrase: Some(SecretInput::text(password.into())),
        },
    };
    assert!(
        workspace
            .create_ssh_target(make("bad-passphrase"))
            .await
            .is_err()
    );
    assert!(workspace.snapshot().ssh_targets.is_empty());
    let id = workspace
        .create_ssh_target(make("import-passphrase"))
        .await
        .unwrap();
    workspace
        .replace_host_key(
            id,
            None,
            SshPublicKey {
                algorithm: "test".into(),
                bytes: vec![1],
            },
        )
        .await
        .unwrap();
    let TerminalConfigReference::SshTarget(copy) = workspace
        .copy_config(TerminalConfigReference::SshTarget(id))
        .await
        .unwrap()
    else {
        panic!()
    };
    let terminal = ssh_terminal(workspace, id).await;
    let repo = Repository(storage.clone());
    let catalog = repo.load().await.unwrap();
    let (plan, references) = catalog.freeze(StartKind::Terminal(terminal)).unwrap();
    assert_eq!(
        references,
        [
            TerminalConfigReference::Terminal(terminal),
            TerminalConfigReference::SshTarget(id)
        ]
    );
    assert_eq!(plan.catalog.ssh_targets.len(), 1);
    assert_eq!(plan.catalog.ssh(id).unwrap(), catalog.ssh(id).unwrap());
    assert!(plan.catalog.trusted_hosts.is_empty());
    let key = |id| match &catalog.ssh_targets[&id].auth {
        SshAuthConfig::PrivateKey { private_key } => private_key.clone(),
        _ => panic!(),
    };
    assert_ne!(key(id), key(copy));
    let secrets = SecretsAdapter(identity);
    let opened = secrets
        .open(SecretScope::Ssh(copy, SecretField::PrivateKey), key(copy))
        .await
        .unwrap();
    let parsed =
        russh::keys::decode_secret_key(std::str::from_utf8(opened.expose()).unwrap(), None)
            .unwrap();
    assert_eq!(parsed.public_key(), private.public_key());
    assert!(
        secrets
            .open(SecretScope::Ssh(copy, SecretField::PrivateKey), key(id))
            .await
            .is_err()
    );
    assert!(
        secrets
            .open(SecretScope::Ssh(id, SecretField::Password), key(id))
            .await
            .is_err()
    );
    assert!(!catalog.trusted_hosts.contains_key(&copy));
    let persisted = storage.settings().get(KEY).await.unwrap().unwrap();
    for forbidden in ["import-passphrase", "BEGIN OPENSSH PRIVATE KEY"] {
        assert!(!persisted.contains(forbidden));
    }
    assert!(
        !serde_json::to_string(&workspace.snapshot())
            .unwrap()
            .contains("ciphertext")
    );
    // A failed write cannot publish an unpersisted edit.
    storage_owner.shutdown().await.unwrap();
    assert!(workspace.create_command(command("exit 0")).await.is_err());
    assert!(workspace.snapshot().commands.is_empty());
    bounded(owner.shutdown()).await.unwrap();
    network_owner.shutdown().await.unwrap();
    identity_owner.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn failed_terminal_shutdown_retains_core_owners_and_can_be_retried() {
    use crate::{contracts::PortFuture, features::terminal::ports::engine::TerminalEngineOwner};
    struct Fail;
    impl TerminalEngineOwner for Fail {
        fn shutdown(&mut self) -> PortFuture<'_, ()> {
            Box::pin(async { Err(Error::Internal) })
        }
    }
    struct Once {
        failed: bool,
        inner: Box<dyn TerminalEngineOwner>,
    }
    impl TerminalEngineOwner for Once {
        fn shutdown(&mut self) -> PortFuture<'_, ()> {
            Box::pin(async move {
                if !self.failed {
                    self.failed = true;
                    Err(Error::Internal)
                } else {
                    self.inner.shutdown().await
                }
            })
        }
    }
    let (mut service, app) = start(&Clipboard::new()).await;
    {
        let mut owners = service.feature_owners.lock().await;
        let terminal = &mut owners.terminal;
        let inner = std::mem::replace(&mut terminal.owner, Box::new(Fail));
        terminal.owner = Box::new(Once {
            failed: false,
            inner,
        });
    }
    let shared_owner = service.feature_owners.clone();
    let guard = shared_owner.lock().await;
    assert!(matches!(
        bounded(service.shutdown()).await,
        Err(Error::Busy)
    ));
    drop(guard);
    assert!(bounded(service.shutdown()).await.is_err());
    assert!(service.task.is_some());
    assert!(app.terminal().snapshot().closing);
    assert!(matches!(
        app.terminal().snapshot().issue,
        Some(TerminalIssue::Service { .. })
    ));
    // Global stop has not been sent and underlying service use still succeeds.
    assert!(!matches!(
        app.refresh_discovery().await,
        Err(Error::Stopped)
    ));
    app.set_settings(super::settings()).await.unwrap();
    assert!(matches!(
        app.terminal().create_command(command("exit 0")).await,
        Err(Error::Stopped)
    ));
    bounded(service.shutdown()).await.unwrap();
    assert_eq!(app.status().state, crate::AppState::Stopped);
}

#[tokio::test]
async fn stale_host_change_cannot_authorize_a_different_target() {
    let server = ssh::Server::start(Default::default()).await;
    let (mut service, app) = start(&Clipboard::new()).await;
    let workspace = app.terminal();
    let old = SshPublicKey {
        algorithm: "ssh-ed25519".into(),
        bytes: vec![1, 2, 3],
    };
    let mut notices = Vec::new();
    for _ in 0..2 {
        let target = ssh_target(&workspace, &server).await;
        workspace
            .replace_host_key(target, None, old.clone())
            .await
            .unwrap();
        let config = ssh_terminal(&workspace, target).await;
        workspace.start_terminal(config).await.unwrap();
        state(&workspace,|s|matches!(&s.issue,Some(TerminalIssue::HostKeyChanged{target_id,..}) if *target_id==target)).await;
        let Some(TerminalIssue::HostKeyChanged {
            change_id, address, ..
        }) = workspace.snapshot().issue
        else {
            panic!()
        };
        assert_eq!(address, server.address);
        notices.push((target, change_id));
        empty(&workspace).await;
    }
    assert!(workspace.confirm_host_change(notices[0].1).await.is_err());
    assert!(
        workspace
            .snapshot()
            .ssh_targets
            .iter()
            .all(|t| t.trusted_key.as_ref() == Some(&old))
    );
    workspace.confirm_host_change(notices[1].1).await.unwrap();
    assert!(workspace.snapshot().issue.is_none());
    assert!(workspace.confirm_host_change(notices[1].1).await.is_err());
    for t in workspace.snapshot().ssh_targets {
        assert_eq!(
            t.trusted_key.as_ref(),
            Some(if t.id == notices[1].0 {
                &server.key
            } else {
                &old
            })
        );
    }
    service.shutdown().await.unwrap();
}

#[tokio::test]
async fn concurrent_ssh_prompts_keep_the_active_target_and_queue_order() {
    let server = ssh::Server::start(Default::default()).await;
    let (mut service, app) = start(&Clipboard::new()).await;
    let workspace = app.terminal();
    let mut order = Vec::new();
    for _ in 0..5 {
        let target = ssh_target(&workspace, &server).await;
        workspace
            .replace_host_key(target, None, server.key.clone())
            .await
            .unwrap();
        let config = ssh_terminal(&workspace, target).await;
        workspace.start_terminal(config).await.unwrap();
        order.push(target);
        state(&workspace, |s| s.prompts.len() == order.len()).await;
        let prompts = workspace.snapshot().prompts;
        assert_eq!(
            prompts.iter().map(|p| p.target_id).collect::<Vec<_>>(),
            order
        );
    }
    for index in [2, 0, 0, 0, 0] {
        let id = workspace.snapshot().prompts[index].id;
        workspace.cancel_prompt(id).await.unwrap();
        order.remove(index);
        state(&workspace, |s| s.prompts.len() == order.len()).await;
        assert_eq!(
            workspace
                .snapshot()
                .prompts
                .iter()
                .map(|p| p.target_id)
                .collect::<Vec<_>>(),
            order
        );
    }
    empty(&workspace).await;
    service.shutdown().await.unwrap();
}
