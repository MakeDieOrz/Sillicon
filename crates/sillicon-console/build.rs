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
        let (rc_bin, include_dirs) = find_msvc_rc_and_includes();
        let mut cmd = Command::new(&rc_bin);
        cmd.arg("/nologo").arg("/I").arg(&assets_dir);
        for inc in &include_dirs {
            cmd.arg("/I").arg(inc);
        }
        let output = cmd.arg("/fo").arg(&res_path).arg(&rc_path).output();

        match output {
            Ok(out) if out.status.success() => {
                println!("cargo:rustc-link-arg={}", res_path.display());
            }
            Ok(out) => {
                let stderr = String::from_utf8_lossy(&out.stderr);
                let stdout = String::from_utf8_lossy(&out.stdout);
                println!(
                    "cargo:warning=rc.exe exited with {}; skipping Windows resource embed ({}{})",
                    out.status,
                    stdout.trim(),
                    stderr.trim()
                );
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

fn find_msvc_rc_and_includes() -> (PathBuf, Vec<PathBuf>) {
    let kits_root = PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10");
    let mut rc_bin = PathBuf::from("rc.exe");
    let mut matched_ver: Option<std::ffi::OsString> = None;

    if let Ok(explicit) = env::var("RC")
        && !explicit.trim().is_empty()
    {
        rc_bin = PathBuf::from(explicit);
    } else if let Ok(entries) = std::fs::read_dir(kits_root.join("bin")) {
        let mut versions: Vec<_> = entries
            .flatten()
            .filter_map(|e| {
                let candidate = e.path().join("x64").join("rc.exe");
                candidate.is_file().then(|| (e.file_name(), candidate))
            })
            .collect();
        versions.sort_by(|a, b| a.0.cmp(&b.0));
        if let Some((ver, path)) = versions.pop() {
            matched_ver = Some(ver);
            rc_bin = path;
        }
    }

    let mut include_dirs = Vec::new();
    let inc_root = kits_root.join("Include");
    let chosen_inc = matched_ver
        .as_ref()
        .map(|v| inc_root.join(v))
        .filter(|p| p.join("um").join("winver.h").is_file())
        .or_else(|| {
            let entries = std::fs::read_dir(&inc_root).ok()?;
            let mut vers: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.join("um").join("winver.h").is_file())
                .collect();
            vers.sort();
            vers.pop()
        });

    if let Some(ver_dir) = chosen_inc {
        for sub in ["um", "shared"] {
            let p = ver_dir.join(sub);
            if p.is_dir() {
                include_dirs.push(p);
            }
        }
    }

    (rc_bin, include_dirs)
}
