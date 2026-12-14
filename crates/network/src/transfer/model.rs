use crate::error::{ErrorKind, Failure, InternalResult as Result};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, path::PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(deny_unknown_fields)]
pub struct TransferId {
    pub(crate) session: String,
    pub(crate) sequence: u64,
}
impl TransferId {
    pub fn session(&self) -> &str {
        &self.session
    }
    pub fn sequence(&self) -> u64 {
        self.sequence
    }
    pub(crate) fn valid(&self) -> bool {
        self.sequence != 0
            && self.session.len() == 32
            && self
                .session
                .bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    }
}
/// Opaque identity of a peer's uninterrupted ability to receive on this connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReceiveWindow {
    pub(crate) generation: u64,
    pub(crate) epoch: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IncomingId(pub(crate) u64);
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum QueuePolicy {
    #[default]
    Append,
    /// Replace only the adjacent, unstarted text at the queue tail with this key.
    ReplaceTail(String),
}
/// Recursion is explicitly authorized per selected folder, never inferred
/// from the type of a path when a worker opens it later.
#[derive(Clone, PartialEq, Eq)]
pub enum FileSource {
    File(PathBuf),
    ZipFolder(PathBuf),
}
impl FileSource {
    pub(crate) fn path(&self) -> &std::path::Path {
        match self {
            Self::File(path) | Self::ZipFolder(path) => path,
        }
    }
    pub fn name(&self) -> String {
        let name = self
            .path()
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();
        match self {
            Self::File(_) => name.into_owned(),
            Self::ZipFolder(_) => format!("{name}.zip"),
        }
    }
}
pub enum OutgoingContent {
    Text(String),
    Image(Vec<u8>),
    /// Ordinary files only, including paths read from the clipboard.
    Files(Vec<PathBuf>),
    Selection(Vec<FileSource>),
}
impl std::fmt::Debug for OutgoingContent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Text(v) => f.debug_tuple("TextBytes").field(&v.len()).finish(),
            Self::Image(v) => f.debug_tuple("ImageBytes").field(&v.len()).finish(),
            Self::Files(v) => f.debug_tuple("FileCount").field(&v.len()).finish(),
            Self::Selection(v) => f.debug_tuple("FileCount").field(&v.len()).finish(),
        }
    }
}
#[derive(Debug)]
pub struct SendRequest {
    pub targets: Vec<String>,
    pub content: OutgoingContent,
    pub queue: QueuePolicy,
}
impl SendRequest {
    pub fn text(targets: Vec<String>, text: impl Into<String>) -> Self {
        Self {
            targets,
            content: OutgoingContent::Text(text.into()),
            queue: QueuePolicy::Append,
        }
    }
    pub(crate) fn validate(&self) -> Result<()> {
        let mut peers = HashSet::new();
        if self.targets.is_empty()
            || self.targets.len() > 64
            || self.targets.iter().any(|id| {
                id.len() != 64
                    || !id
                        .bytes()
                        .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
                    || !peers.insert(id)
            })
        {
            return Err(Failure::InvalidArgument("targets"));
        }
        if let QueuePolicy::ReplaceTail(key) = &self.queue
            && (key.is_empty()
                || key.len() > 256
                || key.contains('\0')
                || !matches!(self.content, OutgoingContent::Text(_)))
        {
            return Err(Failure::InvalidArgument("queue policy"));
        }
        match &self.content {
            OutgoingContent::Text(text) if text.len() > MAX_TEXT_BYTES || text.contains('\0') => {
                Err(Failure::InvalidArgument("text"))
            }
            OutgoingContent::Image(bytes)
                if bytes.len() as u64 > MAX_IMAGE_BYTES
                    || !bytes.starts_with(b"\x89PNG\r\n\x1a\n") =>
            {
                Err(Failure::InvalidArgument("PNG image"))
            }
            OutgoingContent::Files(paths)
                if paths.is_empty()
                    || paths.len() > MAX_FILES
                    || paths.iter().any(|p| p.as_os_str().is_empty()) =>
            {
                Err(Failure::InvalidArgument("files"))
            }
            OutgoingContent::Selection(items)
                if items.is_empty()
                    || items.len() > MAX_FILES
                    || items.iter().any(|item| item.path().file_name().is_none()) =>
            {
                Err(Failure::InvalidArgument("selection"))
            }
            _ => Ok(()),
        }
    }
}
#[derive(Debug)]
pub enum ReceiveDecision {
    Reject,
    Accept { directory: Option<PathBuf> },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApplicationOutcome {
    Applied,
    Saved,
    Rejected,
    Failed,
}
pub enum ReceivedContent {
    Text(String),
    Image(Vec<u8>),
    Files(Vec<PathBuf>),
}
impl std::fmt::Debug for ReceivedContent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Text(v) => f.debug_tuple("TextBytes").field(&v.len()).finish(),
            Self::Image(v) => f.debug_tuple("ImageBytes").field(&v.len()).finish(),
            Self::Files(v) => f.debug_tuple("FileCount").field(&v.len()).finish(),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferStage {
    Preparing,
    Queued,
    Sending,
    WaitingForAcceptance,
    Receiving,
    WaitingForApplication,
    AwaitingReceipt,
    Cancelling,
    Applied,
    Saved,
    Rejected,
    Cancelled,
    Superseded,
    Unconfirmed,
    Failed,
}
impl TransferStage {
    pub(super) fn interrupted(self) -> Self {
        match self {
            Self::Preparing | Self::Queued | Self::WaitingForAcceptance => Self::Cancelled,
            _ => Self::Unconfirmed,
        }
    }
    pub(super) fn after_application(outcome: Option<ApplicationOutcome>, saved: bool) -> Self {
        match outcome {
            Some(ApplicationOutcome::Applied) => Self::Applied,
            _ if saved => Self::Saved,
            Some(ApplicationOutcome::Rejected) => Self::Rejected,
            Some(ApplicationOutcome::Failed) => Self::Failed,
            _ => Self::Unconfirmed,
        }
    }
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Applied
                | Self::Saved
                | Self::Rejected
                | Self::Cancelled
                | Self::Superseded
                | Self::Unconfirmed
                | Self::Failed
        )
    }
}
/// Single pass over a shared selection, before the size on the wire is known.
/// Counts source files (including loose files) and uncompressed bytes read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PackingProgress {
    pub files: u64,
    pub bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferStatus {
    pub id: TransferId,
    pub peer: String,
    pub incoming: bool,
    pub stage: TransferStage,
    pub packing: Option<PackingProgress>,
    pub completed_bytes: u64,
    pub total_bytes: u64,
    pub error: Option<ErrorKind>,
    pub saved_paths: Vec<PathBuf>,
}

pub(super) const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024 * 1024;
pub(super) const MAX_BATCH_BYTES: u64 = 8 * 1024 * 1024 * 1024;
pub(super) const MAX_FILES: usize = 256;
pub(super) const MAX_IMAGE_BYTES: u64 = 64 * 1024 * 1024;
pub const MAX_TEXT_BYTES: usize = 1024 * 1024;
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum ContentKind {
    Image,
    Files,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct FileEntry {
    pub name: String,
    pub bytes: u64,
    pub sha256: [u8; 32],
}

pub(super) fn valid_file_sizes(files: &[FileEntry]) -> bool {
    (1..=MAX_FILES).contains(&files.len())
        && files.iter().all(|file| file.bytes <= MAX_FILE_BYTES)
        && files
            .iter()
            .try_fold(0u64, |sum, file| sum.checked_add(file.bytes))
            .is_some_and(|sum| sum <= MAX_BATCH_BYTES)
}
