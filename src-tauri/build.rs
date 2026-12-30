use std::{env, fs::File, io, path::PathBuf};

fn main() {
    // The elevated worker only executes the core embedded at build time.
    // Never elevate a mutable sidecar or a user-installed update.
    let target = env::var("TARGET").unwrap();
    if target.contains("windows") || target.contains("apple-darwin") {
        let ext = if target.contains("windows") {
            ".exe"
        } else {
            ""
        };
        let path = format!("binaries/mihomo-{target}{ext}");
        println!("cargo:rerun-if-changed={path}");
        let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("tun.gz");
        let mut file = File::open(path).expect("run npm run core:prepare first");
        let mut archive =
            flate2::write::GzEncoder::new(File::create(out).unwrap(), flate2::Compression::fast());
        io::copy(&mut file, &mut archive).unwrap();
        archive.finish().unwrap();
    }
    #[cfg(target_os = "macos")]
    if target.contains("apple-darwin") {
        println!("cargo:rerun-if-changed=src/minimize.m");
        println!("cargo:rerun-if-changed=src/status_item.m");
        cc::Build::new()
            .file("src/minimize.m")
            .file("src/status_item.m")
            .flag("-fobjc-arc")
            .compile("desktop_appkit");
        println!("cargo:rustc-link-lib=framework=AppKit");
    }
    tauri_build::build()
}
