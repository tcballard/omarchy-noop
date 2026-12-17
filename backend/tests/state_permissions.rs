// Exercise the actual helper in an isolated process with a permissive umask.
use std::fs;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::process::Command;

#[test]
fn helper_secures_existing_state_before_connecting_to_bluez() {
    let root = std::env::temp_dir().join(format!("noop-helper-{}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
    let dir = root.join("noop-omarchy");
    fs::create_dir(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(dir.join("state.tmp"), b"old").unwrap();
    let output = Command::new("sh")
        .args(["-c", "umask 000; exec \"$1\" stream", "test"])
        .arg(env!("CARGO_BIN_EXE_noop-whoop"))
        .env("XDG_STATE_HOME", &root)
        .env("DBUS_SYSTEM_BUS_ADDRESS", "unix:path=/dev/null")
        .output()
        .unwrap();
    // No Bluetooth service is available. NOOP persists the error snapshot.
    assert!(!output.status.success());
    assert_eq!(fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
    for name in ["state.tmp", "state.json", "whoop.db", "stream.lock"] {
        let mode = fs::metadata(dir.join(name)).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "{name}");
    }
    assert_eq!(fs::read(dir.join("state.tmp")).unwrap(), b"old");
    let snapshot = fs::read(dir.join("state.json")).unwrap();
    let json: serde_json::Value = serde_json::from_slice(&snapshot).unwrap();
    assert_eq!(json["status"], "error");
    fs::remove_dir_all(root).unwrap();
}
