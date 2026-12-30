#![cfg(any(target_os = "macos", windows))]

use std::{
    fs,
    io::{Read, Write},
    process::{Command, Stdio},
    time::Duration,
};

// Run the packaged entry point without starting a webview, requesting admin
// privileges, opening a proxy listener, or touching the user's application data.
#[test]
fn network_guard_obeys_shutdown_signal_and_exclusive_lock() {
    let dir = tempfile::tempdir().unwrap();
    let journal = dir.path().join("tun-recovery.json");
    fs::write(
        &journal,
        r#"{"device":"UnusedTestTun","id":null,"outbound_before":"","default_before":null}"#,
    )
    .unwrap();
    let lock = fs::File::create(dir.path().join("runtime.lock")).unwrap();
    for normal in [true, false] {
        lock.lock().unwrap();
        let mut guard = Command::new(env!("CARGO_BIN_EXE_mihomo-desktop"))
            .arg("--network-guard")
            .arg(dir.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut ready = [0];
        guard.stdout.take().unwrap().read_exact(&mut ready).unwrap();
        assert_eq!(ready, [1]);
        if normal {
            guard.stdin.as_mut().unwrap().write_all(&[1]).unwrap();
        }
        drop(guard.stdin.take());
        std::thread::sleep(Duration::from_millis(200));
        assert!(journal.exists());
        lock.unlock().unwrap();
        assert!(guard.wait().unwrap().success());
        assert_eq!(journal.exists(), normal);
    }
}
