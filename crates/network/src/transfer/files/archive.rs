//! Stream one explicitly selected folder into one ordinary outgoing ZIP file.
use super::{
    check_cancelled,
    filesystem::{is_link, safe_name_with_suffix},
    prepare::{Meter, SourceFile, same_file},
};
use crate::error::{Failure as Error, InternalResult as Result};
use std::{
    fs,
    io::{self, BufWriter, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

// ZipWriter retains the central directory in memory. Bound both its entry
// count and the aggregate length of the names, even for empty input files.
const MAX_ENTRIES: usize = 100_000;
const MAX_NAME_BYTES: usize = 16 * 1024 * 1024;

pub(super) fn zip_name(path: &Path) -> Result<String> {
    Ok(safe_name_with_suffix(component(path)?, ".zip"))
}

fn component(path: &Path) -> Result<&str> {
    // A literal backslash in a Unix name can become a separator on extraction.
    path.file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.contains(['\\', ':']))
        .ok_or(Error::ArchiveName)
}

pub(super) struct Folder<'a> {
    path: &'a Path,
    before: fs::Metadata,
}
impl<'a> Folder<'a> {
    pub(super) fn open(path: &'a Path, before: fs::Metadata) -> Result<Self> {
        if !before.is_dir() || is_link(&before) {
            return Err(Error::InvalidArgument("ordinary local folder only"));
        }
        // Never traverse our own output, leases or other sends in progress.
        if std::env::temp_dir()
            .canonicalize()?
            .starts_with(path.canonicalize()?)
        {
            return Err(Error::ArchiveLocation);
        }
        Ok(Self { path, before })
    }

    pub(super) fn write_zip(
        self,
        target: &mut (impl Write + Seek),
        limit: u64,
        buffer: &mut [u8],
        cancelled: &AtomicBool,
        meter: &mut Meter<'_>,
    ) -> Result<()> {
        // Seekable ZIP headers also work for readers that process directory
        // entries sequentially without consulting the central directory first.
        let mut zip = ZipWriter::new(LimitedWriter {
            inner: BufWriter::new(target),
            position: 0,
            limit,
        });
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        let mut entries = MAX_ENTRIES;
        let mut names = MAX_NAME_BYTES;
        let mut stack = Vec::new();
        let mut next = Some((
            self.path.to_owned(),
            component(self.path)?.to_owned(),
            self.before,
        ));
        loop {
            check_cancelled(cancelled)?;
            if let Some((path, name, before)) = next.take() {
                entries = entries.checked_sub(1).ok_or(Error::TooLarge)?;
                names = names.checked_sub(name.len()).ok_or(Error::TooLarge)?;
                if is_link(&before) {
                    return Err(Error::ArchiveLink);
                }
                if before.is_dir() {
                    let dir = Directory::open(path, name, before)?;
                    zip.add_directory(&dir.name, SimpleFileOptions::default())
                        .map_err(zip_error)?;
                    stack.push(dir);
                } else {
                    if !before.is_file() {
                        return Err(Error::ArchiveEntry);
                    }
                    let source = SourceFile::open(&path, before)?;
                    zip.start_file(name, options.large_file(source.len() >= u32::MAX as u64))
                        .map_err(zip_error)?;
                    meter
                        .copy(source, buffer, cancelled, |chunk| zip.write_all(chunk))
                        .map_err(size_error)?;
                }
            }
            let Some(parent) = stack.last_mut() else {
                break;
            };
            if let Some(child) = parent.children.next() {
                let path = child?.path();
                let name = format!("{}/{}", parent.name, component(&path)?);
                let before = fs::symlink_metadata(&path)?;
                next = Some((path, name, before));
            } else {
                parent.check()?;
                stack.pop();
            }
        }
        zip.finish().map_err(zip_error)?.flush()?;
        Ok(())
    }
}

/// Limit compressed bytes, including headers and the central directory.
/// Backpatching a header must not count those bytes twice.
struct LimitedWriter<W> {
    inner: W,
    position: u64,
    limit: u64,
}
impl<W: Write> Write for LimitedWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.len() as u64 > self.limit.saturating_sub(self.position) {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        let count = self.inner.write(buf)?;
        self.position += count as u64;
        Ok(count)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}
impl<W: Seek> Seek for LimitedWriter<W> {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.position = self.inner.seek(pos)?;
        Ok(self.position)
    }
    fn stream_position(&mut self) -> io::Result<u64> {
        Ok(self.position)
    }
}

struct Directory {
    path: PathBuf,
    name: String,
    before: fs::Metadata,
    children: fs::ReadDir,
}
impl Directory {
    fn open(path: PathBuf, name: String, before: fs::Metadata) -> Result<Self> {
        let children = fs::read_dir(&path)?;
        let directory = Self {
            path,
            name,
            before,
            children,
        };
        directory.check()?;
        Ok(directory)
    }
    fn check(&self) -> Result<()> {
        let current = fs::symlink_metadata(&self.path)?;
        if is_link(&current) || !current.is_dir() || !same_file(&self.before, &current) {
            return Err(Error::SourceChanged);
        }
        Ok(())
    }
}

fn zip_error(error: zip::result::ZipError) -> Error {
    size_error(Error::Io(error.into()))
}
fn size_error(error: Error) -> Error {
    match error {
        Error::Io(e) if e.kind() == io::ErrorKind::FileTooLarge => Error::TooLarge,
        other => other,
    }
}
