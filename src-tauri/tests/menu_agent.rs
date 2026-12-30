#![cfg(target_os = "macos")]

use std::{
    io::{BufRead, BufReader},
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

#[test]
#[ignore = "creates a temporary menu bar item in a logged-in macOS session"]
fn menu_agent_exits_on_parent_pipe_close() {
    let mut agent = Command::new(env!("CARGO_BIN_EXE_mihomo-desktop"))
        .arg("--menu-agent")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let output = BufReader::new(agent.stdout.take().unwrap());
    let (ready, started) = mpsc::channel();
    thread::spawn(move || {
        for line in output.lines().map_while(Result::ok) {
            if line == "menu-ready" {
                let _ = ready.send(());
            }
        }
    });
    let initialized = started.recv_timeout(Duration::from_secs(8)).is_ok();
    // No exit request. Losing the parent must be sufficient on its own.
    drop(agent.stdin.take());
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        if let Some(status) = agent.try_wait().unwrap() {
            assert!(
                initialized && status.success(),
                "menu agent failed to start or exit: {status}"
            );
            return;
        }
        thread::sleep(Duration::from_millis(25));
    }
    let _ = agent.kill();
    let _ = agent.wait();
    panic!("menu agent stayed alive after parent disappeared");
}
