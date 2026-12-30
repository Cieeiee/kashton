use super::*;
use crate::Action;
use std::path::Path;

#[test]
fn adapter_settings_validate_and_persist_without_authorizing() {
    let dir = tempfile::tempdir().unwrap();
    let mut runtime = Runtime::open(dir.path()).unwrap();
    let path = Path::new("unused");
    assert!(!runtime.tun_status()["enabled"].as_bool().unwrap());
    assert!(runtime.run(path, Action::Tun { enabled: true }).is_err());
    let settings = TunSettings {
        mtu: 1420,
        stack: Stack::Gvisor,
        device: "utun12".into(),
        ..Default::default()
    };
    runtime
        .run(
            path,
            Action::TunSettings {
                settings: settings.clone(),
            },
        )
        .unwrap();
    for bad in [
        json!({"mtu":1279}),
        json!({"mtu":9001}),
        json!({"device":"../x"}),
        json!({"autoRoute":false,"strictRoute":true}),
        json!({"dnsHijack":true,"dnsServer":"localhost"}),
        json!({"outbound":"bad\nname"}),
    ] {
        let value = serde_json::from_value(bad).unwrap();
        assert!(runtime.save_tun(value).is_err());
    }
    assert!(serde_json::from_value::<TunSettings>(json!({"stack":"unknown"})).is_err());
    assert!(serde_json::from_value::<TunSettings>(json!({"enable":true})).is_err());
    drop(runtime);
    let restored = Runtime::open(dir.path()).unwrap();
    assert_eq!(restored.sources.tun, settings);
    assert_eq!(restored.tun_status()["enabled"], false);
}

#[test]
#[ignore = "requires loopback"]
fn session_close_waits_for_cleanup_and_detects_disconnect() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    for clean in [true, false] {
        let link = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        link.set_nonblocking(true).unwrap();
        let (mut peer, _) = listener.accept().unwrap();
        let session = Session {
            link,
            device: "fake".into(),
            outbound: "fake-out".into(),
            original: String::new(),
            _authorization: None,
        };
        assert!(session.alive());
        if clean {
            let worker = thread::spawn(move || {
                assert_eq!(peer.read(&mut [0u8]).unwrap(), 0);
                peer.write_all(&[1]).unwrap();
            });
            session.close().unwrap();
            worker.join().unwrap();
        } else {
            drop(peer);
            for _ in 0..20 {
                if !session.alive() {
                    break;
                }
                thread::sleep(Duration::from_millis(10));
            }
            assert!(!session.alive());
            assert!(session.close().is_err());
        }
    }
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
#[ignore = "set MIHOMO_BIN; TUN stays disabled throughout"]
fn gateway_config_and_socks_handoff_without_system_routes() {
    let path = std::env::var("MIHOMO_BIN").unwrap();
    let binary = Path::new(&path);
    let dir = tempfile::tempdir().unwrap();
    let mut runtime = Runtime::open(dir.path()).unwrap();
    let port = crate::tests::free_port();
    runtime.sources.settings.mixed_port = port;
    runtime.start(binary).unwrap();
    let primary = runtime.kernel.as_mut().unwrap();
    let iface = platform::outbound().unwrap();
    assert!(platform::exists(&iface));
    primary.bind_outbound(&iface).unwrap();
    runtime.sources.apply(primary).unwrap();
    assert_eq!(primary.get("/configs").unwrap()["interface-name"], iface);
    primary.bind_outbound("").unwrap();
    let setup = Setup {
        port,
        ipv6: true,
        settings: TunSettings {
            mtu: 1400,
            dns_hijack: true,
            ..Default::default()
        },
    };
    let mut cfg = setup.config().unwrap();
    assert_eq!(cfg["tun"]["enable"], false);
    assert!(cfg["external-controller"].is_null());
    assert!(cfg["proxy-providers"].is_null());
    assert_eq!(cfg["proxies"][0]["port"], port);
    let inbound = crate::tests::free_port();
    cfg["mixed-port"] = json!(inbound);
    let gateway_home = tempfile::tempdir().unwrap();
    let gateway = Kernel::launch_gateway(binary, gateway_home.path(), cfg).unwrap();
    let tun = &gateway.get("/configs").unwrap()["tun"];
    assert_eq!(tun["enable"], false);
    assert_eq!(tun["mtu"], 1400, "{tun}");
    assert_eq!(tun["auto-route"], true);
    assert_eq!(tun["dns-hijack"], json!(["any:53", "tcp://any:53"]));

    // Simulate a TUN flow using a temporary unprivileged HTTP listener.
    let target = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = target.local_addr().unwrap();
    let mut stream = TcpStream::connect(("127.0.0.1", inbound)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(4)))
        .unwrap();
    write!(stream, "CONNECT {addr} HTTP/1.1\r\nHost: {addr}\r\n\r\n").unwrap();
    let mut answer = [0u8; 256];
    let n = stream.read(&mut answer).unwrap();
    assert!(String::from_utf8_lossy(&answer[..n]).contains("200"));
    stream.write_all(b"hello").unwrap();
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
    peer.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    let mut msg = [0u8; 5];
    peer.read_exact(&mut msg).unwrap();
    assert_eq!(&msg, b"hello");
    assert!(
        primary.get("/connections").unwrap()["connections"]
            .as_array()
            .is_some_and(|a| !a.is_empty())
    );
}

#[test]
fn gateway_has_no_dns_redirection_or_routes_when_disabled() {
    let settings = TunSettings {
        auto_route: false,
        ..Default::default()
    };
    let setup = Setup {
        settings,
        port: 7890,
        ipv6: false,
    };
    let cfg = setup.config().unwrap();
    assert_eq!(cfg["tun"]["auto-route"], false);
    assert_eq!(cfg["tun"]["dns-mode"], "disabled");
    assert!(cfg["tun"]["route-exclude-address"].is_null());
    assert!(cfg["dns"].is_null());
    assert_eq!(cfg["proxies"][0]["server"], "127.0.0.1");
    assert!(
        serde_json::from_value::<Setup>(
            json!({"settings":{},"port":7890,"ipv6":false,"path":"custom"})
        )
        .is_err()
    );
}

#[test]
fn startup_recovers_journal_and_repair_is_idempotent() {
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("tun-recovery.json");
    let mut settings = TunSettings::default();
    restore::Journal::prepare(&mut settings, "", &marker).unwrap();
    assert!(marker.is_file());
    let mut runtime = Runtime::open(dir.path()).unwrap();
    assert!(!marker.exists());
    for _ in 0..2 {
        let value = runtime
            .run(Path::new("unused"), Action::RepairNetwork)
            .unwrap();
        assert_eq!(value["status"]["recovery"]["pending"], false);
        assert_eq!(value["status"]["running"], false);
    }
}

#[test]
fn damaged_backup_is_retained_and_repair_remains_available() {
    let dir = tempfile::tempdir().unwrap();
    let proxy = dir.path().join("system-proxy.json");
    let marker = dir.path().join("tun-recovery.json");
    std::fs::write(&proxy, "{").unwrap();
    std::fs::write(&marker, "{").unwrap();
    let mut runtime = Runtime::open(dir.path()).unwrap();
    assert_eq!(runtime.status()["recovery"]["pending"], true);
    assert!(runtime.toggle_tun(true).is_err());
    let error = runtime
        .run(Path::new("unused"), Action::RepairNetwork)
        .unwrap_err();
    assert!(error.contains("system-proxy.json") && error.contains("tun-recovery.json"));
    for path in [marker, proxy] {
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{");
        std::fs::remove_file(path).unwrap();
    }
    runtime
        .run(Path::new("unused"), Action::RepairNetwork)
        .unwrap();
    assert_eq!(runtime.status()["recovery"]["pending"], false);
}

#[test]
#[ignore = "requires isolated loopback socket"]
fn missing_ack_keeps_journal_until_manual_verification() {
    let dir = tempfile::tempdir().unwrap();
    let mut runtime = Runtime::open(dir.path()).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let link = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    drop(listener.accept().unwrap());
    let mut settings = TunSettings::default();
    restore::Journal::prepare(&mut settings, "", &runtime.storage.tun).unwrap();
    runtime.tun = Some(Session {
        link,
        device: settings.device,
        outbound: "fake".into(),
        original: String::new(),
        _authorization: None,
    });
    assert!(runtime.stop_tun().is_err());
    assert!(runtime.storage.tun.exists());
    assert_eq!(runtime.status()["recovery"]["pending"], true);
    runtime
        .run(Path::new("unused"), Action::RepairNetwork)
        .unwrap();
    assert!(!runtime.storage.tun.exists());
    assert_eq!(runtime.status()["recovery"]["pending"], false);
}

#[cfg(target_os = "macos")]
#[test]
fn route_check_distinguishes_similar_names_in_both_families() {
    let table = "Internet:\nDestination Gateway Flags Netif Expire\ndefault 10.0.0.1 UGSc en0\n10/8 link#11 U utun10\nInternet6:\nDestination Gateway Flags Netif Expire\n::/1 fe80::1 UGSc utun11";
    assert!(platform::routes_for(table, "utun10"));
    assert!(platform::routes_for(table, "utun11"));
    assert!(!platform::routes_for(table, "utun1"));
}

#[test]
#[ignore = "set MIHOMO_BIN; isolated loopback only"]
fn failed_proxy_recovery_still_reaps_kernel_and_releases_port() {
    let dir = tempfile::tempdir().unwrap();
    let mut runtime = Runtime::open(dir.path()).unwrap();
    let port = crate::tests::free_port();
    runtime.sources.settings.mixed_port = port;
    let path = std::env::var("MIHOMO_BIN").unwrap();
    runtime.start(Path::new(&path)).unwrap();
    std::fs::write(&runtime.storage.backup, "{").unwrap();
    assert!(runtime.stop().is_err());
    assert!(runtime.kernel.is_none());
    assert!(runtime.storage.backup.exists());
    assert!(TcpListener::bind(("127.0.0.1", port)).is_ok());
}
