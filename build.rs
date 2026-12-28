fn main() {
    println!("cargo::rustc-check-cfg=cfg(embedded_libmpv)");
    println!("cargo:rerun-if-changed=src/player/macos_avf.m");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/libmpv-2.dll");
    let target_os = std::env::var("CARGO_CFG_TARGET_OS");
    if target_os.as_deref() == Ok("macos") {
        cc::Build::new()
            .file("src/player/macos_avf.m")
            .flag("-fobjc-arc")
            .compile("macos_avf");

        for fw in [
            "AVFoundation",
            "CoreMedia",
            "CoreVideo",
            "VideoToolbox",
            "AudioToolbox",
            "Foundation",
            "CoreFoundation",
        ] {
            println!("cargo:rustc-link-lib=framework={fw}");
        }
    }
    if target_os.as_deref() == Ok("windows") {
        let dll_path = std::path::Path::new("assets/libmpv-2.dll");
        if dll_path.exists() {
            if let Ok(abs) = std::fs::canonicalize(dll_path) {
                println!("cargo:rustc-cfg=embedded_libmpv");
                println!("cargo:rustc-env=STREAMFAST_EMBEDDED_LIBMPV={}", abs.display());
            }
        }
    }
    #[cfg(target_os = "windows")]
    {
        if target_os.as_deref() == Ok("windows") {
            let mut res = winres::WindowsResource::new();
            res.set_icon("assets/icon.ico");
            if let Err(e) = res.compile() {
                println!("cargo:warning=failed to embed Windows icon: {e}");
            }
        }
    }
}
