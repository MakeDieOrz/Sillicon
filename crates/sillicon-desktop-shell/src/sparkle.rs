//! Runtime Sparkle 2 (`SPUStandardUpdaterController`) bridge for macOS app bundles.
//!
//! Uses dynamic `NSBundle` loading on macOS (so CLI tools, `--self-test`, and `cargo test` run
//! without framework linkage) and compiles as a clean no-op stub on non-macOS platforms.

/// Live state of the Sparkle updater bridge inside the running Sillicon process.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SparkleStatus {
    pub framework_loaded: bool,
    pub eddsa_configured: bool,
    pub feed_configured: bool,
    pub managed_by_homebrew: bool,
    pub updater_started: bool,
    pub can_check_for_updates: bool,
    pub automatically_checks: bool,
}

#[cfg(target_os = "macos")]
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct SilliconSparkleStatusC {
    framework_loaded: bool,
    eddsa_configured: bool,
    feed_configured: bool,
    managed_by_homebrew: bool,
    updater_started: bool,
    can_check_for_updates: bool,
    automatically_checks: bool,
}

#[cfg(target_os = "macos")]
impl From<SilliconSparkleStatusC> for SparkleStatus {
    fn from(c: SilliconSparkleStatusC) -> Self {
        Self {
            framework_loaded: c.framework_loaded,
            eddsa_configured: c.eddsa_configured,
            feed_configured: c.feed_configured,
            managed_by_homebrew: c.managed_by_homebrew,
            updater_started: c.updater_started,
            can_check_for_updates: c.can_check_for_updates,
            automatically_checks: c.automatically_checks,
        }
    }
}

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn sillicon_sparkle_init(start_updater: bool, managed_by_homebrew: bool) -> i32;
    fn sillicon_sparkle_get_status(out_status: *mut SilliconSparkleStatusC) -> i32;
    fn sillicon_sparkle_check_for_updates() -> i32;
    fn sillicon_sparkle_set_auto_checks(enabled: bool) -> i32;
}

/// Initializes the Sparkle updater bridge (idempotent) and returns its current status.
pub fn init(start_updater: bool, managed_by_homebrew: bool) -> SparkleStatus {
    #[cfg(target_os = "macos")]
    {
        // SAFETY: `sillicon_sparkle_init` takes plain booleans and initializes main-thread state safely.
        let _ = unsafe { sillicon_sparkle_init(start_updater, managed_by_homebrew) };
        status()
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = start_updater;
        SparkleStatus {
            managed_by_homebrew,
            ..SparkleStatus::default()
        }
    }
}

/// Queries the live Sparkle updater status.
pub fn status() -> SparkleStatus {
    #[cfg(target_os = "macos")]
    {
        let mut raw = SilliconSparkleStatusC::default();
        // SAFETY: `raw` is a valid, stack-allocated `SilliconSparkleStatusC`.
        let rc = unsafe { sillicon_sparkle_get_status(&mut raw) };
        if rc == 0 {
            SparkleStatus::from(raw)
        } else {
            SparkleStatus::default()
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        SparkleStatus::default()
    }
}

/// Opens Sparkle's native "Check for Updates" UI when the updater is active.
pub fn check_for_updates() -> Result<(), &'static str> {
    #[cfg(target_os = "macos")]
    {
        // SAFETY: `sillicon_sparkle_check_for_updates` takes no pointers and dispatches to the main queue.
        let rc = unsafe { sillicon_sparkle_check_for_updates() };
        match rc {
            0 => Ok(()),
            -2 => Err("Sparkle is not ready to check for updates yet"),
            _ => Err("Sparkle updater is inactive in this build"),
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err("Sparkle is only supported on macOS")
    }
}

/// Updates Sparkle's automatic background check preference when active.
pub fn set_auto_checks(enabled: bool) -> Result<(), &'static str> {
    #[cfg(target_os = "macos")]
    {
        // SAFETY: `sillicon_sparkle_set_auto_checks` takes a plain bool and dispatches to the main queue.
        let rc = unsafe { sillicon_sparkle_set_auto_checks(enabled) };
        if rc == 0 {
            Ok(())
        } else {
            Err("Sparkle updater is inactive in this build")
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = enabled;
        Err("Sparkle is only supported on macOS")
    }
}

/// Returns `true` iff `key` trims to a valid standard Base64 string decoding to 32 bytes
/// (matching Sparkle 2 `SUPublicEDKey` Ed25519 public key format).
pub fn is_valid_ed25519_public_key_b64(key: &str) -> bool {
    let trimmed = key.trim();
    if trimmed.len() != 44 || !trimmed.ends_with('=') {
        return false;
    }
    decode_base64_bytes(trimmed).is_some_and(|bytes| bytes.len() == 32)
}

fn decode_base64_bytes(input: &str) -> Option<Vec<u8>> {
    let bytes = input.as_bytes();
    if !bytes.len().is_multiple_of(4) || bytes.is_empty() {
        return None;
    }
    let mut out = Vec::with_capacity((bytes.len() / 4) * 3);
    for (idx, chunk) in bytes.chunks_exact(4).enumerate() {
        let is_last = idx + 1 == bytes.len() / 4;
        let a = b64_val(chunk[0])?;
        let b = b64_val(chunk[1])?;
        let c = if chunk[2] == b'=' {
            if !is_last || chunk[3] != b'=' {
                return None;
            }
            None
        } else {
            Some(b64_val(chunk[2])?)
        };
        let d = if chunk[3] == b'=' {
            if !is_last {
                return None;
            }
            None
        } else {
            Some(b64_val(chunk[3])?)
        };
        out.push((a << 2) | (b >> 4));
        if let Some(cv) = c {
            out.push((b << 4) | (cv >> 2));
            if let Some(dv) = d {
                out.push((cv << 6) | dv);
            }
        }
    }
    Some(out)
}

fn b64_val(b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_32_byte_base64_ed25519_public_key() {
        assert!(is_valid_ed25519_public_key_b64(
            "URaatD3krDjd2m9wQwLgeBM9HrImLgW1886pRxjxcxM="
        ));
        assert!(is_valid_ed25519_public_key_b64(
            "  YhDAdZ6F2kBYV7HccaFD5tFzjJXy7g+u2sT4mPe81sI=\n"
        ));
        assert!(!is_valid_ed25519_public_key_b64(""));
        assert!(!is_valid_ed25519_public_key_b64("not-base64"));
        assert!(!is_valid_ed25519_public_key_b64("AAAA"));
    }

    #[test]
    fn sparkle_init_outside_app_bundle_is_safe_noop() {
        let st = init(true, false);
        assert!(!st.framework_loaded);
        assert!(!st.updater_started);
    }
}
