//! Plan C org-shared local code signing manager (`MakeDieOrz Local Signer`).
//!
//! Interoperates seamlessly with sibling MakeDieOrz apps (such as `MacOver`) by sharing the
//! machine-local `"MakeDieOrz Local Signer"` certificate inside the user's login keychain.
//! When configured, local packaging and updates re-sign `Sillicon.app` bottom-up with a stable
//! Designated Requirement (`identifier "app.makedie.Sillicon" and certificate leaf = H"<SHA1>"`)
//! so macOS TCC permissions (Screen Recording, Accessibility) persist across upgrades.

#![allow(dead_code)]

use std::fmt;
use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;

use serde::Serialize;
use thiserror::Error;

pub const CERT_COMMON_NAME: &str = "MakeDieOrz Local Signer";
pub const LEGACY_CERT_COMMON_NAMES: &[&str] = &["MacOver Local Signer"];
pub const ORG_NAME: &str = "MakeDieOrz Local Machine";
pub const APP_BUNDLE_ID: &str = "app.makedie.Sillicon";
pub const AGENT_BUNDLE_ID: &str = "app.makedie.Sillicon.agent";
pub const CLI_BUNDLE_ID: &str = "app.makedie.Sillicon.cli";
pub const DEFAULT_APP_PATH: &str = "/Applications/Sillicon.app";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LocalSigningIdentity {
    pub sha1: String,
    pub common_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocalSigningState {
    NotConfigured,
    CertificateReadyNeedsResign { sha1: String },
    Active { sha1: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalSigningStatusSnapshot {
    pub state: LocalSigningState,
    pub identity_sha1: Option<String>,
    pub app_path: String,
    pub app_signature_summary: String,
    pub is_app_signed_with_local_cert: bool,
    pub is_app_writable: bool,
}

impl Default for LocalSigningStatusSnapshot {
    fn default() -> Self {
        Self {
            state: LocalSigningState::NotConfigured,
            identity_sha1: None,
            app_path: DEFAULT_APP_PATH.to_string(),
            app_signature_summary: "unknown".to_string(),
            is_app_signed_with_local_cert: false,
            is_app_writable: false,
        }
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum LocalSigningError {
    #[error("Invalid Sillicon application bundle path '{0}'.")]
    InvalidAppPath(String),
    #[error("Application bundle '{0}' is read-only (copy Sillicon.app to /Applications first).")]
    AppNotWritable(String),
    #[error("Failed to generate local code signing certificate: {0}")]
    OpensslFailed(String),
    #[error("Failed to import local signing identity into login keychain: {0}")]
    KeychainImportFailed(String),
    #[error("Failed to trust local certificate for code signing: {0}")]
    TrustSetupFailed(String),
    #[error("Local signing certificate '{CERT_COMMON_NAME}' was not found.")]
    CertificateNotFound,
    #[error("Failed to re-sign Sillicon bundle: {0}")]
    CodesignFailed(String),
    #[error("Re-signed Sillicon bundle failed deep signature verification: {0}")]
    VerificationFailed(String),
    #[error("Failed to remove local signing certificate: {0}")]
    RemoveFailed(String),
    #[error("I/O error during local code signing: {0}")]
    Io(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutput {
    pub exit_code: i32,
    pub output: String,
}

pub trait CommandExecutor: fmt::Debug {
    fn run(&self, executable_path: &str, arguments: &[&str]) -> Result<CommandOutput, LocalSigningError>;
}

#[derive(Debug, Default, Clone, Copy)]
pub struct LiveCommandExecutor;

impl CommandExecutor for LiveCommandExecutor {
    fn run(&self, executable_path: &str, arguments: &[&str]) -> Result<CommandOutput, LocalSigningError> {
        let out = Command::new(executable_path)
            .args(arguments)
            .stdin(std::process::Stdio::null())
            .output()
            .map_err(|e| LocalSigningError::Io(format!("{executable_path}: {e}")))?;

        let mut combined = String::from_utf8_lossy(&out.stdout).into_owned();
        if !out.stderr.is_empty() {
            if !combined.is_empty() && !combined.ends_with('\n') {
                combined.push('\n');
            }
            combined.push_str(&String::from_utf8_lossy(&out.stderr));
        }

        Ok(CommandOutput {
            exit_code: out.status.code().unwrap_or(-1),
            output: combined,
        })
    }
}

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn create(prefix: &str) -> Result<Self, LocalSigningError> {
        let pid = std::process::id();
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("{prefix}-{pid}-{nanos}"));
        fs::create_dir_all(&dir).map_err(|e| LocalSigningError::Io(e.to_string()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))
                .map_err(|e| LocalSigningError::Io(e.to_string()))?;
        }
        Ok(Self { path: dir })
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

pub fn designated_requirement(sha1: &str) -> String {
    let upper = sha1.trim().to_ascii_uppercase();
    format!("=designated => identifier \"{APP_BUNDLE_ID}\" and certificate leaf = H\"{upper}\"")
}

pub fn is_valid_sha1(candidate: &str) -> bool {
    let trimmed = candidate.trim();
    trimmed.len() == 40 && trimmed.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn parse_identity_sha1(
    output: &str,
    common_name: &str,
    require_trusted: bool,
) -> Option<String> {
    let quoted_name = format!("\"{common_name}\"");
    for raw_line in output.lines() {
        let line = raw_line.trim();
        if !line.contains(&quoted_name) {
            continue;
        }
        if require_trusted && (line.contains("CSSMERR_TP_") || line.contains("(CSSMERR_")) {
            continue;
        }
        for token in line.split_whitespace() {
            if is_valid_sha1(token) {
                return Some(token.to_ascii_uppercase());
            }
        }
    }
    None
}

pub fn parse_codesign_authority(output: &str) -> (Vec<String>, bool) {
    let mut authorities = Vec::new();
    let mut is_adhoc = false;
    for raw_line in output.lines() {
        let line = raw_line.trim();
        if let Some(rest) = line.strip_prefix("Authority=") {
            authorities.push(rest.to_string());
        } else if line.starts_with("Signature=adhoc") || line == "Signature=adhoc" {
            is_adhoc = true;
        }
    }
    (authorities, is_adhoc)
}

pub fn resolve_current_app_bundle_path() -> String {
    if let Ok(exe) = std::env::current_exe() {
        for ancestor in exe.ancestors() {
            if ancestor
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
            {
                return ancestor.to_string_lossy().into_owned();
            }
        }
    }
    DEFAULT_APP_PATH.to_string()
}

pub fn is_managed_by_homebrew(app_path: &str) -> bool {
    let under_applications = app_path.starts_with("/Applications/")
        || std::env::var_os("HOME")
            .map(PathBuf::from)
            .is_some_and(|h| app_path.starts_with(&*h.join("Applications").to_string_lossy()));
    if !under_applications {
        return false;
    }
    Path::new("/opt/homebrew/Caskroom/sillicon").exists()
        || Path::new("/usr/local/Caskroom/sillicon").exists()
}

pub fn default_login_keychain_path() -> String {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/Users/tauri"));
    home.join("Library/Keychains/login.keychain-db")
        .to_string_lossy()
        .into_owned()
}

pub fn recognized_certificate_names() -> Vec<&'static str> {
    let mut names = Vec::with_capacity(1 + LEGACY_CERT_COMMON_NAMES.len());
    names.push(CERT_COMMON_NAME);
    names.extend_from_slice(LEGACY_CERT_COMMON_NAMES);
    names
}

pub fn find_local_signing_identity(
    keychain_path: Option<&str>,
    require_trusted: bool,
    executor: &dyn CommandExecutor,
) -> Option<LocalSigningIdentity> {
    let mut args = vec!["find-identity"];
    if require_trusted {
        args.push("-v");
    }
    args.push("-p");
    args.push("codesigning");
    if let Some(kc) = keychain_path
        && !kc.trim().is_empty()
    {
        args.push(kc);
    }

    let res = executor.run("/usr/bin/security", &args).ok()?;
    if res.exit_code != 0 {
        return None;
    }
    for name in recognized_certificate_names() {
        if let Some(sha1) = parse_identity_sha1(&res.output, name, require_trusted) {
            return Some(LocalSigningIdentity {
                sha1,
                common_name: name.to_string(),
            });
        }
    }
    None
}

fn check_app_writable(path: &Path) -> bool {
    if !path.is_dir() {
        return false;
    }
    let contents = path.join("Contents");
    let probe_dir = if contents.is_dir() { contents } else { path.to_path_buf() };
    let pid = std::process::id();
    let probe = probe_dir.join(format!(".sillicon-write-probe-{pid}"));
    match OpenOptions::new().write(true).create_new(true).open(&probe) {
        Ok(_) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

pub fn inspect_status(
    app_path: &str,
    keychain_path: Option<&str>,
    require_trusted: bool,
    executor: &dyn CommandExecutor,
) -> LocalSigningStatusSnapshot {
    let identity = find_local_signing_identity(keychain_path, require_trusted, executor);
    let path = Path::new(app_path);
    let exists = fs::symlink_metadata(path).is_ok_and(|m| m.is_dir());
    let is_writable = exists && check_app_writable(path);

    let recognized = recognized_certificate_names();
    let mut summary = if exists { "unsigned" } else { "not found" }.to_string();
    let mut signed_with_local = false;

    if exists
        && let Ok(sig_res) = executor.run("/usr/bin/codesign", &["-dvv", app_path])
        && sig_res.exit_code == 0
    {
        let (authorities, is_adhoc) = parse_codesign_authority(&sig_res.output);
        if let Some(matched) = authorities
            .iter()
            .find(|auth| recognized.iter().any(|r| auth.as_str() == *r))
        {
            signed_with_local = true;
            summary = matched.clone();
        } else if let Some(first) = authorities.first() {
            summary = first.clone();
        } else if is_adhoc {
            summary = "ad-hoc".to_string();
        } else {
            summary = "signed".to_string();
        }
    }

    let state = match &identity {
        Some(id) if signed_with_local => LocalSigningState::Active {
            sha1: id.sha1.clone(),
        },
        Some(id) => LocalSigningState::CertificateReadyNeedsResign {
            sha1: id.sha1.clone(),
        },
        None => LocalSigningState::NotConfigured,
    };

    LocalSigningStatusSnapshot {
        state,
        identity_sha1: identity.map(|i| i.sha1),
        app_path: app_path.to_string(),
        app_signature_summary: summary,
        is_app_signed_with_local_cert: signed_with_local,
        is_app_writable: is_writable,
    }
}

pub fn setup_local_certificate(
    keychain_path: &str,
    trust_for_code_signing: bool,
    executor: &dyn CommandExecutor,
) -> Result<LocalSigningIdentity, LocalSigningError> {
    if let Some(existing) =
        find_local_signing_identity(Some(keychain_path), trust_for_code_signing, executor)
    {
        return Ok(existing);
    }

    let temp_dir = TempDirGuard::create("sillicon-local-cert")?;
    let config_path = temp_dir.path.join("openssl.cnf");
    let key_path = temp_dir.path.join("local-signer.key");
    let cert_path = temp_dir.path.join("local-signer.cer");
    let p12_path = temp_dir.path.join("local-signer.p12");
    let pass_file_path = temp_dir.path.join("p12-pass.txt");

    let openssl_cfg = format!(
        "[ req ]\n\
         default_bits = 2048\n\
         prompt = no\n\
         default_md = sha256\n\
         distinguished_name = dn\n\
         x509_extensions = v3_codesign\n\
         \n\
         [ dn ]\n\
         CN = {CERT_COMMON_NAME}\n\
         O = {ORG_NAME}\n\
         \n\
         [ v3_codesign ]\n\
         basicConstraints = critical, CA:FALSE\n\
         keyUsage = critical, digitalSignature\n\
         extendedKeyUsage = critical, codeSigning\n\
         subjectKeyIdentifier = hash\n"
    );
    fs::write(&config_path, openssl_cfg.as_bytes())
        .map_err(|e| LocalSigningError::Io(e.to_string()))?;

    let cfg_str = config_path.to_string_lossy();
    let key_str = key_path.to_string_lossy();
    let cert_str = cert_path.to_string_lossy();
    let p12_str = p12_path.to_string_lossy();
    let pass_str = pass_file_path.to_string_lossy();

    let req_res = executor.run(
        "/usr/bin/openssl",
        &[
            "req",
            "-x509",
            "-newkey",
            "rsa:2048",
            "-nodes",
            "-sha256",
            "-days",
            "3650",
            "-config",
            &cfg_str,
            "-keyout",
            &key_str,
            "-out",
            &cert_str,
        ],
    )?;
    if req_res.exit_code != 0 {
        return Err(LocalSigningError::OpensslFailed(condensed_tail(&req_res.output)));
    }

    let password = random_hex_16_bytes()?;
    write_secret_file_0600(&pass_file_path, format!("{password}\n").as_bytes())?;

    let passout_arg = format!("file:{pass_str}");
    let pkcs_res = executor.run(
        "/usr/bin/openssl",
        &[
            "pkcs12",
            "-export",
            "-inkey",
            &key_str,
            "-in",
            &cert_str,
            "-out",
            &p12_str,
            "-passout",
            &passout_arg,
        ],
    )?;
    if pkcs_res.exit_code != 0 {
        return Err(LocalSigningError::OpensslFailed(condensed_tail(&pkcs_res.output)));
    }

    let import_res = executor.run(
        "/usr/bin/security",
        &[
            "import",
            &p12_str,
            "-k",
            keychain_path,
            "-P",
            &password,
            "-T",
            "/usr/bin/codesign",
            "-T",
            "/usr/bin/security",
        ],
    )?;
    if import_res.exit_code != 0 {
        return Err(LocalSigningError::KeychainImportFailed(condensed_tail(
            &import_res.output,
        )));
    }

    if trust_for_code_signing {
        let trust_res = executor.run(
            "/usr/bin/security",
            &[
                "add-trusted-cert",
                "-r",
                "trustRoot",
                "-p",
                "codeSign",
                "-k",
                keychain_path,
                &cert_str,
            ],
        )?;
        if trust_res.exit_code != 0 {
            return Err(LocalSigningError::TrustSetupFailed(condensed_tail(
                &trust_res.output,
            )));
        }
    }

    find_local_signing_identity(Some(keychain_path), trust_for_code_signing, executor)
        .ok_or(LocalSigningError::CertificateNotFound)
}

pub fn resign_app(
    app_path: &str,
    identity_sha1: Option<&str>,
    keychain_path: Option<&str>,
    executor: &dyn CommandExecutor,
) -> Result<(), LocalSigningError> {
    let app = Path::new(app_path);
    let meta = fs::symlink_metadata(app)
        .map_err(|_| LocalSigningError::InvalidAppPath(app_path.to_string()))?;
    if !meta.is_dir() || !app_path.ends_with(".app") {
        return Err(LocalSigningError::InvalidAppPath(app_path.to_string()));
    }
    if !check_app_writable(app) {
        return Err(LocalSigningError::AppNotWritable(app_path.to_string()));
    }

    let resolved_sha1 = match identity_sha1 {
        Some(raw) if is_valid_sha1(raw) => raw.trim().to_ascii_uppercase(),
        _ => find_local_signing_identity(keychain_path, true, executor)
            .ok_or(LocalSigningError::CertificateNotFound)?
            .sha1,
    };

    let temp_dir = TempDirGuard::create("sillicon-resign")?;
    let ent_path = temp_dir.path.join("entitlements.plist");
    let extracted = executor
        .run("/usr/bin/codesign", &["-d", "--entitlements", "-", "--xml", app_path])
        .ok();

    let mut has_entitlements = false;
    if let Some(res) = extracted
        && res.exit_code == 0
        && let Some(start) = res.output.find("<?xml")
        && res.output[start..].contains("</plist>")
    {
        fs::write(&ent_path, res.output[start..].as_bytes())
            .map_err(|e| LocalSigningError::Io(e.to_string()))?;
        has_entitlements = true;
    }

    let _ = executor.run("/usr/bin/xattr", &["-cr", app_path]);

    let nested_targets: &[(&str, Option<&str>)] = &[
        (
            "Contents/Frameworks/Sparkle.framework/Versions/B/Autoupdate",
            None,
        ),
        (
            "Contents/Frameworks/Sparkle.framework/Versions/B/Updater.app",
            None,
        ),
        (
            "Contents/Frameworks/Sparkle.framework/Versions/B/XPCServices/Downloader.xpc",
            None,
        ),
        (
            "Contents/Frameworks/Sparkle.framework/Versions/B/XPCServices/Installer.xpc",
            None,
        ),
        ("Contents/Frameworks/Sparkle.framework", None),
        ("Contents/MacOS/sillicon-agent", Some(AGENT_BUNDLE_ID)),
        ("Contents/MacOS/sillicon-cli", Some(CLI_BUNDLE_ID)),
    ];

    for (rel, explicit_id) in nested_targets {
        let target = app.join(rel);
        if !target.exists() {
            continue;
        }
        let target_str = target.to_string_lossy();
        let mut args = vec!["--force", "--sign", &resolved_sha1];
        if let Some(id) = explicit_id {
            args.push("-i");
            args.push(id);
        }
        if let Some(kc) = keychain_path
            && !kc.trim().is_empty()
        {
            args.push("--keychain");
            args.push(kc);
        }
        args.push(&target_str);

        let res = executor.run("/usr/bin/codesign", &args)?;
        if res.exit_code != 0 {
            return Err(LocalSigningError::CodesignFailed(format!(
                "{rel}: {}",
                condensed_tail(&res.output)
            )));
        }
    }

    let req_str = designated_requirement(&resolved_sha1);
    let ent_str = ent_path.to_string_lossy();
    let mut outer_args = vec![
        "--force",
        "--sign",
        &resolved_sha1,
        "--requirements",
        &req_str,
    ];
    if has_entitlements {
        outer_args.push("--entitlements");
        outer_args.push(&ent_str);
    }
    if let Some(kc) = keychain_path
        && !kc.trim().is_empty()
    {
        outer_args.push("--keychain");
        outer_args.push(kc);
    }
    outer_args.push(app_path);

    let outer_res = executor.run("/usr/bin/codesign", &outer_args)?;
    if outer_res.exit_code != 0 {
        return Err(LocalSigningError::CodesignFailed(condensed_tail(
            &outer_res.output,
        )));
    }

    let verify_res = executor.run(
        "/usr/bin/codesign",
        &["--verify", "--deep", "--strict", "--verbose=2", app_path],
    )?;
    if verify_res.exit_code != 0 {
        return Err(LocalSigningError::VerificationFailed(condensed_tail(
            &verify_res.output,
        )));
    }

    Ok(())
}

pub fn remove_local_certificate(
    keychain_path: &str,
    executor: &dyn CommandExecutor,
) -> Result<(), LocalSigningError> {
    let existing = find_local_signing_identity(Some(keychain_path), false, executor)
        .ok_or(LocalSigningError::CertificateNotFound)?;
    let res = executor.run(
        "/usr/bin/security",
        &["delete-certificate", "-Z", &existing.sha1, keychain_path],
    )?;
    if res.exit_code != 0 {
        return Err(LocalSigningError::RemoveFailed(condensed_tail(&res.output)));
    }
    Ok(())
}

fn write_secret_file_0600(path: &Path, bytes: &[u8]) -> Result<(), LocalSigningError> {
    use std::io::Write;
    let mut opts = OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    opts.mode(0o600);
    let mut file = opts
        .open(path)
        .map_err(|e| LocalSigningError::Io(e.to_string()))?;
    file.write_all(bytes)
        .map_err(|e| LocalSigningError::Io(e.to_string()))
}

fn random_hex_16_bytes() -> Result<String, LocalSigningError> {
    #[cfg(unix)]
    {
        use std::io::Read;
        let mut buf = [0u8; 16];
        let mut f = fs::File::open("/dev/urandom")
            .map_err(|e| LocalSigningError::Io(format!("/dev/urandom: {e}")))?;
        f.read_exact(&mut buf)
            .map_err(|e| LocalSigningError::Io(format!("/dev/urandom: {e}")))?;
        Ok(buf.iter().map(|b| format!("{b:02x}")).collect())
    }
    #[cfg(not(unix))]
    {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(1);
        Ok(format!("{nanos:032x}"))
    }
}

fn condensed_tail(raw: &str) -> String {
    let lines: Vec<&str> = raw
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if lines.is_empty() {
        return "exit code non-zero with no output".to_string();
    }
    let start = lines.len().saturating_sub(4);
    lines[start..].join(" | ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn parses_identity_sha1_and_skips_untrusted_when_required() {
        let output = r#"
  1) AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA "MakeDieOrz Local Signer" (CSSMERR_TP_NOT_TRUSTED)
  2) 0123456789abcdef0123456789abcdef01234567 "MakeDieOrz Local Signer"
"#;
        assert_eq!(
            parse_identity_sha1(output, CERT_COMMON_NAME, true).as_deref(),
            Some("0123456789ABCDEF0123456789ABCDEF01234567")
        );
        assert_eq!(
            parse_identity_sha1(output, CERT_COMMON_NAME, false).as_deref(),
            Some("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA")
        );
        assert_eq!(
            parse_identity_sha1(
                r#"  1) FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF "MacOver Local Signer""#,
                "MacOver Local Signer",
                true
            )
            .as_deref(),
            Some("FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF")
        );
    }

    #[test]
    fn parses_codesign_authorities_and_adhoc_flag() {
        let local_out = "Executable=/Applications/Sillicon.app/Contents/MacOS/sillicon\n\
                         Identifier=app.makedie.Sillicon\n\
                         Authority=MakeDieOrz Local Signer\n";
        let (auths, adhoc) = parse_codesign_authority(local_out);
        assert_eq!(auths, vec!["MakeDieOrz Local Signer".to_string()]);
        assert!(!adhoc);

        let adhoc_out = "Identifier=app.makedie.Sillicon\nSignature=adhoc\n";
        let (auths2, adhoc2) = parse_codesign_authority(adhoc_out);
        assert!(auths2.is_empty());
        assert!(adhoc2);
    }

    #[test]
    fn formats_designated_requirement_uppercase() {
        assert_eq!(
            designated_requirement("0123456789abcdef0123456789abcdef01234567"),
            "=designated => identifier \"app.makedie.Sillicon\" and certificate leaf = H\"0123456789ABCDEF0123456789ABCDEF01234567\""
        );
        assert!(is_valid_sha1("0123456789abcdef0123456789abcdef01234567"));
        assert!(!is_valid_sha1("too-short"));
    }

    #[derive(Debug)]
    struct MockExecutor {
        recorded: RefCell<Vec<(String, Vec<String>)>>,
        cert_installed: RefCell<bool>,
        app_signed_local: RefCell<bool>,
    }

    impl MockExecutor {
        fn new() -> Self {
            Self {
                recorded: RefCell::new(Vec::new()),
                cert_installed: RefCell::new(false),
                app_signed_local: RefCell::new(false),
            }
        }
    }

    impl CommandExecutor for MockExecutor {
        fn run(&self, executable_path: &str, arguments: &[&str]) -> Result<CommandOutput, LocalSigningError> {
            self.recorded.borrow_mut().push((
                executable_path.to_string(),
                arguments.iter().map(|s| (*s).to_string()).collect(),
            ));
            match (executable_path, arguments.first().copied()) {
                ("/usr/bin/security", Some("find-identity")) => {
                    let out = if *self.cert_installed.borrow() {
                        "  1) 1111222233334444555566667777888899990000 \"MakeDieOrz Local Signer\"\n"
                    } else {
                        "     0 valid identities found\n"
                    };
                    Ok(CommandOutput {
                        exit_code: 0,
                        output: out.to_string(),
                    })
                }
                ("/usr/bin/security", Some("import")) => {
                    *self.cert_installed.borrow_mut() = true;
                    Ok(CommandOutput {
                        exit_code: 0,
                        output: "1 identity imported.\n".to_string(),
                    })
                }
                ("/usr/bin/security", Some("add-trusted-cert")) => Ok(CommandOutput {
                    exit_code: 0,
                    output: String::new(),
                }),
                ("/usr/bin/security", Some("delete-certificate")) => {
                    *self.cert_installed.borrow_mut() = false;
                    Ok(CommandOutput {
                        exit_code: 0,
                        output: String::new(),
                    })
                }
                ("/usr/bin/codesign", Some("-dvv")) => Ok(CommandOutput {
                    exit_code: 0,
                    output: if *self.app_signed_local.borrow() {
                        "Authority=MakeDieOrz Local Signer\n".to_string()
                    } else {
                        "Signature=adhoc\n".to_string()
                    },
                }),
                ("/usr/bin/codesign", Some("-d")) => Ok(CommandOutput {
                    exit_code: 0,
                    output: "<?xml version=\"1.0\"?>\n<plist version=\"1.0\"><dict/></plist>\n"
                        .to_string(),
                }),
                ("/usr/bin/codesign", Some("--force")) => {
                    *self.app_signed_local.borrow_mut() = true;
                    Ok(CommandOutput {
                        exit_code: 0,
                        output: String::new(),
                    })
                }
                _ => Ok(CommandOutput {
                    exit_code: 0,
                    output: String::new(),
                }),
            }
        }
    }

    #[test]
    fn mock_setup_resign_bottom_up_and_remove_flow() {
        let dir = TempDirGuard::create("sillicon-mock-app").unwrap();
        let app = dir.path.join("Sillicon.app");
        fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        fs::create_dir_all(app.join("Contents/Frameworks/Sparkle.framework/Versions/B/XPCServices/Downloader.xpc")).unwrap();
        fs::write(app.join("Contents/MacOS/sillicon-agent"), b"a").unwrap();
        fs::write(app.join("Contents/MacOS/sillicon-cli"), b"c").unwrap();
        let app_str = app.to_string_lossy().into_owned();

        let exec = MockExecutor::new();
        assert_eq!(
            inspect_status(&app_str, Some("/tmp/test.keychain-db"), true, &exec).state,
            LocalSigningState::NotConfigured
        );

        let id = setup_local_certificate("/tmp/test.keychain-db", true, &exec).unwrap();
        assert_eq!(id.sha1, "1111222233334444555566667777888899990000");

        let pre = inspect_status(&app_str, Some("/tmp/test.keychain-db"), true, &exec);
        assert_eq!(
            pre.state,
            LocalSigningState::CertificateReadyNeedsResign {
                sha1: id.sha1.clone()
            }
        );

        resign_app(&app_str, Some(&id.sha1), Some("/tmp/test.keychain-db"), &exec).unwrap();
        let active = inspect_status(&app_str, Some("/tmp/test.keychain-db"), true, &exec);
        assert!(active.is_app_signed_with_local_cert);
        assert_eq!(
            active.state,
            LocalSigningState::Active {
                sha1: id.sha1.clone()
            }
        );

        // Verify Sparkle XPC signed before Sparkle.framework, and silli-cli before outer .app
        let signed_targets: Vec<String> = exec
            .recorded
            .borrow()
            .iter()
            .filter(|(cmd, args)| cmd == "/usr/bin/codesign" && args.first().map(String::as_str) == Some("--force"))
            .filter_map(|(_, args)| args.last().cloned())
            .collect();
        let xpc_pos = signed_targets.iter().position(|t| t.ends_with("Downloader.xpc")).unwrap();
        let fw_pos = signed_targets.iter().position(|t| t.ends_with("Sparkle.framework")).unwrap();
        let cli_pos = signed_targets.iter().position(|t| t.ends_with("sillicon-cli")).unwrap();
        let app_pos = signed_targets.iter().position(|t| t == &app_str).unwrap();
        assert!(xpc_pos < fw_pos && fw_pos < cli_pos && cli_pos < app_pos);

        remove_local_certificate("/tmp/test.keychain-db", &exec).unwrap();
        assert_eq!(
            inspect_status(&app_str, Some("/tmp/test.keychain-db"), true, &exec).state,
            LocalSigningState::NotConfigured
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn live_isolated_keychain_setup_resign_and_remove_end_to_end() {
        struct KeychainCleanup {
            kc_path: String,
        }
        impl Drop for KeychainCleanup {
            fn drop(&mut self) {
                let _ = Command::new("/usr/bin/security")
                    .args(["delete-keychain", &self.kc_path])
                    .status();
            }
        }

        let work = TempDirGuard::create("sillicon-live-kc").unwrap();
        let kc_path = work.path.join("isolated.keychain-db").to_string_lossy().into_owned();
        let _kc_guard = KeychainCleanup {
            kc_path: kc_path.clone(),
        };

        let create_out = Command::new("/usr/bin/security")
            .args(["create-keychain", "-p", "testpass", &kc_path])
            .output()
            .unwrap();
        assert!(create_out.status.success(), "create-keychain failed: {create_out:?}");

        let unlock_out = Command::new("/usr/bin/security")
            .args(["unlock-keychain", "-p", "testpass", &kc_path])
            .output()
            .unwrap();
        assert!(unlock_out.status.success(), "unlock-keychain failed");

        // Build a minimal real Universal/native dummy .app by copying /usr/bin/true as its binary
        let app_dir = work.path.join("Sillicon.app");
        let macos_dir = app_dir.join("Contents/MacOS");
        fs::create_dir_all(&macos_dir).unwrap();
        fs::copy("/usr/bin/true", macos_dir.join("sillicon")).unwrap();
        fs::copy("/usr/bin/true", macos_dir.join("sillicon-cli")).unwrap();
        fs::write(
            app_dir.join("Contents/Info.plist"),
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>sillicon</string>
<key>CFBundleIdentifier</key><string>app.makedie.Sillicon</string>
<key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>0.1.0</string>
<key>CFBundleVersion</key><string>1</string>
</dict></plist>"#,
        )
        .unwrap();

        let exec = LiveCommandExecutor;
        let id = setup_local_certificate(&kc_path, false, &exec).unwrap();
        assert_eq!(id.common_name, CERT_COMMON_NAME);
        assert!(is_valid_sha1(&id.sha1));

        let app_str = app_dir.to_string_lossy().into_owned();
        resign_app(&app_str, Some(&id.sha1), Some(&kc_path), &exec).unwrap();

        let snap = inspect_status(&app_str, Some(&kc_path), false, &exec);
        assert!(snap.is_app_signed_with_local_cert);
        assert_eq!(snap.app_signature_summary, CERT_COMMON_NAME);
        assert_eq!(
            snap.state,
            LocalSigningState::Active {
                sha1: id.sha1.clone()
            }
        );

        remove_local_certificate(&kc_path, &exec).unwrap();
        let after = find_local_signing_identity(Some(&kc_path), false, &exec);
        assert!(after.is_none());
    }
}
