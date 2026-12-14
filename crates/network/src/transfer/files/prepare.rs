//! Snapshot sources once so every target reads the same bytes.
use super::filesystem::{is_link, open_source, safe_name, staging};
use super::{CHUNK_BYTES, FileEntry, archive, check_cancelled};
use crate::error::{Failure as Error, InternalResult as Result};
use crate::transfer::model::{
    FileSource, MAX_BATCH_BYTES, MAX_FILE_BYTES, MAX_FILES, PackingProgress,
};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read, Seek, Write},
    path::Path,
    sync::atomic::AtomicBool,
};
use tempfile::TempDir;
pub struct PreparedBatch {
    directory: TempDir,
    _lease: File,
    pub files: Vec<FileEntry>,
}
impl PreparedBatch {
    pub fn open(&self, index: usize) -> Result<File> {
        if index >= self.files.len() {
            return Err(Error::InvalidArgument("file index"));
        }
        Ok(File::open(self.directory.path().join(index.to_string()))?)
    }
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|f| f.bytes).sum()
    }
    pub fn from_bytes(name: &str, bytes: &[u8]) -> Result<Self> {
        if bytes.len() as u64 > MAX_FILE_BYTES {
            return Err(Error::TooLarge);
        }
        let (directory, lease) = staging(&std::env::temp_dir(), "nooboard-send-")?;
        let mut file = File::create(directory.path().join("0"))?;
        file.write_all(bytes)?;
        Ok(Self {
            directory,
            _lease: lease,
            files: vec![FileEntry {
                name: safe_name(name),
                bytes: bytes.len() as u64,
                sha256: Sha256::digest(bytes).into(),
            }],
        })
    }
    /// Pin ordinary files before starting any potentially expensive compression.
    /// All destinations share the finished batch, including generated archives.
    pub fn from_sources(sources: &[FileSource], cancelled: &AtomicBool) -> Result<Self> {
        Self::prepare(sources, cancelled, &mut |_| {})
    }

    pub fn prepare(
        sources: &[FileSource],
        cancelled: &AtomicBool,
        report: &mut dyn FnMut(PackingProgress),
    ) -> Result<Self> {
        let mut meter = Meter::new(report);
        if sources.is_empty() || sources.len() > MAX_FILES {
            return Err(Error::TooLarge);
        }
        let mut inputs = Vec::with_capacity(sources.len());
        let mut remaining = MAX_BATCH_BYTES;
        for source in sources {
            check_cancelled(cancelled)?;
            let path = source.path();
            let before = fs::symlink_metadata(path)?;
            let input = match source {
                FileSource::File(_) => {
                    let file = SourceFile::open(path, before)?;
                    if file.len() > MAX_FILE_BYTES {
                        return Err(Error::TooLarge);
                    }
                    remaining = remaining.checked_sub(file.len()).ok_or(Error::TooLarge)?;
                    Input::File(file)
                }
                FileSource::ZipFolder(_) => Input::Folder(archive::Folder::open(path, before)?),
            };
            inputs.push(input);
        }
        let (directory, lease) = staging(&std::env::temp_dir(), "nooboard-send-")?;
        let mut files = Vec::with_capacity(inputs.len());
        let mut buffer = vec![0; CHUNK_BYTES];
        for (index, (source, input)) in sources.iter().zip(inputs).enumerate() {
            check_cancelled(cancelled)?;
            let mut file = File::options()
                .read(true)
                .write(true)
                .create_new(true)
                .open(directory.path().join(index.to_string()))?;
            let mut digest = Sha256::new();
            let (name, bytes) = match input {
                Input::File(input) => {
                    let size = input.len();
                    meter.copy(input, &mut buffer, cancelled, |chunk| {
                        file.write_all(chunk)?;
                        digest.update(chunk);
                        Ok(())
                    })?;
                    (safe_name(&source.name()), size)
                }
                Input::Folder(folder) => {
                    folder.write_zip(
                        &mut file,
                        remaining.min(MAX_FILE_BYTES),
                        &mut buffer,
                        cancelled,
                        &mut meter,
                    )?;
                    // ZIP updates local headers as each member closes. Hash only
                    // the final staged bytes, never a second read of the sources.
                    let size = file.metadata()?.len();
                    remaining = remaining.checked_sub(size).ok_or(Error::TooLarge)?;
                    file.rewind()?;
                    read_chunks(&mut file, size, &mut buffer, cancelled, |chunk| {
                        digest.update(chunk);
                        Ok(())
                    })?;
                    (archive::zip_name(source.path())?, size)
                }
            };
            files.push(FileEntry {
                name,
                bytes,
                sha256: digest.finalize().into(),
            });
        }
        Ok(Self {
            directory,
            _lease: lease,
            files,
        })
    }
}

/// Count each source once. Hashing the finished ZIP does not advance this meter.
pub(super) struct Meter<'a> {
    progress: PackingProgress,
    report: &'a mut dyn FnMut(PackingProgress),
}
impl<'a> Meter<'a> {
    pub(super) fn new(report: &'a mut dyn FnMut(PackingProgress)) -> Self {
        Self {
            progress: PackingProgress::default(),
            report,
        }
    }
    pub(super) fn copy(
        &mut self,
        source: SourceFile<'_>,
        buffer: &mut [u8],
        cancelled: &AtomicBool,
        mut consume: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> Result<()> {
        source.read_chunks(buffer, cancelled, |chunk| {
            consume(chunk)?;
            self.progress.bytes += chunk.len() as u64;
            (self.report)(self.progress);
            Ok(())
        })?;
        self.progress.files += 1;
        (self.report)(self.progress);
        Ok(())
    }
}

enum Input<'a> {
    File(SourceFile<'a>),
    Folder(archive::Folder<'a>),
}

/// The same checks apply to loose files and individual ZIP members.
pub(super) struct SourceFile<'a> {
    path: &'a Path,
    file: File,
    before: fs::Metadata,
}
impl<'a> SourceFile<'a> {
    pub(super) fn open(path: &'a Path, before: fs::Metadata) -> Result<Self> {
        if !before.is_file() || is_link(&before) {
            return Err(Error::InvalidArgument("ordinary local files only"));
        }
        let file = open_source(path)?;
        let opened = file.metadata()?;
        if !opened.is_file() || is_link(&opened) || !same_file(&before, &opened) {
            return Err(Error::SourceChanged);
        }
        Ok(Self { path, file, before })
    }
    pub(super) fn len(&self) -> u64 {
        self.before.len()
    }
    pub(super) fn read_chunks(
        mut self,
        buffer: &mut [u8],
        cancelled: &AtomicBool,
        consume: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> Result<()> {
        read_chunks(
            &mut self.file,
            self.before.len(),
            buffer,
            cancelled,
            consume,
        )?;
        let current = fs::symlink_metadata(self.path)?;
        if !same_file(&self.before, &self.file.metadata()?)
            || !same_file(&self.before, &current)
            || is_link(&current)
        {
            return Err(Error::SourceChanged);
        }
        Ok(())
    }
}

fn read_chunks(
    file: &mut File,
    mut remaining: u64,
    buffer: &mut [u8],
    cancelled: &AtomicBool,
    mut consume: impl FnMut(&[u8]) -> io::Result<()>,
) -> Result<()> {
    loop {
        check_cancelled(cancelled)?;
        let count = file.read(buffer)?;
        if count == 0 {
            return if remaining == 0 {
                Ok(())
            } else {
                Err(Error::SourceChanged)
            };
        }
        remaining = remaining
            .checked_sub(count as u64)
            .ok_or(Error::SourceChanged)?;
        consume(&buffer[..count])?;
    }
}

pub(super) fn same_file(a: &fs::Metadata, b: &fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if a.dev() != b.dev() || a.ino() != b.ino() {
            return false;
        }
    }
    a.len() == b.len() && a.modified().ok() == b.modified().ok()
}
