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
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();

    if target_env == "msvc" {
        let res_path = out_dir.join("sillicon.res");
        let rc_bin = find_msvc_rc();
        let status = Command::new(&rc_bin)
            .arg("/nologo")
            .arg("/I")
            .arg(&assets_dir)
            .arg("/fo")
            .arg(&res_path)
            .arg(&rc_path)
            .status();

        match status {
            Ok(st) if st.success() => {
                println!("cargo:rustc-link-arg={}", res_path.display());
            }
            Ok(st) => {
                println!("cargo:warning=rc.exe exited with {st}; skipping Windows resource embed");
            }
            Err(err) => {
                println!("cargo:warning=failed to run {}: {err}", rc_bin.display());
            }
        }
        return;
    }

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

fn find_msvc_rc() -> PathBuf {
    if let Ok(explicit) = env::var("RC")
        && !explicit.trim().is_empty()
    {
        return PathBuf::from(explicit);
    }
    let kits_bin = PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin");
    if let Ok(entries) = std::fs::read_dir(&kits_bin) {
        let mut versions: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path().join("x64").join("rc.exe"))
            .filter(|p| p.is_file())
            .collect();
        versions.sort();
        if let Some(latest) = versions.pop() {
            return latest;
        }
    }
    PathBuf::from("rc.exe")
}
