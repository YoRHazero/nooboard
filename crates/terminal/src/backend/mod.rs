//! Protocol and operating-system drivers; no application configuration ownership.
pub(crate) mod files;
mod local;
mod process;
pub(crate) mod ssh;
mod tunnel;

use crate::output::{OutputBuffer, ReadyFilter};
use crate::*;
use std::{
    net::SocketAddr,
    sync::{Arc, Mutex},
};
use tokio::sync::{mpsc, oneshot};
pub(crate) type Reply<T> = oneshot::Sender<Result<T>>;
pub(crate) enum Input {
    Write(Vec<u8>, Reply<()>),
    Resize(TerminalSize, Reply<()>),
}
impl Input {
    pub fn into_reply(self) -> Reply<()> {
        match self {
            Self::Write(_, reply) | Self::Resize(_, reply) => reply,
        }
    }
}
/// What a local or SSH driver runs in its PTY.
pub(crate) enum Program {
    /// The user's interactive login shell, as a terminal tab runs it.
    Shell,
    /// A command line, run through a shell.
    Command(String),
}
pub(crate) enum DriverSpec {
    Local {
        program: Program,
    },
    Ssh {
        target: SshStartTarget,
        program: Program,
    },
    Tunnel {
        target: SshStartTarget,
        forward: TunnelForwardConfig,
    },
}
pub(crate) enum DriverEvent {
    Finished {
        id: RunId,
        result: Result<()>,
    },
    FileStarted(FileOperationRunId),
    FileFinished {
        id: FileOperationRunId,
        completion: files::FileCompletion,
    },
    ShortFinished(u64),
    Started {
        id: RunId,
        connection: Option<Arc<ssh::Connection>>,
    },
    Resolved {
        id: RunId,
        address: SocketAddr,
    },
    Ready(RunId),
    AutoInputFailed {
        id: RunId,
        error: TerminalError,
    },
    Cleaning(RunId),
    Forced(RunId),
    StopFailed {
        id: RunId,
        error: TerminalError,
    },
    FileProgress {
        id: FileOperationRunId,
        progress: FileOperationProgress,
    },
}
pub(crate) struct Context {
    pub id: RunId,
    pub options: TerminalServiceOptions,
    pub host_verifier: Arc<dyn SshHostVerifier>,
    pub events: mpsc::UnboundedSender<DriverEvent>,
    pub stop: CancellationToken,
    pub force: CancellationToken,
    pub children_drained: CancellationToken,
    pub transport: Arc<Mutex<Option<Arc<ssh::TransportControl>>>>,
    pub size: Arc<Mutex<Option<TerminalSize>>>,
    pub input: mpsc::Receiver<Input>,
    pub auto_input: mpsc::UnboundedReceiver<SecretString>,
    pub output: Option<Arc<OutputSink>>,
}
pub(crate) struct OutputSink {
    pub buffer: Arc<OutputBuffer>,
    processing: Mutex<OutputProcessing>,
    id: RunId,
    events: mpsc::UnboundedSender<DriverEvent>,
    auto_input: mpsc::UnboundedSender<SecretString>,
}
struct OutputProcessing {
    filter: Option<ReadyFilter>,
    auto_inputs: crate::auto_input::AutoInputs,
}
impl OutputSink {
    pub fn new(
        buffer: Arc<OutputBuffer>,
        command: bool,
        id: RunId,
        events: mpsc::UnboundedSender<DriverEvent>,
        auto_input: mpsc::UnboundedSender<SecretString>,
    ) -> Arc<Self> {
        Arc::new(Self {
            buffer,
            processing: Mutex::new(OutputProcessing {
                filter: command.then(ReadyFilter::default),
                auto_inputs: Default::default(),
            }),
            id,
            events,
            auto_input,
        })
    }
    pub fn push(&self, data: &[u8]) {
        // Match the original output, including lines hidden by ReadyFilter.
        let mut processing = self.processing.lock().unwrap();
        for value in processing.auto_inputs.feed(data) {
            let _ = self.auto_input.send(value);
        }
        if let Some(filter) = &mut processing.filter {
            let (bytes, ready) = filter.feed(data);
            self.buffer.push(&bytes);
            if ready {
                let _ = self.events.send(DriverEvent::Ready(self.id));
            }
        } else {
            self.buffer.push(data);
        }
    }
    pub fn finish(&self) {
        if let Some(filter) = self.processing.lock().unwrap().filter.as_mut() {
            self.buffer.push(&filter.finish());
        }
        self.buffer.close();
    }
    pub fn set_auto_inputs(&self, rules: Vec<CommandAutoInput>) {
        self.processing.lock().unwrap().auto_inputs = crate::auto_input::AutoInputs::new(rules);
    }
}
impl Context {
    async fn startup_step<T>(&self, step: impl Future<Output = Result<T>>) -> Result<T> {
        tokio::select! {
            biased;
            _ = self.stop.cancelled() => Err(TerminalError::cancelled()),
            result = step => result,
        }
    }
    pub fn event(&self, event: DriverEvent) {
        let _ = self.events.send(event);
    }
    pub fn owner(&self) -> SshConnectionOwnerRunId {
        match self.id {
            RunId::Terminal(id) => SshConnectionOwnerRunId::Terminal(id),
            RunId::Command(id) => SshConnectionOwnerRunId::Command(id),
            RunId::Tunnel(id) => SshConnectionOwnerRunId::Tunnel(id),
            RunId::FileOperation(_) => unreachable!("file operations use their parent connection"),
        }
    }
}
pub(crate) async fn run(spec: DriverSpec, context: Context) -> Result<()> {
    let output = context.output.clone();
    let transport = context.transport.clone();
    let result = match spec {
        DriverSpec::Local { program } => local::run(program, context).await,
        DriverSpec::Ssh { target, program } => ssh::run(target, program, context).await,
        DriverSpec::Tunnel { target, forward } => tunnel::run(target, forward, context).await,
    };
    let transport = transport.lock().unwrap().clone();
    if let Some(transport) = transport {
        transport.close();
        transport.ended.cancelled().await;
    }
    if let Some(output) = output {
        output.finish();
    }
    result
}
pub(crate) fn driver_error(error: impl std::fmt::Display) -> TerminalError {
    TerminalError::new(TerminalErrorKind::ProcessFailed, error.to_string())
}
