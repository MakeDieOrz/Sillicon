use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "windows" {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let workspace_root = manifest_dir
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root");
    let assets_dir = workspace_root.join("assets");
    let rc_path = assets_dir.join("sillicon.rc");

    println!("cargo:rerun-if-changed={}", rc_path.display());
    println!(
        "cargo:rerun-if-changed={}",
        assets_dir.join("sillicon.ico").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        assets_dir.join("sillicon.manifest").display()
    );

    if !rc_path.exists() {
        return;
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let res_obj = out_dir.join("sillicon_res.o");

    let windres = env::var("WINDRES").unwrap_or_else(|_| "x86_64-w64-mingw32-windres".to_string());
    let status = Command::new(&windres)
        .arg("-I")
        .arg(&assets_dir)
        .arg(&rc_path)
        .arg("-O")
        .arg("coff")
        .arg("-o")
        .arg(&res_obj)
        .status();

    match status {
        Ok(st) if st.success() => {
            println!("cargo:rustc-link-arg={}", res_obj.display());
        }
        Ok(st) => {
            println!("cargo:warning=windres exited with {st}; skipping Windows resource embed");
        }
        Err(err) => {
            println!("cargo:warning=failed to run {windres}: {err}");
        }
    }
}
