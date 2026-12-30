// Only the native side selects a release and handles installer bytes.
use crate::{Core, Desktop, tray};
use reqwest::{Client, Response, StatusCode, header::HeaderMap};
use semver::Version;
use serde_json::{Value, json};
use std::{sync::atomic::Ordering, time::Duration};
use tauri::{
    AppHandle, Manager, State,
    async_runtime::{Mutex, spawn_blocking},
    ipc::Channel,
};
use tauri_plugin_updater::UpdaterExt;

const RELEASES: &str = "https://github.com/Cieeiee/kashton/releases";
const MANIFEST: &str = "https://github.com/Cieeiee/kashton/releases/latest/download/latest.json";
const MAX_BYTES: u64 = 256 * 1024 * 1024;
const BUSY: &str = "Another update operation is in progress.";
type Result<T> = std::result::Result<T, String>;

struct Ready {
    manifest: Value,
    bytes: Vec<u8>,
}

#[derive(Default)]
pub struct Updates(Mutex<Session>);

#[derive(Default)]
struct Session {
    latest: Option<Release>,
    pending: Option<Ready>,
}

fn response_error(status: StatusCode, headers: &HeaderMap) -> Value {
    let header = |name: &str| headers.get(name).and_then(|v| v.to_str().ok());
    if status == StatusCode::TOO_MANY_REQUESTS
        || (status == StatusCode::FORBIDDEN
            && (header("x-ratelimit-remaining") == Some("0") || header("retry-after").is_some()))
    {
        return json!({
            "rateLimited": true,
            "retryAfter": header("retry-after"),
            "reset": header("x-ratelimit-reset"),
        });
    }
    format!("GitHub returned HTTP {}. Try again later.", status.as_u16()).into()
}

async fn get(url: &str, seconds: u64) -> std::result::Result<Response, Value> {
    let response = Client::builder()
        .https_only(true)
        .user_agent("Kashton-Updater")
        .connect_timeout(Duration::from_secs(12))
        .timeout(Duration::from_secs(seconds))
        .build()
        .map_err(|_| "Unable to initialize HTTPS.")?
        .get(url)
        .send()
        .await
        .map_err(|_| "Cannot reach GitHub. Check your network and try again.")?;
    match response.status() {
        StatusCode::OK => Ok(response),
        StatusCode::NOT_FOUND if url == MANIFEST => {
            Err("The latest release has no update manifest yet.".into())
        }
        status => Err(response_error(status, response.headers())),
    }
}

async fn latest(current: &Version) -> std::result::Result<Release, Value> {
    let data = read_body(get(MANIFEST, 25).await?, 2 * 1024 * 1024, None).await?;
    let value = serde_json::from_slice(&data).map_err(|_| "Invalid update manifest.")?;
    Ok(parse_release(
        &value,
        current,
        std::env::consts::OS,
        std::env::consts::ARCH,
    )?)
}

async fn read_body(
    mut response: Response,
    limit: u64,
    progress: Option<&Channel<u64>>,
) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut reported = 0;
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "Download interrupted. Try again.")?
    {
        if (bytes.len() + chunk.len()) as u64 > limit {
            return Err("Unexpected update file size.".into());
        }
        bytes.extend_from_slice(&chunk);
        if let Some(channel) = progress
            && bytes.len() - reported >= 256 * 1024
        {
            reported = bytes.len();
            let _ = channel.send(reported as u64);
        }
    }
    Ok(bytes)
}

struct Assets {
    url: String,
    signature: String,
    size: u64,
}
struct Release {
    info: Value,
    assets: Option<Assets>,
}

fn parse_release(data: &Value, current: &Version, os: &str, arch: &str) -> Result<Release> {
    let version = data["version"]
        .as_str()
        .and_then(|v| Version::parse(v).ok())
        .filter(|v| v.pre.is_empty() && v.build.is_empty())
        .ok_or("Expected a stable Kashton release.")?;
    let (target, platform, extension) = match os {
        "macos" => ("darwin", "macOS", "app.tar.gz"),
        "windows" => ("windows", "Windows", "exe"),
        _ => return Err("Updates require macOS or Windows.".into()),
    };
    let cpu = match arch {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        _ => return Err("Unsupported CPU architecture.".into()),
    };
    // Never let the manifest select an arbitrary host, version or architecture.
    let url =
        format!("{RELEASES}/download/v{version}/Kashton-{version}-{platform}-{cpu}.{extension}");
    let entry = &data["platforms"][format!("{target}-{arch}")];
    let assets = if entry.is_null() {
        None
    } else {
        let signature = entry["signature"].as_str().unwrap_or_default().trim();
        let size = entry["size"].as_u64().unwrap_or_default();
        if entry["url"] != url
            || !(1..=MAX_BYTES).contains(&size)
            || !(1..=8192).contains(&signature.len())
        {
            return Err("Invalid signed update metadata.".into());
        }
        Some(Assets {
            url,
            signature: signature.into(),
            size,
        })
    };
    let info = json!({
        "version": version.to_string(),
        "available": version.cmp_precedence(current).is_gt(),
        "notes": data["notes"].as_str().unwrap_or_default(),
        "published": data["pub_date"].as_str(),
        "size": assets.as_ref().map(|a| a.size),
    });
    Ok(Release { info, assets })
}

#[tauri::command]
pub async fn check_app_update(
    app: AppHandle,
    state: State<'_, Updates>,
) -> std::result::Result<Value, Value> {
    let mut session = state.0.try_lock().map_err(|_| BUSY)?;
    let release = latest(&app.package_info().version).await?;
    let info = release.info.clone();
    session.latest = Some(release);
    Ok(info)
}

fn verified(
    builder: tauri_plugin_updater::UpdaterBuilder,
    ready: &Ready,
) -> Result<tauri_plugin_updater::Update> {
    let update = builder
        .endpoints(vec![MANIFEST.parse().unwrap()])
        .and_then(|builder| builder.build())
        .and_then(|updater| updater.restore_update(ready.manifest.clone()))
        .map_err(|_| "Cannot prepare this update.")?
        .ok_or("This update is not newer than your current version.")?;
    update
        .verify(&ready.bytes)
        .map_err(|_| "Signature or version verification failed. The update was rejected.")?;
    Ok(update)
}

#[tauri::command]
pub async fn download_app_update(
    app: AppHandle,
    state: State<'_, Updates>,
    version: String,
    progress: Channel<u64>,
) -> std::result::Result<(), Value> {
    let mut session = state.0.try_lock().map_err(|_| BUSY)?;
    session.pending = None;
    // A restart may have restored the UI cache. Only trust metadata fetched natively.
    if session.latest.is_none() {
        session.latest = Some(latest(&app.package_info().version).await?);
    }
    let release = session.latest.as_ref().ok_or("Check for updates first.")?;
    if release.info["version"] != version || release.info["available"] != true {
        return Err("The latest release changed. Check for updates again.".into());
    }
    let files = release
        .assets
        .as_ref()
        .ok_or("No signed update is available for this platform.")?;
    let bytes = read_body(get(&files.url, 300).await?, files.size, Some(&progress)).await?;
    if bytes.len() as u64 != files.size {
        return Err("Incomplete update download. Try again.".into());
    }
    let _ = progress.send(files.size);
    let ready = Ready {
        manifest: json!({
            "version": version,
            "url": files.url,
            "signature": files.signature,
        }),
        bytes,
    };
    verified(app.updater_builder(), &ready)?;
    session.pending = Some(ready);
    Ok(())
}

#[tauri::command]
pub async fn install_app_update(
    app: AppHandle,
    state: State<'_, Updates>,
    version: String,
) -> Result<()> {
    let mut session = state.0.try_lock().map_err(|_| BUSY)?;
    let ready = session
        .pending
        .take()
        .filter(|p| p.manifest["version"] == version)
        .ok_or("Download the update again before installing.")?;
    spawn_blocking(move || install(&app, ready))
        .await
        .map_err(|_| "The update task stopped unexpectedly.")?
}

fn install(app: &AppHandle, ready: Ready) -> Result<()> {
    if cfg!(debug_assertions) {
        return Err("Installation requires a release build of Kashton.".into());
    }
    #[cfg(target_os = "macos")]
    if !std::env::current_exe().is_ok_and(|p| p.ends_with("Contents/MacOS/mihomo-desktop")) {
        return Err("Install Kashton in Applications before updating.".into());
    }
    let update = verified(app.updater_builder(), &ready)?;
    let desktop = app.state::<Desktop>();
    if desktop.quitting.swap(true, Ordering::AcqRel) {
        return Err("Kashton is already closing.".into());
    }
    let result = (|| {
        // NSIS exits this process directly. Release the guard, core and lock before launching it.
        let core = app.state::<Core>();
        let mut guard = core.lock().map_err(|_| "Core manager unavailable.")?;
        if let Some(runtime) = guard.as_mut() {
            if runtime.status()["recovery"]["pending"] == true {
                return Err("Repair the network before installing updates.".into());
            }
            runtime
                .stop()
                .map_err(|_| "Network cleanup failed. Open Network repair before retrying.")?;
        }
        drop(guard.take());
        drop(guard);
        update
            .install(&ready.bytes)
            .map_err(|_| "Install failed. Check permissions and restart the core if needed.")?;
        app.request_restart();
        Ok(())
    })();
    if result.is_err() {
        desktop.quitting.store(false, Ordering::Release);
        tray::notify(app, None);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_signed_packages_for_each_platform() {
        let current = Version::new(0, 9, 0);
        for (os, arch, target, file) in [
            (
                "macos",
                "aarch64",
                "darwin-aarch64",
                "macOS-arm64.app.tar.gz",
            ),
            ("macos", "x86_64", "darwin-x86_64", "macOS-x64.app.tar.gz"),
            ("windows", "aarch64", "windows-aarch64", "Windows-arm64.exe"),
            ("windows", "x86_64", "windows-x86_64", "Windows-x64.exe"),
        ] {
            let url = format!("{RELEASES}/download/v0.10.0/Kashton-0.10.0-{file}");
            let mut data = json!({
                "version":"0.10.0", "notes":"Improved routes", "pub_date":"2026-01-01T00:00:00Z",
                "platforms":{(target):{"url":url, "signature":"signature", "size":900}}
            });
            let result = parse_release(&data, &current, os, arch).unwrap();
            assert_eq!(result.info["available"], true);
            assert_eq!(result.info["notes"], data["notes"]);
            assert_eq!(result.info["published"], data["pub_date"]);
            assert_eq!(result.info["size"], 900);
            assert_eq!(result.assets.unwrap().signature, "signature");
            let other = if arch == "aarch64" {
                "x86_64"
            } else {
                "aarch64"
            };
            assert!(
                parse_release(&data, &current, os, other)
                    .unwrap()
                    .assets
                    .is_none()
            );
            for (field, value) in [
                ("url", json!("https://example.com/file")),
                ("size", json!(MAX_BYTES + 1)),
                ("size", json!(0)),
                ("signature", json!(" ")),
            ] {
                let old = std::mem::replace(&mut data["platforms"][target][field], value);
                assert!(parse_release(&data, &current, os, arch).is_err());
                data["platforms"][target][field] = old;
            }
        }
    }

    #[test]
    fn stable_only_and_no_downgrades() {
        let current = Version::new(0, 10, 0);
        for version in ["0.10.0", "0.9.0"] {
            let result =
                parse_release(&json!({"version":version}), &current, "macos", "aarch64").unwrap();
            assert_eq!(result.info["available"], false);
        }
        for version in ["0.11.0-rc.1", "invalid", "0.11.0/other", "0.11.0+build"] {
            assert!(
                parse_release(&json!({"version":version}), &current, "windows", "x86_64").is_err()
            );
        }
    }

    #[test]
    fn exposes_retry_headers_only_for_throttled_requests() {
        let mut headers = HeaderMap::new();
        assert!(response_error(StatusCode::FORBIDDEN, &headers).is_string());
        assert_eq!(
            response_error(StatusCode::TOO_MANY_REQUESTS, &headers)["rateLimited"],
            true
        );
        headers.insert("retry-after", "120".parse().unwrap());
        assert_eq!(
            response_error(StatusCode::FORBIDDEN, &headers)["retryAfter"],
            "120"
        );
        headers.clear();
        headers.insert("x-ratelimit-remaining", "0".parse().unwrap());
        headers.insert("x-ratelimit-reset", "1800000000".parse().unwrap());
        assert_eq!(
            response_error(StatusCode::FORBIDDEN, &headers)["reset"],
            "1800000000"
        );
    }

    #[test]
    #[ignore = "requires a directory with latest.json and all four signed packages"]
    fn verify_release_manifest() {
        use std::{env, fs, path::PathBuf};
        let dir = PathBuf::from(env::var_os("KASHTON_RELEASE_DIR").unwrap());
        let data: Value =
            serde_json::from_slice(&fs::read(dir.join("latest.json")).unwrap()).unwrap();
        let config: Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let mut context = tauri::test::mock_context(tauri::test::noop_assets());
        context
            .config_mut()
            .plugins
            .0
            .insert("updater".into(), config["plugins"]["updater"].clone());
        let app = tauri::test::mock_builder()
            .plugin(tauri_plugin_updater::Builder::new().build())
            .build(context)
            .unwrap();
        for os in ["macos", "windows"] {
            for arch in ["aarch64", "x86_64"] {
                let release = parse_release(&data, &Version::new(0, 1, 0), os, arch).unwrap();
                let asset = release.assets.unwrap();
                let bytes = fs::read(dir.join(asset.url.rsplit('/').next().unwrap())).unwrap();
                assert_eq!(bytes.len() as u64, asset.size);
                let ready = Ready {
                    bytes,
                    manifest: json!({"version": data["version"], "url":asset.url, "signature":asset.signature}),
                };
                let builder = app
                    .updater_builder()
                    .executable_path(dir.join("Kashton.app/Contents/MacOS/mihomo-desktop"));
                verified(builder, &ready).unwrap();
            }
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "requires a local test-signed 0.1.1 macOS updater archive and its test public key"]
    fn verify_and_install_in_an_isolated_bundle() {
        use std::{env, fs};
        let archive = env::var("KASHTON_UPDATE_PACKAGE").unwrap();
        let key = fs::read_to_string(env::var("KASHTON_UPDATE_PUBKEY").unwrap()).unwrap();
        let signature = fs::read_to_string(format!("{archive}.sig")).unwrap();
        let mut context = tauri::test::mock_context(tauri::test::noop_assets());
        context.config_mut().plugins.0.insert(
            "updater".into(),
            json!({"pubkey":key.trim(),"requireSignedVersion":true}),
        );
        let app = tauri::test::mock_builder()
            .plugin(tauri_plugin_updater::Builder::new().build())
            .build(context)
            .unwrap();
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("Kashton.app");
        fs::create_dir_all(dir.join("Contents/MacOS")).unwrap();
        fs::write(dir.join("original"), "untouched").unwrap();
        let builder = || {
            app.updater_builder()
                .executable_path(dir.join("Contents/MacOS/mihomo-desktop"))
        };
        let mut ready = Ready {
            bytes: fs::read(&archive).unwrap(),
            manifest: json!({"url":"https://example.invalid/update","version":"0.1.1","signature":signature.trim()}),
        };
        ready.bytes[0] ^= 1;
        assert!(verified(builder(), &ready).is_err());
        ready.bytes[0] ^= 1;
        ready.manifest["version"] = json!("0.1.2");
        assert!(verified(builder(), &ready).is_err());
        assert!(dir.join("original").exists());
        ready.manifest["version"] = json!("0.1.1");
        verified(builder(), &ready)
            .unwrap()
            .install(ready.bytes)
            .unwrap();
        assert!(!dir.join("original").exists());
        for path in [
            "Contents/MacOS/mihomo-desktop",
            "Contents/MacOS/mihomo",
            "Contents/Info.plist",
        ] {
            assert!(dir.join(path).is_file());
        }
    }
}
