use super::*;
use sha2::{Digest, Sha256};
use std::fs;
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
