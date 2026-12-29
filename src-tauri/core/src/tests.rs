use super::*;
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    thread,
    time::Duration,
};

#[test]
fn rejects_occupied_port_without_spawning() {
    let busy = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = busy.local_addr().unwrap().port();
    assert!(
        Kernel::launch(Path::new("unused"), port, Path::new("."))
            .err()
            .unwrap()
            .contains("占用")
    );
}

#[test]
#[ignore = "set MIHOMO_BIN to the prepared binary"]
fn real_kernel() {
    let path = std::env::var("MIHOMO_BIN").unwrap();
    let binary = Path::new(&path);
    let mut runtime = Runtime::default();
    let initial = runtime.start(binary, 0).unwrap();
    let port = runtime.kernel.as_ref().unwrap().port;
    let mut run = |action| runtime.run(binary, action).unwrap();
    assert_eq!(initial["mode"], "rule");
    assert_eq!(initial["rules"][3]["proxy"], "PROXY");
    assert_eq!(
        run(Action::Mode {
            mode: "global".into()
        })["mode"],
        "global"
    );
    let http = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = http.local_addr().unwrap();
    let provider = thread::spawn(move || {
        let (mut stream, _) = http.accept().unwrap();
        let mut buf = [0; 4096];
        stream.read(&mut buf).unwrap();
        let data = "proxies:\n  - { name: one, type: http, server: 127.0.0.1, port: 3128 }\n  - { name: two, type: socks5, server: 127.0.0.1, port: 3129 }\n";
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{data}",
            data.len()
        )
        .unwrap();
    });
    let profile = Profile {
        id: 1,
        name: "local".into(),
        url: format!("http://{addr}/private-key"),
        cache: String::new(),
        selected: None,
    };
    let state = run(Action::Configure {
        profiles: vec![profile],
        active: Some(1),
    });
    provider.join().unwrap();
    assert_eq!(state["profiles"][0]["nodes"][1]["name"], "two");
    run(Action::Mode {
        mode: "direct".into(),
    });
    let state = run(Action::Select { name: "two".into() });
    assert_eq!(state["mode"], "rule");
    assert_eq!(state["selected"], "two");

    // The test subscription server is now gone. A new bad URL must not replace the last good one.
    let bad = Profile {
        id: 2,
        name: "bad".into(),
        url: format!("http://{addr}/bad-key"),
        cache: String::new(),
        selected: None,
    };
    assert!(
        runtime
            .run(
                binary,
                Action::Configure {
                    profiles: vec![bad],
                    active: Some(2)
                }
            )
            .is_err()
    );
    let mut run = |action| runtime.run(binary, action).unwrap();
    assert_eq!(run(Action::Start)["selected"], "two");

    let target = TcpListener::bind("127.0.0.1:0").unwrap();
    let server = target.local_addr().unwrap();
    let mut client = TcpStream::connect(("127.0.0.1", port)).unwrap();
    client
        .set_read_timeout(Some(Duration::from_secs(4)))
        .unwrap();
    write!(
        client,
        "CONNECT {server} HTTP/1.1\r\nHost: {server}\r\n\r\n"
    )
    .unwrap();
    let mut buf = [0; 4096];
    let len = client.read(&mut buf).unwrap();
    assert!(String::from_utf8_lossy(&buf[..len]).contains("200"));
    client.write_all(b"hello").unwrap();
    target.set_nonblocking(true).unwrap();
    let mut peer = (0..100)
        .find_map(|_| {
            thread::sleep(Duration::from_millis(20));
            target.accept().ok()
        })
        .unwrap()
        .0;
    peer.set_read_timeout(Some(Duration::from_secs(4))).unwrap();
    peer.read_exact(&mut buf[..5]).unwrap();
    assert_eq!(&buf[..5], b"hello");
    let snapshot = run(Action::Poll);
    assert!(!snapshot["logs"].to_string().contains("private-key"));
    let conn = &snapshot["traffic"]["connections"][0];
    let id = conn["id"].as_str().unwrap().to_string();
    run(Action::Disconnect { ids: vec![id] });
    thread::sleep(Duration::from_millis(150));
    assert!(
        run(Action::Poll)["traffic"]["connections"]
            .as_array()
            .is_none_or(Vec::is_empty)
    );
    run(Action::Stop);
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
    let restarted = runtime.start(binary, 0).unwrap();
    assert_eq!(restarted["selected"], "two");
    let dir = runtime.home.as_ref().unwrap().path().to_owned();
    drop(runtime);
    assert!(!dir.exists());
}
