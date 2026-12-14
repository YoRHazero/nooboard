use super::*;
use crate::FileSource;
use sha2::{Digest, Sha256};
use std::{fs, io::Read};
fn spec(name: &str, bytes: &[u8]) -> FileEntry {
    FileEntry {
        name: name.into(),
        bytes: bytes.len() as u64,
        sha256: Sha256::digest(bytes).into(),
    }
}
#[test]
fn oversize_batch_is_rejected_before_creating_the_receive_directory() {
    let root = tempfile::tempdir().unwrap();
    let destination = root.path().join("receive");
    let mut file = spec("file", b"");
    file.bytes = u64::MAX;
    assert!(matches!(
        IncomingBatch::create(&destination, vec![file]),
        Err(Error::TooLarge)
    ));
    assert!(!destination.exists());
}

#[test]
fn verified_batch_publishes_together_and_handles_case_collisions_and_empty_files() {
    let root = tempfile::tempdir().unwrap();
    let mut batch = IncomingBatch::create(
        root.path(),
        vec![
            spec("../../A.txt", b"abc"),
            spec("../../a.txt", b""),
            spec("CON", b"z"),
        ],
    )
    .unwrap();
    assert!(batch.complete().is_err());
    batch.write(0, 0, b"abc").unwrap();
    batch.write(2, 0, b"z").unwrap();
    let paths = batch.commit().unwrap();
    assert_eq!(fs::read(&paths[0]).unwrap(), b"abc");
    assert!(fs::read(&paths[1]).unwrap().is_empty());
    assert_ne!(
        paths[0].to_string_lossy().to_lowercase(),
        paths[1].to_string_lossy().to_lowercase()
    );
    assert!(
        paths
            .iter()
            .all(|p| p.starts_with(root.path().canonicalize().unwrap())
                && p.parent() == paths[0].parent())
    );
}
#[test]
fn checksum_failure_and_drop_leave_no_formal_files_and_existing_file_survives() {
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("a.txt"), b"original").unwrap();
    {
        let mut b = IncomingBatch::create(root.path(), vec![spec("a.txt", b"new")]).unwrap();
        assert!(b.write(0, 1, b"n").is_err());
        assert!(b.write(0, 0, b"too long").is_err());
        assert!(b.write(0, 0, b"bad").is_err());
    }
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    let mut b = IncomingBatch::create(root.path(), vec![spec("a.txt", b"new")]).unwrap();
    b.write(0, 0, b"new").unwrap();
    let paths = b.commit().unwrap();
    assert_ne!(paths[0], root.path().join("a.txt"));
    assert_eq!(fs::read(root.path().join("a.txt")).unwrap(), b"original");
}

#[test]
fn mixed_batch_preserves_order_bytes_empty_folders_and_zip_checksums() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("照片.2026");
    fs::create_dir_all(folder.join("nested/empty")).unwrap();
    let body = vec![0x42; CHUNK_BYTES + 13];
    fs::write(folder.join("nested/样本.txt"), &body).unwrap();
    fs::write(folder.join("zero"), []).unwrap();
    let loose = root.path().join("original.zip");
    fs::write(&loose, b"already zipped").unwrap();
    let empty = root.path().join("empty");
    fs::create_dir(&empty).unwrap();
    let mut samples = Vec::new();
    let batch = PreparedBatch::prepare(
        &[
            FileSource::ZipFolder(folder),
            FileSource::File(loose),
            FileSource::ZipFolder(empty),
        ],
        &AtomicBool::new(false),
        &mut |progress| samples.push(progress),
    )
    .unwrap();
    assert!(
        samples
            .windows(2)
            .all(|p| p[0].bytes <= p[1].bytes && p[0].files <= p[1].files)
    );
    assert!(samples.iter().any(|p| p.bytes == CHUNK_BYTES as u64));
    let last = samples.last().unwrap();
    assert_eq!(last.files, 3); // The zero-length file counts, directories don't.
    assert_eq!(last.bytes, (body.len() + b"already zipped".len()) as u64);
    assert_eq!(batch.files[0].name, "照片.2026.zip");
    assert_eq!(batch.files[1], spec("original.zip", b"already zipped"));
    assert_eq!(batch.files[2].name, "empty.zip");
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 3);

    // Publish using the ordinary receive path to verify the exact wire bytes.
    let destination = tempfile::tempdir().unwrap();
    let mut incoming = IncomingBatch::create(destination.path(), batch.files.clone()).unwrap();
    for i in 0..batch.files.len() {
        let mut bytes = Vec::new();
        batch.open(i).unwrap().read_to_end(&mut bytes).unwrap();
        incoming.write(i, 0, &bytes).unwrap();
    }
    let paths = incoming.commit().unwrap();
    assert_eq!(fs::read(&paths[1]).unwrap(), b"already zipped");
    let mut archive = zip::ZipArchive::new(fs::File::open(&paths[0]).unwrap()).unwrap();
    assert_eq!(archive.len(), 5);
    assert!(archive.by_name("照片.2026/").unwrap().is_dir());
    assert!(archive.by_name("照片.2026/nested/empty/").unwrap().is_dir());
    assert_eq!(archive.by_name("照片.2026/zero").unwrap().size(), 0);
    let mut member = archive.by_name("照片.2026/nested/样本.txt").unwrap();
    assert_eq!(member.compression(), zip::CompressionMethod::Deflated);
    let mut actual = Vec::new();
    member.read_to_end(&mut actual).unwrap();
    assert_eq!(actual, body);
    let mut archive = zip::ZipArchive::new(fs::File::open(&paths[2]).unwrap()).unwrap();
    assert_eq!(archive.len(), 1);
    assert!(archive.by_name("empty/").unwrap().is_dir());
    #[cfg(target_os = "macos")]
    for index in [0, 2] {
        let result = std::process::Command::new("/usr/bin/unzip")
            .arg("-t")
            .arg(&paths[index])
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
    }
}

#[test]
fn selection_types_are_enforced_and_cancelled_batches_are_not_published() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("item");
    fs::write(&path, b"plain").unwrap();
    let folder = FileSource::ZipFolder(path.clone());
    let active = AtomicBool::new(false);
    assert!(PreparedBatch::from_sources(std::slice::from_ref(&folder), &active).is_err());
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    assert!(PreparedBatch::from_sources(&[FileSource::File(path)], &active).is_err());
    assert!(matches!(
        PreparedBatch::from_sources(&[folder], &AtomicBool::new(true)),
        Err(Error::Cancelled)
    ));
}

#[cfg(unix)]
#[test]
fn archives_never_follow_links_or_encode_unsafe_components() {
    use std::os::unix::fs::symlink;
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("project");
    fs::create_dir(&folder).unwrap();
    let link = folder.join("link");
    symlink(root.path(), &link).unwrap();
    let active = AtomicBool::new(false);
    assert!(matches!(
        PreparedBatch::from_sources(&[FileSource::ZipFolder(link.clone())], &active),
        Err(Error::InvalidArgument(_))
    ));
    assert!(matches!(
        PreparedBatch::from_sources(&[FileSource::ZipFolder(folder.clone())], &active),
        Err(Error::ArchiveLink)
    ));
    fs::remove_file(link).unwrap();
    fs::write(folder.join(r"..\outside"), b"invalid").unwrap();
    assert!(matches!(
        PreparedBatch::from_sources(&[FileSource::ZipFolder(folder)], &active),
        Err(Error::ArchiveName)
    ));
}

#[test]
fn archive_budget_includes_the_central_directory_and_allows_exact_fit() {
    use std::io::Cursor;
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("folder");
    fs::create_dir(&path).unwrap();
    fs::write(path.join("data"), vec![1u8; 50_000]).unwrap();
    let write = |limit| {
        let mut out = Cursor::new(Vec::new());
        archive::Folder::open(&path, fs::symlink_metadata(&path)?)?.write_zip(
            &mut out,
            limit,
            &mut [0; 4096],
            &AtomicBool::new(false),
            &mut prepare::Meter::new(&mut |_| {}),
        )?;
        Ok::<_, Error>(out.into_inner().len() as u64)
    };
    let size = write(u64::MAX).unwrap();
    assert!(size < 50_000);
    assert_eq!(write(size).unwrap(), size);
    assert!(matches!(write(size - 1), Err(Error::TooLarge)));
}

#[test]
fn member_reads_stop_on_cancellation_or_source_changes() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("member");
    fs::write(&path, b"abc").unwrap();
    let open = || prepare::SourceFile::open(&path, fs::symlink_metadata(&path).unwrap()).unwrap();
    let cancel = AtomicBool::new(false);
    let result = open().read_chunks(&mut [0; 1], &cancel, |_| {
        cancel.store(true, Ordering::Release);
        Ok(())
    });
    assert!(matches!(result, Err(Error::Cancelled)));
    let input = open();
    fs::write(&path, b"changed").unwrap();
    let result = input.read_chunks(&mut [0; 16], &AtomicBool::new(false), |_| Ok(()));
    assert!(matches!(result, Err(Error::SourceChanged)));
}
