fn main() {
    #[cfg(target_os = "macos")]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=src/proxy/macos.m");
        cc::Build::new()
            .file("src/proxy/macos.m")
            .flag("-fobjc-arc")
            .compile("system_proxy");
        for framework in ["Foundation", "Security", "SystemConfiguration"] {
            println!("cargo:rustc-link-lib=framework={framework}");
        }
    }
}
