//! Owner-only storage for the Linux helper. Never chmod the XDG parent.
use std::fs::{self, File, Permissions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;

fn restrict(file: &File, mode: u32) -> io::Result<()> {
    let meta = file.metadata()?;
    let expected = match mode {
        0o700 => meta.is_dir(),
        0o600 => meta.is_file() && meta.nlink() <= 1,
        _ => false,
    };
    // SAFETY: geteuid takes no pointers and has no preconditions.
    let owner = unsafe { libc::geteuid() };
    if !expected || meta.uid() != owner {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "unexpected owner or file type in NOOP state",
        ));
    }
    if meta.mode() & 0o7777 != mode {
        file.set_permissions(Permissions::from_mode(mode))?;
    }
    Ok(())
}

/// Secure the directory first, then migrate files from pre-privacy releases.
/// Use descriptors so we never chmod a symlink target or a shared hard link.
pub fn prepare(dir: &Path) -> io::Result<()> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;
    let directory = File::options()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(dir)?;
    restrict(&directory, 0o700)?;

    for name in [
        "whoop.db",
        "whoop.db-wal",
        "whoop.db-shm",
        "whoop.db-journal",
        "state.json",
        "state.tmp",
        "stream.lock",
        "double_tap_action.txt",
        "low_power.enabled",
        "popup.open",
    ] {
        match File::options()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(dir.join(name))
        {
            Ok(file) => restrict(&file, 0o600)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// SQLite's Unix VFS derives journal, WAL and SHM modes from the database.
/// Set its mode before opening SQLite, without truncating existing history.
pub fn prepare_database(path: &Path) -> io::Result<()> {
    let file = File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    restrict(&file, 0o600)
}

fn nonce() -> io::Result<u128> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| io::Error::other("no randomness for state file"))?;
    Ok(u128::from_ne_bytes(bytes))
}

pub fn replace(path: &Path, data: &[u8]) -> io::Result<()> {
    let staging = path.with_file_name(format!(".state-{:032x}.tmp", nonce()?));
    let mut file = File::options()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&staging)?;
    // Clean up only a file we created. Keep the previous snapshot on failure.
    let result = file
        .write_all(data)
        .and_then(|()| fs::rename(&staging, path));
    if result.is_err() {
        let _ = fs::remove_file(staging);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{SampleRow, WhoopStore};
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!("noop-{:032x}", nonce().unwrap()));
            fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
            Self(root)
        }

        fn dir(&self) -> PathBuf {
            self.0.join("noop-omarchy")
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).unwrap().mode() & 0o7777
    }

    #[test]
    fn live_database_and_sidecars_are_private_and_history_survives_upgrade() {
        let fixture = Fixture::new();
        let dir = fixture.dir();
        prepare(&dir).unwrap();
        assert_eq!(mode(&dir), 0o700);
        let db = dir.join("whoop.db");
        let mut store = WhoopStore::open(&db).unwrap();
        store
            .insert_samples(&[SampleRow {
                unix: 1,
                hr: 70,
                rr_json: "[]".into(),
                skin_contact: 1,
                source: "live",
            }])
            .unwrap();
        for name in ["whoop.db", "whoop.db-shm", "whoop.db-wal"] {
            assert_eq!(mode(&dir.join(name)), 0o600, "{name}");
        }
        drop(store);
        fs::set_permissions(&dir, Permissions::from_mode(0o755)).unwrap();
        fs::set_permissions(&db, Permissions::from_mode(0o644)).unwrap();
        prepare(&dir).unwrap();
        assert_eq!(mode(&dir), 0o700);
        assert_eq!(mode(&db), 0o600);
        assert_eq!(WhoopStore::open(&db).unwrap().total_samples(), 1);
    }

    #[test]
    fn upgrade_restricts_legacy_files_without_truncating_them() {
        let fixture = Fixture::new();
        let dir = fixture.dir();
        fs::create_dir(&dir).unwrap();
        let names = [
            "state.json",
            "state.tmp",
            "whoop.db-wal",
            "whoop.db-shm",
            "whoop.db-journal",
        ];
        for name in names {
            let path = dir.join(name);
            fs::write(&path, b"legacy").unwrap();
            fs::set_permissions(path, Permissions::from_mode(0o666)).unwrap();
        }
        prepare(&dir).unwrap();
        prepare(&dir).unwrap();
        for name in names {
            let path = dir.join(name);
            assert_eq!(mode(&path), 0o600);
            assert_eq!(fs::read(path).unwrap(), b"legacy");
        }
        replace(&dir.join("state.json"), b"new").unwrap();
        assert_eq!(mode(&dir.join("state.json")), 0o600);
        assert_eq!(fs::read(dir.join("state.json")).unwrap(), b"new");
        assert_eq!(fs::read(dir.join("state.tmp")).unwrap(), b"legacy");
    }

    #[test]
    fn concurrent_writers_publish_whole_snapshots_and_clean_up_on_error() {
        let fixture = Fixture::new();
        let dir = fixture.dir();
        prepare(&dir).unwrap();
        let path = dir.join("state.json");
        std::thread::scope(|scope| {
            for byte in 1..=8u8 {
                let dest = &path;
                scope.spawn(move || replace(dest, &[byte; 8192]).unwrap());
            }
        });
        let data = fs::read(&path).unwrap();
        assert_eq!(data.len(), 8192);
        assert!(data.iter().all(|b| *b == data[0]));
        assert_eq!(mode(&path), 0o600);
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        assert!(replace(&path, b"cannot replace a directory").is_err());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    }

    #[test]
    fn reject_links_without_changing_their_targets() {
        let fixture = Fixture::new();
        let dir = fixture.dir();
        let target = fixture.0.join("other");
        fs::write(&target, b"unrelated").unwrap();
        fs::set_permissions(&target, Permissions::from_mode(0o644)).unwrap();
        prepare(&dir).unwrap();
        let db = dir.join("whoop.db");
        symlink(&target, &db).unwrap();
        assert!(prepare(&dir).is_err());
        assert!(prepare_database(&db).is_err());
        fs::remove_file(&db).unwrap();
        fs::hard_link(&target, &db).unwrap();
        assert!(prepare(&dir).is_err());
        assert_eq!(mode(&target), 0o644);
        assert_eq!(fs::read(target).unwrap(), b"unrelated");
    }
}
