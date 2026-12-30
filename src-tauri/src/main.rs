// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let mut args = std::env::args_os().skip(1);
    match args.next().as_deref().and_then(|a| a.to_str()) {
        Some("--network-guard") => {
            let Some(dir) = args.next() else {
                std::process::exit(1)
            };
            if mihomo_runtime::watch_network(std::path::Path::new(&dir)).is_err() {
                std::process::exit(1);
            }
            return;
        }
        #[cfg(target_os = "macos")]
        Some("--kernel-guard") => {
            let pid = args
                .next()
                .and_then(|s| s.to_str()?.parse().ok())
                .unwrap_or(0);
            if mihomo_runtime::watch_kernel(pid).is_err() {
                std::process::exit(1);
            }
            return;
        }
        _ => {}
    }
    #[cfg(any(windows, target_os = "macos"))]
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--tun-worker")) {
        let image =
            flate2::read::GzDecoder::new(&include_bytes!(concat!(env!("OUT_DIR"), "/tun.gz"))[..]);
        if mihomo_runtime::tun_worker(image).is_err() {
            std::process::exit(1);
        }
        return;
    }
    mihomo_desktop_lib::run()
}
