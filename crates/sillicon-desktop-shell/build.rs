use std::env;

fn main() {
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    println!("cargo:rerun-if-changed=native/sillicon_shell.h");
    println!("cargo:rerun-if-changed=native/macos_shell.m");
    println!("cargo:rerun-if-changed=native/macos_sparkle.m");
    println!("cargo:rerun-if-changed=native/win32_shell.c");

    let mut build = cc::Build::new();
    build.include("native").warnings(true);

    match target_os.as_str() {
        "macos" => {
            build
                .file("native/macos_shell.m")
                .file("native/macos_sparkle.m")
                .flag("-std=c11")
                .flag("-fobjc-arc")
                .flag("-mmacosx-version-min=14.0")
                .compile("sillicon_native_shell");
            for fw in [
                "AppKit",
                "Foundation",
                "QuartzCore",
                "Metal",
                "IOSurface",
                "CoreVideo",
                "CoreMedia",
                "ScreenCaptureKit",
            ] {
                println!("cargo:rustc-link-lib=framework={fw}");
            }
        }
        "windows" => {
            build.file("native/win32_shell.c");
            if !build.get_compiler().is_like_msvc() {
                build.flag("-std=c11");
            } else {
                build.flag("/std:c11");
            }
            build.compile("sillicon_native_shell");
            for lib in [
                "advapi32",
                "user32",
                "gdi32",
                "dwmapi",
                "d3d11",
                "dxgi",
                "d3dcompiler",
                "imm32",
                "ole32",
                "shell32",
                "propsys",
                "uuid",
                "windowscodecs",
            ] {
                println!("cargo:rustc-link-lib={lib}");
            }
        }
        _ => {}
    }
}
