use super::*;
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream, UdpSocket},
    sync::Mutex,
    thread,
    time::Duration,
};

pub(crate) fn free_port() -> u16 {
    // Several kernels run in parallel and some tests reuse a port after
    // restarting. A TCP-only allocation can also collide with an existing UDP socket.
    static ASSIGNED: Mutex<Vec<u16>> = Mutex::new(Vec::new());
    let mut assigned = ASSIGNED.lock().unwrap();
    for _ in 0..100 {
        let tcp = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr = tcp.local_addr().unwrap();
        if !assigned.contains(&addr.port()) && UdpSocket::bind(addr).is_ok() {
            assigned.push(addr.port());
            return addr.port();
        }
    }
    panic!("no available test port");
}

#[test]
fn udp_conflicts_only_block_listeners_that_use_udp() {
    // Hold the UDP allocation continuously while testing TCP-only listeners.
    let _busy = UdpSocket::bind("127.0.0.1:0").unwrap();
    let port = _busy.local_addr().unwrap().port();
    let mut settings = Preferences {
        mixed_port: port,
        ..Default::default()
    };
    assert!(settings.check_ports(None).is_err());
    settings.mixed_port = free_port();
    settings.socks_port = port;
    assert!(settings.check_ports(None).is_err());
    settings.socks_port = 0;
    settings.http_port = port;
    settings.check_ports(None).unwrap();
}

#[test]
fn rejects_occupied_port_without_spawning() {
    let busy = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = busy.local_addr().unwrap().port();
    assert!(
        Kernel::launch(
            Path::new("unused"),
            Preferences {
                mixed_port: port,
                ..Default::default()
            },
            Path::new(".")
        )
        .err()
        .unwrap()
        .contains("in use")
    );
}

#[test]
#[ignore = "set MIHOMO_BIN to the prepared binary"]
fn real_kernel() {
    let path = std::env::var("MIHOMO_BIN").unwrap();
    let binary = Path::new(&path);
    let dir = tempfile::tempdir().unwrap();
    let mut runtime = Runtime::open(dir.path()).unwrap();
    let port = free_port();
    runtime.sources.settings.mixed_port = port;
    let stopped = runtime.run(binary, Action::Snapshot).unwrap();
    assert_eq!(stopped["status"]["running"], false);
    assert!(runtime.kernel.is_none());
    let initial = runtime.start(binary).unwrap();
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
        assert!(stream.read(&mut buf).unwrap() > 0);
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
        ..Default::default()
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
        ..Default::default()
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
    // Accepted sockets may inherit O_NONBLOCK on macOS.
    peer.set_nonblocking(false).unwrap();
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
    let restarted = runtime.start(binary).unwrap();
    assert_eq!(restarted["selected"], "two");
    runtime
        .run(
            binary,
            Action::Mode {
                mode: "global".into(),
            },
        )
        .unwrap();
    let cache = runtime
        .storage
        .home
        .join(format!("{}.yaml", runtime.sources.profiles[0].cache));
    drop(runtime);
    assert!(cache.exists());
    let mut reopened = Runtime::open(dir.path()).unwrap();
    let restored = reopened.start(binary).unwrap();
    assert_eq!(restored["mode"], "global");
    assert_eq!(restored["selected"], "two");
    assert_eq!(restored["active"], 1);
    assert_eq!(restored["profiles"][0]["name"], "local");

    // Make atomic replacement fail and verify the live kernel is rolled back.
    let file = dir.path().join("subscriptions.json");
    let saved = dir.path().join("saved.json");
    std::fs::rename(&file, &saved).unwrap();
    std::fs::create_dir(&file).unwrap();
    assert!(
        reopened
            .run(
                binary,
                Action::Mode {
                    mode: "direct".into()
                }
            )
            .is_err()
    );
    assert_eq!(
        reopened.run(binary, Action::Start).unwrap()["mode"],
        "global"
    );
    std::fs::remove_dir(&file).unwrap();
    std::fs::rename(saved, file).unwrap();

    reopened
        .run(
            binary,
            Action::Configure {
                profiles: vec![],
                active: None,
            },
        )
        .unwrap();
    assert!(!cache.exists());
    drop(reopened);
    assert!(
        Runtime::open(dir.path())
            .unwrap()
            .sources
            .profiles
            .is_empty()
    );
}

#[test]
fn validates_saved_data_and_keeps_corrupt_files() {
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("subscriptions.json");
    for data in [
        "{".to_owned(),
        json!({"profiles":[{"id":1,"name":"x","url":"https://example.org","cache":"../bad"}],"active":1}).to_string(),
        json!({"profiles":[],"active":99}).to_string(),
        json!({"profiles":[],"active":null,"mode":"bad"}).to_string(),
    ] {
        std::fs::write(&settings, &data).unwrap();
        assert!(Runtime::open(dir.path()).is_err());
        assert_eq!(std::fs::read_to_string(&settings).unwrap(), data);
    }
}

#[test]
fn offline_recovery_and_exclusive_access() {
    let dir = tempfile::tempdir().unwrap();
    let mut runtime = Runtime::open(dir.path()).unwrap();
    assert!(Runtime::open(dir.path()).is_err());
    let binary = Path::new("unused");
    assert!(
        runtime
            .run(binary, Action::SystemProxy { enabled: true })
            .is_err()
    );
    assert!(!runtime.storage.backup.exists());
    let profile: Profile = serde_json::from_value(json!({
        "id":1,"name":"local","url":"https://example.org","cache":"../ignored","selected":"ignored"
    }))
    .unwrap();
    let saved = runtime
        .sources
        .configured(vec![profile.clone()], Some(1))
        .unwrap();
    assert!(valid_cache(&saved.profiles[0].cache));
    assert_eq!(saved.profiles[0].selected, None);
    runtime.storage.save(&saved).unwrap();
    drop(runtime);

    let mut runtime = Runtime::open(dir.path()).unwrap();
    let mut renamed = profile;
    renamed.name = "renamed".into();
    let state = runtime
        .run(
            binary,
            Action::Configure {
                profiles: vec![renamed],
                active: Some(1),
            },
        )
        .unwrap();
    assert_eq!(state["status"]["profiles"][0]["name"], "renamed");
    assert_eq!(runtime.sources.profiles[0].cache, saved.profiles[0].cache);
    runtime
        .run(
            binary,
            Action::Configure {
                profiles: vec![],
                active: None,
            },
        )
        .unwrap();
    assert!(runtime.storage.load().unwrap().profiles.is_empty());
}

#[test]
fn settings_are_validated_and_old_files_use_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("subscriptions.json");
    std::fs::write(&file, r#"{"mode":"global","active":null,"profiles":[]}"#).unwrap();
    let mut runtime = Runtime::open(dir.path()).unwrap();
    let initial = runtime.run(Path::new("unused"), Action::Status).unwrap();
    assert_eq!(
        initial["settings"],
        json!({
            "mixedPort":7890,"httpPort":0,"socksPort":0,"ipv6":true,"logLevel":"info"
        })
    );
    for (key, value) in [
        ("mixedPort", json!(0)),
        ("socksPort", json!(7890)),
        ("httpPort", json!(65536)),
        ("mixedPort", json!(-1)),
        ("ipv6", json!(1)),
        ("logLevel", json!("invalid")),
    ] {
        let mut settings = initial["settings"].clone();
        settings[key] = value;
        if let Ok(action) = serde_json::from_value(json!({"kind":"settings","settings":settings})) {
            assert!(runtime.run(Path::new("unused"), action).is_err());
        }
    }
    assert_eq!(
        runtime.storage.load().unwrap().settings,
        Preferences::default()
    );
}

#[test]
#[ignore = "set MIHOMO_BIN to the prepared binary"]
fn settings_apply_reload_rollback_and_restart() {
    let path = std::env::var("MIHOMO_BIN").unwrap();
    let binary = Path::new(&path);
    let dir = tempfile::tempdir().unwrap();
    let mut runtime = Runtime::open(dir.path()).unwrap();
    let first = Preferences {
        mixed_port: free_port(),
        ..Default::default()
    };
    let status = runtime
        .run(binary, Action::Settings { settings: first })
        .unwrap();
    assert_eq!(status["status"]["running"], false);
    assert_eq!(
        runtime.run(binary, Action::Start).unwrap()["port"],
        first.mixed_port
    );
    let next = Preferences {
        mixed_port: free_port(),
        http_port: free_port(),
        socks_port: free_port(),
        ipv6: false,
        log_level: LogLevel::Warning,
    };
    runtime
        .run(binary, Action::Settings { settings: next })
        .unwrap();
    next.verify(runtime.kernel.as_ref().unwrap()).unwrap();
    assert!(TcpStream::connect(("127.0.0.1", first.mixed_port)).is_err());

    let busy = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let conflict = Preferences {
        mixed_port: busy.local_addr().unwrap().port(),
        ..next
    };
    assert!(
        runtime
            .run(binary, Action::Settings { settings: conflict })
            .unwrap_err()
            .contains("in use")
    );
    assert_eq!(runtime.storage.load().unwrap().settings, next);
    next.verify(runtime.kernel.as_ref().unwrap()).unwrap();

    let swapped = Preferences {
        mixed_port: next.http_port,
        http_port: next.mixed_port,
        socks_port: 0,
        log_level: LogLevel::Silent,
        ..next
    };
    runtime
        .run(binary, Action::Settings { settings: swapped })
        .unwrap();
    assert!(TcpStream::connect(("127.0.0.1", next.socks_port)).is_err());
    runtime
        .run(
            binary,
            Action::Configure {
                profiles: vec![],
                active: None,
            },
        )
        .unwrap();
    swapped.verify(runtime.kernel.as_ref().unwrap()).unwrap();

    let file = dir.path().join("subscriptions.json");
    let saved = dir.path().join("saved.json");
    std::fs::rename(&file, &saved).unwrap();
    std::fs::create_dir(&file).unwrap();
    assert!(
        runtime
            .run(binary, Action::Settings { settings: first })
            .is_err()
    );
    swapped.verify(runtime.kernel.as_ref().unwrap()).unwrap();
    std::fs::remove_dir(&file).unwrap();
    std::fs::rename(saved, file).unwrap();
    drop(runtime);
    let mut reopened = Runtime::open(dir.path()).unwrap();
    let state = reopened.run(binary, Action::Start).unwrap();
    assert_eq!(state["status"]["settings"], json!(swapped));
    swapped.verify(reopened.kernel.as_ref().unwrap()).unwrap();
}

#[test]
#[ignore = "set MIHOMO_BIN to the prepared binary"]
fn controller_api() {
    let path = std::env::var("MIHOMO_BIN").unwrap();
    let binary = Path::new(&path);
    let dir = tempfile::tempdir().unwrap();
    let mut r = Runtime::open(dir.path()).unwrap();
    r.sources.settings.mixed_port = free_port();
    r.sources.settings.log_level = LogLevel::Debug;
    r.start(binary).unwrap();
    api::check_maintenance(r.kernel.as_ref().unwrap());
    for report in [api::Report::Heap, api::Report::Allocs] {
        let file = r
            .prepare(Api::Export { report })
            .unwrap()
            .execute(Some(dir.path()))
            .unwrap();
        let bytes = std::fs::read(file.as_str().unwrap()).unwrap();
        assert!(bytes.starts_with(&[0x1f, 0x8b]));
    }
    for data in ["{".to_string(), "0".repeat(1_048_577)] {
        assert!(
            r.prepare(Api::Save {
                key: "test".into(),
                data
            })
            .is_err()
        );
    }
    let mut call = |request| r.prepare(request).unwrap().run().unwrap();
    assert!(call(Api::Groups)["proxies"].is_array());
    assert_eq!(
        call(Api::Group {
            name: "PROXY".into()
        })["now"],
        "DIRECT"
    );
    assert!(call(Api::Proxies)["proxies"]["GLOBAL"].is_object());
    assert_eq!(
        call(Api::Proxy {
            name: "DIRECT".into()
        })["name"],
        "DIRECT"
    );
    assert!(call(Api::Providers)["providers"].is_object());
    assert!(call(Api::RuleProviders)["providers"].is_object());
    call(Api::FlushDns);
    call(Api::FlushFakeIp);
    let key = "test + 中文".to_string();
    call(Api::Save {
        key: key.clone(),
        data: "[1,true]".into(),
    });
    assert_eq!(call(Api::Read { key: key.clone() }), "[1,true]");
    call(Api::Delete { key: key.clone() });
    assert_eq!(call(Api::Read { key }), "null");
    call(Api::Gc);
    for report in [api::Report::Index, api::Report::Heap, api::Report::Allocs] {
        assert!(
            call(Api::Profile { report })
                .as_str()
                .unwrap()
                .contains("heap")
        );
    }
    let state = r
        .run(
            binary,
            Action::DisableRule {
                index: 1,
                disabled: true,
            },
        )
        .unwrap();
    assert_eq!(state["rules"][1]["extra"]["disabled"], true);
    r.run(binary, Action::DisconnectAll).unwrap();
    for ws in [false, true] {
        r.run(binary, Action::Transport { ws }).unwrap();
        thread::sleep(Duration::from_millis(300));
        let mut client = TcpStream::connect(("127.0.0.1", r.sources.settings.mixed_port)).unwrap();
        client.write_all(b"GET http://127.0.0.1:1/test HTTP/1.1\r\nHost: 127.0.0.1:1\r\nConnection: close\r\n\r\n").unwrap();
        thread::sleep(Duration::from_millis(1200));
        let sample = r.run(binary, Action::Poll).unwrap();
        assert_eq!(sample["fromWebSocket"], ws);
        assert!(
            sample["logs"]
                .as_array()
                .is_some_and(|logs| logs.iter().any(|v| v["message"].is_string())),
            "{ws} {sample}"
        );
        assert!(sample["rates"]["up"].is_number(), "{ws} {sample}");
        assert!(sample["memory"]["inuse"].is_number(), "{ws} {sample}");
    }
    let state = r.run(binary, Action::Restart).unwrap();
    assert_eq!(state["status"]["running"], true);
    assert_ne!(state["rules"][1]["extra"]["disabled"], true);
    r.run(
        binary,
        Action::Features {
            features: Features {
                dns: true,
                ..Default::default()
            },
        },
    )
    .unwrap();

    // Answer locally to exercise the DNS API without contacting upstream DNS.
    let resolver = UdpSocket::bind("127.0.0.1:0").unwrap();
    resolver
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let kernel = r.kernel.as_ref().unwrap();
    let mut config = kernel.config("rule", r.sources.settings);
    config["dns"] =
        json!({"enable":true,"nameserver":[resolver.local_addr().unwrap().to_string()]});
    kernel
        .write(
            "PUT",
            "/configs?force=true",
            json!({"payload":config.to_string()}),
        )
        .unwrap();
    let task = thread::spawn(move || {
        let mut buf = [0; 1024];
        let (n, peer) = resolver.recv_from(&mut buf).unwrap();
        let end = 12 + buf[12..n].iter().position(|b| *b == 0).unwrap() + 5;
        let mut answer = buf[..end].to_vec();
        answer[2..12].copy_from_slice(&[0x81, 0x80, 0, 1, 0, 1, 0, 0, 0, 0]);
        answer.extend([0xc0, 12, 0, 1, 0, 1, 0, 0, 0, 30, 0, 4, 192, 0, 2, 1]);
        resolver.send_to(&answer, peer).unwrap();
    });
    let dns = r
        .prepare(Api::Dns {
            name: "example.test".into(),
            record: "A".into(),
        })
        .unwrap()
        .run()
        .unwrap();
    task.join().unwrap();
    assert_eq!(dns["Answer"][0]["data"], "192.0.2.1");
}

#[test]
#[ignore = "set MIHOMO_BIN to the prepared binary"]
fn group_and_provider_operations() {
    let path = std::env::var("MIHOMO_BIN").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut r = Runtime::open(dir.path()).unwrap();
    r.sources.settings.mixed_port = free_port();
    r.start(Path::new(&path)).unwrap();
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = server.local_addr().unwrap();
    let worker = thread::spawn(move || {
        for stream in server.incoming() {
            let mut stream = stream.unwrap();
            let mut buf = [0; 4096];
            let n = stream.read(&mut buf).unwrap();
            let request = String::from_utf8_lossy(&buf[..n]);
            if request.starts_with("GET /stop") {
                break;
            }
            let body = if request.contains("/rules") {
                "payload:\n  - example.test\n"
            } else if request.contains("/nodes") {
                r#"{"proxies":[{"name":"test / 1","type":"direct"},{"name":"two","type":"direct"}]}"#
            } else {
                ""
            };
            thread::sleep(Duration::from_millis(6));
            let code = if body.is_empty() {
                "204 No Content"
            } else {
                "200 OK"
            };
            let _ = write!(
                stream,
                "HTTP/1.1 {code}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
        }
    });
    let target = format!("http://{addr}/test");
    let kernel = r.kernel.as_ref().unwrap();
    r.sources.features.automatic = true;
    r.sources.features.direct_domains = format!("http://{addr}/rules");
    r.sources.active = Some(1);
    r.sources.profiles.push(Profile {
        id: 1,
        name: "p".into(),
        url: format!("http://{addr}/nodes"),
        cache: Uuid::new_v4().to_string(),
        ..Default::default()
    });
    r.sources.apply_with_target(kernel, &target).unwrap();
    let call = |request: Api| request.prepare(kernel, &target).unwrap().run().unwrap();
    assert_eq!(
        call(Api::RuleProviders)["providers"]["direct-domains"]["ruleCount"],
        1
    );
    call(Api::UpdateRules {
        name: "direct-domains".into(),
    });
    let node = "test / 1";
    call(Api::ReloadProvider {
        name: "sub-1".into(),
    });
    call(Api::CheckProvider {
        name: "sub-1".into(),
    });
    let proxy = call(Api::ProviderNode {
        provider: "sub-1".into(),
        name: node.into(),
    });
    assert_eq!(proxy["name"], node);
    assert!(
        proxy["history"].as_array().is_some_and(|v| !v.is_empty()),
        "{proxy}"
    );
    call(Api::Pin {
        name: "AUTO".into(),
        node: node.into(),
    });
    assert!(
        call(Api::GroupDelay {
            name: "AUTO".into()
        })[node]
            .is_number()
    );
    assert_eq!(
        call(Api::Group {
            name: "AUTO".into()
        })["fixed"],
        node
    );
    call(Api::Unfix {
        name: "AUTO".into(),
    });
    assert_ne!(
        call(Api::Group {
            name: "AUTO".into()
        })["fixed"],
        node
    );
    assert!(
        call(Api::ProxyDelay {
            name: "DIRECT".into()
        })["delay"]
            .is_number()
    );
    let binary = Path::new(&path);
    let select = |id| Action::TraySelect {
        id,
        name: "two".into(),
    };
    assert!(r.run(binary, select(2)).is_err());
    assert!(r.sources.features.automatic);
    r.run(
        binary,
        Action::Mode {
            mode: "direct".into(),
        },
    )
    .unwrap();
    let state = r.run(binary, select(1)).unwrap();
    assert_eq!(state["status"]["features"]["automatic"], false);
    assert_eq!(state["mode"], "rule");
    assert_eq!(state["selected"], "two");
    let state = r
        .run(
            binary,
            Action::TraySelect {
                id: 1,
                name: node.into(),
            },
        )
        .unwrap();
    assert_eq!(state["selected"], node);
    assert_eq!(r.run(binary, Action::Snapshot).unwrap()["selected"], node);
    let mut end = TcpStream::connect(addr).unwrap();
    end.write_all(b"GET /stop HTTP/1.0\r\n\r\n").unwrap();
    worker.join().unwrap();
}

#[test]
#[ignore = "set MIHOMO_BIN to the prepared binary"]
fn subscription_groups_follow_refresh_switch_rollback_and_restart() {
    let path = std::env::var("MIHOMO_BIN").unwrap();
    let binary = Path::new(&path);
    let dir = tempfile::tempdir().unwrap();
    let mut runtime = Runtime::open(dir.path()).unwrap();
    let port = free_port();
    runtime.sources.settings.mixed_port = port;
    runtime.start(binary).unwrap();

    let http = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = http.local_addr().unwrap();
    let first = r#"
mixed-port: 23456
allow-lan: true
mode: direct
external-controller: 0.0.0.0:9999
secret: ignored
dns: {enable: true}
proxies:
  - {name: one, type: direct}
  - {name: two, type: direct}
proxy-groups:
  - { name: Main, type: select, proxies: ["地区 / A", DIRECT] }
  - { name: "地区 / A", type: select, proxies: [one, two] }
  - { name: Media, type: select, proxies: [Main, DIRECT] }
rules:
  - DOMAIN,media.example,Media
  - MATCH,Main
"#;
    let updated = first
        .replace("media.example", "updated.example")
        .replace("proxies: [one, two]", "proxies: [two, one]")
        .replace("  - MATCH", "  - DOMAIN,other.example,DIRECT\n  - MATCH");
    let invalid = updated.replace("MATCH,Main", "MATCH,missing-group");
    let plain = "proxies: [{name: basic, type: direct}]";
    let server = thread::spawn(move || {
        for body in [first, plain, updated.as_str(), invalid.as_str()] {
            let (mut stream, _) = http.accept().unwrap();
            let mut data = [0; 4096];
            assert!(stream.read(&mut data).unwrap() > 0);
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
    });
    let profile = |id| Profile {
        id,
        name: format!("test{id}"),
        url: format!("http://{addr}/{id}"),
        ..Default::default()
    };
    let configure = |id| Action::Configure {
        profiles: vec![profile(1), profile(2)],
        active: Some(id),
    };
    let state = runtime
        .run(
            binary,
            Action::Configure {
                profiles: vec![profile(1)],
                active: Some(1),
            },
        )
        .unwrap();
    assert_eq!(state["mode"], "rule");
    assert_eq!(state["port"], port);
    let config = runtime.kernel.as_ref().unwrap().get("/configs").unwrap();
    assert_eq!(config["allow-lan"], false);
    assert_eq!(config["mixed-port"], port);
    assert_eq!(state["profiles"][0]["groupCount"], 3);
    assert_eq!(state["profiles"][0]["ruleCount"], 2);
    assert_eq!(state["groups"][0]["members"][0], "地区 / A");
    assert_eq!(state["rules"][0]["proxy"], "Media");
    assert_eq!(state["rules"][1]["proxy"], "Main");
    assert!(!state.to_string().contains("ignored"));

    let select = |id, member: &str| Action::SelectGroup {
        id,
        group: "Media".into(),
        member: member.into(),
    };
    assert!(runtime.run(binary, select(2, "DIRECT")).is_err());
    assert!(runtime.run(binary, select(1, "two")).is_err());
    let state = runtime.run(binary, select(1, "DIRECT")).unwrap();
    assert_eq!(state["groups"][2]["now"], "DIRECT");
    let state = runtime
        .run(binary, Action::Select { name: "two".into() })
        .unwrap();
    assert_eq!(state["selected"], "two");
    assert_eq!(state["groups"][1]["now"], "two");
    let plain = runtime.run(binary, configure(2)).unwrap();
    assert_eq!(plain["groups"], json!([]));
    assert_eq!(plain["rules"].as_array().unwrap().len(), 4);
    assert_eq!(plain["selected"], "basic");
    let state = runtime.run(binary, configure(1)).unwrap();
    assert_eq!(state["groups"][2]["now"], "DIRECT");

    let refresh = || Action::Refresh { id: Some(1) };
    let refreshed = runtime.run(binary, refresh()).unwrap();
    assert_eq!(refreshed["groups"][1]["members"][0], "two");
    assert_eq!(refreshed["rules"][0]["payload"], "updated.example");
    assert_eq!(refreshed["profiles"][0]["ruleCount"], 3);
    assert_eq!(refreshed["groups"][2]["now"], "DIRECT");
    let cache = runtime.sources.profiles[0].cache.clone();
    assert!(runtime.run(binary, refresh()).is_err());
    assert_eq!(runtime.sources.profiles[0].cache, cache);
    assert_eq!(
        runtime.run(binary, Action::Snapshot).unwrap()["rules"][0]["payload"],
        "updated.example"
    );
    server.join().unwrap();
    drop(runtime);
    let mut reopened = Runtime::open(dir.path()).unwrap();
    let restored = reopened.start(binary).unwrap();
    assert_eq!(restored["selected"], "two");
    assert_eq!(restored["groups"][2]["now"], "DIRECT");
    assert_eq!(restored["rules"][0]["payload"], "updated.example");
}

#[test]
#[ignore = "set MIHOMO_BIN to the prepared binary"]
fn external_subscription_refresh_is_atomic_and_offline() {
    let path = std::env::var("MIHOMO_BIN").unwrap();
    let binary = Path::new(&path);
    let dir = tempfile::tempdir().unwrap();
    let mut runtime = Runtime::open(dir.path()).unwrap();
    runtime.sources.settings.mixed_port = free_port();
    runtime.start(binary).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let worker = thread::spawn(move || {
        let mut generation = 0;
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut data = [0; 4096];
            let n = stream.read(&mut data).unwrap();
            let request = String::from_utf8_lossy(&data[..n]);
            let mut status = "200 OK";
            let body = match request.split_whitespace().nth(1).unwrap() {
                "/stop" => break,
                "/main" => {
                    generation += 1;
                    let document = r#"
proxy-providers:
  Pool:
    type: http
    url: /nodes
    path: ../../untrusted.yaml
    interval: 1
    override: {additional-prefix: 'edge-'}
proxy-groups:
  - {name: Main, type: select, use: [Pool], filter: 'north|south|west'}
rule-providers:
  Sites: {type: http, url: /domains, behavior: domain, format: text}
  Apps: {type: inline, behavior: classical, payload: ["DOMAIN,app.example"]}
sub-rules:
  route:
    - RULE-SET,Sites,Main
    - MATCH,DIRECT
rules:
  - RULE-SET,Apps,DIRECT
  - SUB-RULE,(NETWORK,TCP),route
  - MATCH,REJECT
"#;
                    if generation == 6 {
                        document.replace("format: text", "format: yaml")
                    } else if generation == 4 {
                        document.replace("MATCH,DIRECT", "MATCH,REJECT")
                    } else {
                        document.to_owned()
                    }
                }
                "/nodes" if generation == 5 => "invalid: proxy-feed".into(),
                "/nodes" => {
                    let extra = match generation {
                        1 => "south",
                        3 => "bad",
                        _ => "west",
                    };
                    format!(
                        "proxies: [{{name: north,type: direct}},{{name: {extra},type: direct}},{{name: east,type: direct}}]"
                    )
                }
                "/domains" => match generation {
                    1 => "site.example\n".into(),
                    3 => {
                        status = "503 Unavailable";
                        "failure".into()
                    }
                    _ => "site.example\nmore.example\n".into(),
                },
                _ => panic!("unexpected request"),
            };
            let _ = write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nSubscription-Userinfo: upload=3; download=5; total=4096\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    let profile = Profile {
        id: 1,
        name: "external".into(),
        url: format!("http://{addr}/main"),
        ..Default::default()
    };
    let first = runtime
        .run(
            binary,
            Action::Configure {
                profiles: vec![profile],
                active: Some(1),
            },
        )
        .unwrap();
    assert_eq!(first["profiles"][0]["usage"]["Total"], 4096);
    assert_eq!(first["profiles"][0]["nodes"].as_array().unwrap().len(), 3);
    assert_eq!(
        first["groups"][0]["members"],
        json!(["edge-north", "edge-south"])
    );
    assert_eq!(first["rules"].as_array().unwrap().len(), 3);
    assert_eq!(
        first["profiles"][0]["subRules"]["route"][0],
        "RULE-SET,Sites,Main"
    );
    assert!(!dir.path().join("untrusted.yaml").exists());
    let rule_count = |runtime: &Runtime| {
        runtime
            .kernel
            .as_ref()
            .unwrap()
            .get("/providers/rules")
            .unwrap()["providers"]["Sites"]["ruleCount"]
            .clone()
    };
    assert_eq!(rule_count(&runtime), 1);
    assert_eq!(
        runtime.sources.profiles[0].node_provider("edge-north"),
        "Pool"
    );
    let selected = runtime
        .run(
            binary,
            Action::Select {
                name: "edge-south".into(),
            },
        )
        .unwrap();
    assert_eq!(selected["selected"], "edge-south");
    let refresh = || Action::Refresh { id: Some(1) };
    let second = runtime.run(binary, refresh()).unwrap();
    assert_eq!(
        second["groups"][0]["members"],
        json!(["edge-north", "edge-west"])
    );
    assert_eq!(second["selected"], "edge-north");
    assert_eq!(rule_count(&runtime), 2);
    runtime
        .run(
            binary,
            Action::SelectGroup {
                id: 1,
                group: "Main".into(),
                member: "edge-west".into(),
            },
        )
        .unwrap();
    let cache = runtime.sources.profiles[0].cache.clone();
    assert!(runtime.run(binary, refresh()).is_err());
    assert_eq!(runtime.sources.profiles[0].cache, cache);
    assert_eq!(
        runtime.run(binary, Action::Snapshot).unwrap()["selected"],
        "edge-west"
    );
    assert_eq!(rule_count(&runtime), 2);
    let last = runtime.run(binary, Action::Refresh { id: None }).unwrap();
    assert_eq!(last["profiles"][0]["subRules"]["route"][1], "MATCH,REJECT");
    assert_eq!(last["selected"], "edge-west");
    assert!(
        runtime.run(binary, refresh()).is_err(),
        "malformed node feed accepted"
    );
    assert!(
        runtime.run(binary, refresh()).is_err(),
        "malformed rules accepted"
    );
    assert!(
        !runtime
            .storage
            .home
            .join(format!("{cache}.resources"))
            .exists()
    );
    let mut end = TcpStream::connect(addr).unwrap();
    end.write_all(b"GET /stop HTTP/1.0\r\n\r\n").unwrap();
    worker.join().unwrap();
    drop(runtime);
    let mut runtime = Runtime::open(dir.path()).unwrap();
    let state = runtime.start(binary).unwrap();
    assert_eq!(state["selected"], "edge-west");
    assert_eq!(rule_count(&runtime), 2);
}

#[test]
#[ignore = "set MIHOMO_BIN to the prepared binary"]
fn mixed_inline_external_and_binary_rule_providers() {
    let path = std::env::var("MIHOMO_BIN").unwrap();
    let binary = Path::new(&path);
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("sites.txt");
    let mrs = dir.path().join("sites.mrs");
    std::fs::write(&source, "one.example\ntwo.example\n").unwrap();
    assert!(
        std::process::Command::new(binary)
            .args(["convert-ruleset", "domain", "text"])
            .arg(source)
            .arg(&mrs)
            .status()
            .unwrap()
            .success()
    );
    let mut runtime = Runtime::open(dir.path()).unwrap();
    runtime.sources.settings.mixed_port = free_port();
    runtime.start(binary).unwrap();
    let http = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}/feed", http.local_addr().unwrap());
    let worker = thread::spawn(move || {
        for stream in http.incoming().take(3) {
            let mut stream = stream.unwrap();
            let mut buf = [0; 4096];
            let n = stream.read(&mut buf).unwrap();
            let req = String::from_utf8_lossy(&buf[..n]);
            let content = match req.split_whitespace().nth(1).unwrap() {
                "/feed" => br#"
common: &http
  type: http
  interval: 300
proxies: [{name: first, type: direct}]
proxy-providers:
  extra: {type: inline, payload: [{name: second, type: direct}]}
proxy-groups:
  - {name: Main, type: select, include-all: true}
rule-providers:
  sites: {<<: *http, url: sites, behavior: domain, format: mrs}
  addresses: {<<: *http, url: addresses, behavior: ipcidr}
sub-rules:
  nested: ['RULE-SET,sites,Main', 'MATCH,DIRECT']
  route: ['SUB-RULE,(NETWORK,TCP),nested', 'MATCH,REJECT']
rules:
  - RULE-SET,addresses,DIRECT,no-resolve
  - SUB-RULE,(NETWORK,TCP),route
  - MATCH,REJECT
"#
                .to_vec(),
                "/sites" => std::fs::read(&mrs).unwrap(),
                "/addresses" => b"payload:\n  - '192.0.2.0/24'\n".to_vec(),
                _ => panic!("unexpected request"),
            };
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                content.len()
            )
            .unwrap();
            stream.write_all(&content).unwrap();
        }
    });
    let profile = Profile {
        id: 1,
        name: "mixed".into(),
        url: endpoint,
        ..Default::default()
    };
    let state = runtime
        .run(
            binary,
            Action::Configure {
                profiles: vec![profile],
                active: Some(1),
            },
        )
        .unwrap();
    worker.join().unwrap();
    assert_eq!(state["groups"][0]["members"], json!(["first", "second"]));
    assert_eq!(state["profiles"][0]["nodes"].as_array().unwrap().len(), 2);
    assert_eq!(
        state["profiles"][0]["subRules"]["route"][0],
        "SUB-RULE,(NETWORK,TCP),nested"
    );
    let providers = runtime
        .kernel
        .as_ref()
        .unwrap()
        .get("/providers/rules")
        .unwrap();
    assert_eq!(providers["providers"]["sites"]["ruleCount"], 2);
    assert_eq!(providers["providers"]["addresses"]["ruleCount"], 1);
    let state = runtime
        .run(
            binary,
            Action::TraySelect {
                id: 1,
                name: "second".into(),
            },
        )
        .unwrap();
    assert_eq!(state["selected"], "second");
}
