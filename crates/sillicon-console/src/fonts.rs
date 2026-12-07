//! Cross-platform system CJK font discovery & validation for `egui`/`epaint`.
//!
//! Eliminates `□□` tofu boxes for Chinese macOS window titles (e.g. `微信`, `访达`,
//! `屏幕共享`) and localized Simplified Chinese UI text without bundling bulky font
//! binaries inside the installer.

use std::borrow::Cow;
use std::path::{Path, PathBuf};

use ab_glyph::Font as _;

const REQUIRED_CJK_PROBE: &[char] = &[
    '中', '文', '微', '信', '访', '达', '屏', '窗', '把', '远', '程', '变', '成', '独', '立',
];

/// Verifies that `bytes` at TTC face `index` can be parsed AND rasterized by `ab_glyph`
/// (rejecting CFF `OTTO` faces whose `outline_glyph` returns `None` in `ab_glyph`),
/// and contains glyphs for core Simplified Chinese characters.
pub fn validate_cjk_font(bytes: &[u8], index: u32) -> bool {
    let Ok(font) = ab_glyph::FontRef::try_from_slice_and_index(bytes, index) else {
        return false;
    };
    if font.units_per_em().is_none() {
        return false;
    }
    REQUIRED_CJK_PROBE.iter().all(|&ch| {
        let gid = font.glyph_id(ch);
        gid != ab_glyph::GlyphId(0) && font.outline_glyph(gid.with_scale(24.0)).is_some()
    })
}

fn candidate_font_paths() -> Vec<(PathBuf, Vec<u32>)> {
    let mut candidates = Vec::new();

    #[cfg(target_os = "macos")]
    {
        // macOS 15~27 dynamic MobileAsset PingFang.ttc
        if let Ok(entries) = std::fs::read_dir("/System/Library/AssetsV2") {
            for entry in entries.flatten() {
                let name = entry.file_name();
                if name
                    .to_string_lossy()
                    .starts_with("com_apple_MobileAsset_Font")
                    && let Ok(sub_entries) = std::fs::read_dir(entry.path())
                {
                    for sub in sub_entries.flatten() {
                        let pf = sub.path().join("AssetData/PingFang.ttc");
                        if pf.exists() {
                            candidates.push((pf, (0..=6).collect()));
                        }
                    }
                }
            }
        }
        candidates.push((
            PathBuf::from("/System/Library/Fonts/Hiragino Sans GB.ttc"),
            (0..=3).collect(),
        ));
        candidates.push((
            PathBuf::from("/System/Library/Fonts/STHeiti Medium.ttc"),
            vec![0, 1],
        ));
        candidates.push((
            PathBuf::from("/System/Library/Fonts/STHeiti Light.ttc"),
            vec![0, 1],
        ));
        candidates.push((
            PathBuf::from("/System/Library/Fonts/Supplemental/Arial Unicode.ttf"),
            vec![0],
        ));
        candidates.push((
            PathBuf::from("/System/Library/Fonts/PingFang.ttc"),
            (0..=6).collect(),
        ));
    }

    #[cfg(target_os = "windows")]
    {
        let win_dir = std::env::var_os("WINDIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        let fonts_dir = win_dir.join("Fonts");
        candidates.push((fonts_dir.join("msyh.ttc"), vec![0, 1]));
        candidates.push((fonts_dir.join("msyh.ttf"), vec![0]));
        candidates.push((fonts_dir.join("simhei.ttf"), vec![0]));
        candidates.push((fonts_dir.join("simsun.ttc"), vec![0, 1]));
        candidates.push((fonts_dir.join("YuGothM.ttc"), vec![0, 1]));
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        candidates.push((
            PathBuf::from("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"),
            (0..=4).collect(),
        ));
        candidates.push((
            PathBuf::from("/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc"),
            vec![0],
        ));
    }

    candidates
}

fn try_load_from_path(path: &Path, indices: &[u32]) -> Option<(Vec<u8>, u32)> {
    let bytes = std::fs::read(path).ok()?;
    for &idx in indices {
        if validate_cjk_font(&bytes, idx) {
            return Some((bytes, idx));
        }
    }
    None
}

/// Builds `egui::FontDefinitions` with a validated system CJK fallback font installed.
pub fn build_cjk_font_definitions() -> (egui::FontDefinitions, Option<String>) {
    let mut defs = egui::FontDefinitions::default();

    for (path, indices) in candidate_font_paths() {
        if let Some((bytes, index)) = try_load_from_path(&path, &indices) {
            let mut font_data = egui::FontData::from_owned(bytes);
            font_data.index = index;
            font_data.font = Cow::Owned(match font_data.font {
                Cow::Owned(v) => v,
                Cow::Borrowed(s) => s.to_vec(),
            });

            defs.font_data
                .insert("sillicon_cjk".to_owned(), font_data.into());

            if let Some(prop) = defs.families.get_mut(&egui::FontFamily::Proportional) {
                prop.insert(0, "sillicon_cjk".to_owned());
            }
            if let Some(mono) = defs.families.get_mut(&egui::FontFamily::Monospace) {
                mono.push("sillicon_cjk".to_owned());
            }
            return (defs, Some(format!("{}#{index}", path.display())));
        }
    }

    (defs, None)
}

/// Installs the validated system CJK font into `egui::Context`.
pub fn install_cjk_fonts(ctx: &egui::Context) -> Option<String> {
    let (defs, loaded) = build_cjk_font_definitions();
    ctx.set_fonts(defs);
    loaded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_cjk_font_rejects_empty_and_invalid_bytes() {
        assert!(!validate_cjk_font(&[], 0));
        assert!(!validate_cjk_font(b"not-a-font", 0));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn cjk_font_loads_and_renders_chinese_without_tofu() {
        let (defs, loaded_path) = build_cjk_font_definitions();
        eprintln!("Loaded CJK font: {loaded_path:?}");
        assert!(
            loaded_path.is_some(),
            "expected at least one macOS system CJK font to validate cleanly"
        );
        let fonts = egui::epaint::Fonts::new(2.0, 4096, defs);
        let sample = "微信 访达 屏幕共享 把远程Mac应用变成独立窗口 • · → ° × — ↔";
        let mut missing = Vec::new();
        for ch in sample.chars() {
            if !fonts.has_glyph(&egui::FontId::proportional(14.0), ch) {
                missing.push(ch);
            }
        }
        assert!(missing.is_empty(), "missing glyphs: {missing:?}");
    }
}
