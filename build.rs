fn main() {
    println!("cargo:rerun-if-changed=src/player/macos_avf.m");
    println!("cargo:rerun-if-changed=assets/icon.ico");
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
