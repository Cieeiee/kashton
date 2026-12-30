// Only the native side selects a release, holds credentials and handles installer bytes.
use crate::{Core, Desktop, tray};
use reqwest::{Client, Response, StatusCode, header::ACCEPT};
use semver::Version;
use serde_json::{Value, json};
use std::{sync::atomic::Ordering, time::Duration};
use tauri::{
    AppHandle, Manager, State,
    async_runtime::{Mutex, spawn_blocking},
    ipc::Channel,
};
use tauri_plugin_updater::UpdaterExt;

const RELEASES: &str = "https://api.github.com/repos/Cieeiee/kashton/releases";
const MAX_BYTES: u64 = 256 * 1024 * 1024;
const BUSY: &str = "Another update operation is in progress.";
const STORE_ERROR: &str = "Unable to access the system credential store.";
type Result<T> = std::result::Result<T, String>;

struct Ready {
    manifest: Value,
    bytes: Vec<u8>,
}

#[derive(Default)]
pub struct Updates(Mutex<Option<Ready>>);

async fn credential(change: Option<String>) -> Result<Option<String>> {
    spawn_blocking(move || {
        let entry = keyring::Entry::new("com.liupeihang.mihomo.desktop.updates", "github")
            .map_err(|_| STORE_ERROR)?;
        if let Some(input) = change {
            let token = input.trim();
            if token.is_empty() {
                return match entry.delete_credential() {
                    Ok(()) | Err(keyring::Error::NoEntry) => Ok(None),
                    Err(_) => Err(STORE_ERROR.into()),
                };
            }
            if token.len() > 512 || !token.bytes().all(|b| b.is_ascii_graphic()) {
                return Err("Invalid GitHub token.".into());
            }
            entry.set_password(token).map_err(|_| STORE_ERROR)?;
        }
        match entry.get_password() {
            Ok(token) => Ok(Some(token)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err(STORE_ERROR.into()),
        }
    })
    .await
    .map_err(|_| STORE_ERROR)?
}

#[tauri::command]
pub async fn update_access(token: Option<String>) -> Result<bool> {
    Ok(credential(token).await?.is_some())
}

struct Github {
    client: Client,
    token: Option<String>,
}

impl Github {
    async fn new() -> Result<Self> {
        let client = Client::builder()
            .https_only(true)
            .user_agent("Kashton-Updater")
            .connect_timeout(Duration::from_secs(12))
            .build()
            .map_err(|_| "Unable to initialize HTTPS.")?;
        Ok(Self {
            client,
            token: credential(None).await?,
        })
    }

    // GitHub may redirect asset requests to its CDN. Use per-request authorization;
    // reqwest removes sensitive headers when a redirect changes hosts.
    async fn get(&self, asset: Option<u64>) -> Result<Response> {
        let (url, accept, seconds) = match asset {
            None => (
                format!("{RELEASES}/latest"),
                "application/vnd.github+json",
                25,
            ),
            Some(id) => (
                format!("{RELEASES}/assets/{id}"),
                "application/octet-stream",
                300,
            ),
        };
        let mut request = self
            .client
            .get(url)
            .header(ACCEPT, accept)
            .timeout(Duration::from_secs(seconds));
        if let Some(token) = &self.token {
            request = request.bearer_auth(token);
        }
        let response = request
            .send()
            .await
            .map_err(|_| "Cannot reach GitHub. Check your network and try again.")?;
        let exhausted = response
            .headers()
            .get("x-ratelimit-remaining")
            .is_some_and(|v| v == "0");
        match response.status() {
            StatusCode::OK => Ok(response),
            status if status == StatusCode::TOO_MANY_REQUESTS || (status == StatusCode::FORBIDDEN && exhausted) =>
                Err("GitHub rate limit reached. Try again later.".into()),
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN | StatusCode::NOT_FOUND =>
                Err("Release unavailable. For private releases, grant a GitHub token read access to repository contents.".into()),
            status => Err(format!("GitHub returned HTTP {}. Try again later.", status.as_u16())),
        }
    }

    async fn latest(&self, current: &Version) -> Result<Release> {
        let data = read_body(self.get(None).await?, 2 * 1024 * 1024, None).await?;
        let value =
            serde_json::from_slice(&data).map_err(|_| "Invalid GitHub release response.")?;
        parse_release(
            &value,
            current,
            std::env::consts::OS,
            std::env::consts::ARCH,
        )
    }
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
    package: u64,
    signature: u64,
    size: u64,
}
struct Release {
    info: Value,
    assets: Option<Assets>,
}

fn parse_release(data: &Value, current: &Version, os: &str, arch: &str) -> Result<Release> {
    let version = data["tag_name"]
        .as_str()
        .and_then(|tag| tag.strip_prefix('v'))
        .and_then(|tag| Version::parse(tag).ok())
        .filter(|v| {
            v.pre.is_empty()
                && v.build.is_empty()
                && data["draft"] == false
                && data["prerelease"] == false
        })
        .ok_or("Expected a stable Kashton release.")?;
    let (platform, extension) = match os {
        "macos" => ("macOS", "app.tar.gz"),
        "windows" => ("Windows", "exe"),
        _ => return Err("Updates require macOS or Windows.".into()),
    };
    let arch = match arch {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        _ => return Err("Unsupported CPU architecture.".into()),
    };
    let name = format!("Kashton-{version}-{platform}-{arch}.{extension}");
    let find = |name: &str, limit| {
        let asset = data["assets"]
            .as_array()?
            .iter()
            .find(|a| a["name"] == name && a["state"] == "uploaded")?;
        let size = asset["size"].as_u64()?;
        (1..=limit)
            .contains(&size)
            .then_some((asset["id"].as_u64()?, size))
    };
    let assets = find(&name, MAX_BYTES)
        .zip(find(&format!("{name}.sig"), 8192))
        .map(|((package, size), (signature, _))| Assets {
            package,
            signature,
            size,
        });
    let info = json!({
        "version": version.to_string(),
        "available": version.cmp_precedence(current).is_gt(),
        "notes": data["body"].as_str().unwrap_or_default(),
        "published": data["published_at"].as_str(),
        "size": assets.as_ref().map(|a| a.size),
    });
    Ok(Release { info, assets })
}

#[tauri::command]
pub async fn check_app_update(app: AppHandle) -> Result<Value> {
    Ok(Github::new()
        .await?
        .latest(&app.package_info().version)
        .await?
        .info)
}

fn verified(
    builder: tauri_plugin_updater::UpdaterBuilder,
    ready: &Ready,
) -> Result<tauri_plugin_updater::Update> {
    let update = builder
        .endpoints(vec![format!("{RELEASES}/latest").parse().unwrap()])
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
) -> Result<()> {
    let mut pending = state.0.try_lock().map_err(|_| BUSY)?;
    *pending = None;
    let github = Github::new().await?;
    let release = github.latest(&app.package_info().version).await?;
    if release.info["version"] != version || release.info["available"] != true {
        return Err("The latest release changed. Check for updates again.".into());
    }
    let files = release
        .assets
        .ok_or("No signed update is available for this platform.")?;
    let signature = read_body(github.get(Some(files.signature)).await?, 8192, None).await?;
    let signature = std::str::from_utf8(&signature)
        .map_err(|_| "Invalid signature file.")?
        .trim();
    let bytes = read_body(
        github.get(Some(files.package)).await?,
        files.size,
        Some(&progress),
    )
    .await?;
    if bytes.len() as u64 != files.size {
        return Err("Incomplete update download. Try again.".into());
    }
    let _ = progress.send(files.size);
    let ready = Ready {
        manifest: json!({
            "version": version,
            "url": format!("{RELEASES}/assets/{}", files.package),
            "signature": signature,
        }),
        bytes,
    };
    verified(app.updater_builder(), &ready)?;
    *pending = Some(ready);
    Ok(())
}

#[tauri::command]
pub async fn install_app_update(
    app: AppHandle,
    state: State<'_, Updates>,
    version: String,
) -> Result<()> {
    let mut pending = state.0.try_lock().map_err(|_| BUSY)?;
    let ready = pending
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

    fn release() -> Value {
        json!({
            "tag_name":"v0.10.0", "draft":false, "prerelease":false,
            "body":"Change log\n\n- Improved routes",
            "assets":[]
        })
    }

    #[test]
    fn matches_only_signed_assets_for_the_running_architecture() {
        let mut data = release();
        let current = Version::new(0, 9, 0);
        for (os, arch, file) in [
            ("macos", "aarch64", "macOS-arm64.app.tar.gz"),
            ("macos", "x86_64", "macOS-x64.app.tar.gz"),
            ("windows", "aarch64", "Windows-arm64.exe"),
            ("windows", "x86_64", "Windows-x64.exe"),
        ] {
            let name = format!("Kashton-0.10.0-{file}");
            data["assets"] = json!([
                {"name":name,"id":42,"size":900,"state":"uploaded"},
                {"name":format!("{name}.sig"),"id":43,"size":424,"state":"uploaded"}
            ]);
            let result = parse_release(&data, &current, os, arch).unwrap();
            assert_eq!(result.info["available"], true);
            assert_eq!(result.info["notes"], data["body"]);
            assert_eq!(result.info["size"], 900);
            assert_eq!(result.assets.unwrap().signature, 43);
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
            data["assets"][0]["size"] = json!(MAX_BYTES + 1);
            assert!(
                parse_release(&data, &current, os, arch)
                    .unwrap()
                    .assets
                    .is_none()
            );
            data["assets"][0]["size"] = json!(900);
            data["assets"][1]["state"] = json!("starter");
            assert!(
                parse_release(&data, &current, os, arch)
                    .unwrap()
                    .assets
                    .is_none()
            );
        }
    }

    #[test]
    fn legacy_releases_have_notes_but_cannot_install_or_downgrade() {
        let mut data = release();
        for version in [Version::new(0, 10, 0), Version::new(1, 0, 0)] {
            let result = parse_release(&data, &version, "macos", "aarch64").unwrap();
            assert_eq!(result.info["available"], false);
            assert_eq!(result.info["notes"], data["body"]);
            assert!(result.assets.is_none());
        }
        let version = Version::new(0, 1, 0);
        for key in ["draft", "prerelease"] {
            data[key] = json!(true);
            assert!(parse_release(&data, &version, "windows", "x86_64").is_err());
            data[key] = json!(false);
        }
        for tag in ["v0.2.0-rc.1", "invalid", "v0.2.0/other"] {
            data["tag_name"] = json!(tag);
            assert!(parse_release(&data, &version, "windows", "x86_64").is_err());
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
