use std::env;
use std::path::PathBuf;

fn main() {
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let include_dir = manifest_dir.join("include");

    println!("cargo:rerun-if-changed=include/sillicon_codec.h");
    println!("cargo:rerun-if-changed=apple_vt.m");
    println!("cargo:rerun-if-changed=win_d3d11.c");
    println!("cargo:rerun-if-changed=android_mediacodec.c");
    println!("cargo:include={}", include_dir.display());

    let mut build = cc::Build::new();
    build.include(&include_dir).warnings(true);

    match target_os.as_str() {
        "macos" | "ios" => {
            build
                .file("apple_vt.m")
                .flag("-std=c11")
                .flag("-fobjc-arc")
                .compile("sillicon_codec");

            for framework in [
                "CoreFoundation",
                "CoreMedia",
                "CoreVideo",
                "IOSurface",
                "Metal",
                "VideoToolbox",
                "AudioToolbox",
                "Foundation",
            ] {
                println!("cargo:rustc-link-lib=framework={framework}");
            }
        }
        "windows" => {
            build.file("win_d3d11.c");
            if !build.get_compiler().is_like_msvc() {
                build.flag("-std=c11");
            } else {
                build.flag("/std:c11");
            }
            build.compile("sillicon_codec");
            println!("cargo:rustc-link-lib=d3d11");
            println!("cargo:rustc-link-lib=dxgi");
            println!("cargo:rustc-link-lib=mfplat");
            println!("cargo:rustc-link-lib=mfuuid");
            println!("cargo:rustc-link-lib=ole32");
            println!("cargo:rustc-link-lib=uuid");
        }
        "android" => {
            build
                .file("android_mediacodec.c")
                .flag("-std=c11")
                .compile("sillicon_codec");
            println!("cargo:rustc-link-lib=mediandk");
            println!("cargo:rustc-link-lib=android");
        }
        _ => {
            println!("cargo:rustc-cfg=sillicon_codec_stub");
        }
    }
}
