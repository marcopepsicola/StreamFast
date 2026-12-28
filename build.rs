fn main() {
    println!("cargo:rerun-if-changed=src/player/macos_avf.m");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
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
}
