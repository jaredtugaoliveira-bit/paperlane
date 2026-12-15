//! Built-in updates from GitHub Releases.
//!
//! The app asks the repository's "latest release" endpoint whether a newer version exists.
//! On Windows it can download the release executable, verify its SHA-256 checksum against the
//! matching `.sha256` asset, and hand off to a short PowerShell helper that swaps the running
//! executable once the app exits and starts the new version. On Android and other systems
//! GitHub's release page is opened instead, because those systems require the person to approve
//! each installation themselves.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use egui::Context;
use semver::Version;
use serde_json::Value;
use sha2::{Digest, Sha256};

/// GitHub repository that hosts releases (`owner/name`). A build can point somewhere else with
/// the `PAPERLANE_GITHUB_REPO` environment variable at compile time.
pub const DEFAULT_REPO: &str = "jaredtugaoliveira-bit/paperlane";

/// Version compiled into this executable (from `Cargo.toml`).
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Release asset the Windows x64 updater looks for.
pub const WINDOWS_X64_ASSET: &str = "paperlane-windows-x64.exe";

/// Largest download the updater will accept (plenty for the viewer, bounded for safety).
const MAX_DOWNLOAD_BYTES: u64 = 128 * 1024 * 1024;
const USER_AGENT: &str = concat!("Paperlane/", env!("CARGO_PKG_VERSION"));

pub fn repo() -> &'static str {
    option_env!("PAPERLANE_GITHUB_REPO")
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(DEFAULT_REPO)
}

pub fn release_page_url() -> String {
    format!("https://github.com/{}/releases", repo())
}

pub fn current_version() -> Version {
    Version::parse(CURRENT_VERSION).unwrap_or_else(|_| Version::new(0, 0, 0))
}

/// The release asset this platform can install by itself, if any. Only the Windows desktop app
/// replaces itself automatically today.
pub fn expected_asset_name(os: &str, arch: &str) -> Option<&'static str> {
    match (os, arch) {
        ("windows", "x86_64") => Some(WINDOWS_X64_ASSET),
        _ => None,
    }
}

/// Plain-English explanation shown when the app can only open the release page.
pub fn manual_update_note() -> &'static str {
    #[cfg(target_os = "android")]
    {
        "Android asks you to approve each update. Download the new installer from the release page and open it to update Paperlane."
    }
    #[cfg(not(target_os = "android"))]
    {
        "Paperlane can install updates by itself on Windows. On this computer, open the release page to download the newest version."
    }
}

/// Calls GitHub once. When the failure looks like a DNS problem — phones whose system
/// resolver cannot see the name, while the browser still works — asks Android's own
/// resolver through the JNI bridge and retries the request against the address it
/// returns, keeping the original name in the Host header so TLS still verifies.
/// Non-DNS failures and other platforms pass straight through.
fn call_with_dns_fallback(agent: &ureq::Agent, url: &str, accept: &str) -> Result<ureq::Response, ureq::Error> {
    let first = agent.get(url).set("Accept", accept).call();
    let Err(ureq::Error::Transport(ref error)) = first else {
        return first;
    };
    if !looks_like_dns_failure(&error.to_string()) {
        return first;
    }
    #[cfg(target_os = "android")]
    {
        let host = url
            .trim_start_matches("https://")
            .trim_start_matches("http://")
            .split(['/', ':'])
            .next()
            .unwrap_or(url);
        if let Some(address) = crate::android_bridge::resolve_host(host) {
            let fallback_url = url.replacen(host, &address, 1);
            // A phone that resolves the name but silently drops the connection must not
            // hang the check: a stricter agent ends the attempt with a message instead.
            let strict = ureq::AgentBuilder::new()
                .user_agent(USER_AGENT)
                .timeout_connect(Duration::from_secs(6))
                .timeout(Duration::from_secs(12))
                .build();
            let retried = strict
                .get(&fallback_url)
                .set("Accept", accept)
                .set("Host", host)
                .call();
            if retried.is_ok() || !looks_like_dns_failure_result(&retried) {
                return retried;
            }
        }
    }
    // One plain retry after a short pause covers flaky first lookups.
    std::thread::sleep(Duration::from_millis(400));
    agent.get(url).set("Accept", accept).call()
}

/// The whole check runs in a background thread, but a network that accepts the request and
/// then says nothing would still leave the spinner spinning forever. This wrapper gives the
/// check one generous overall deadline (30 seconds); past it the spinner becomes a message.
fn with_deadline<T, F>(work: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(work());
    });
    match rx.recv_timeout(std::time::Duration::from_secs(30)) {
        Ok(result) => result,
        Err(_) => Err(
            "GitHub took too long to answer. Please check the connection and try again, or open the release page."
                .to_owned(),
        ),
    }
}

/// True when ureq's transport text says the name could not be resolved rather than,
/// for example, the connection being refused or timed out.
fn looks_like_dns_failure(text: &str) -> bool {
    let lower = text.to_lowercase();
    lower.contains("dns") || lower.contains("resolve") || lower.contains("lookup")
}

/// True when a whole request result is still a DNS failure (used after the resolver
/// fallback, so a second DNS-shaped failure can try the plain retry as well).
#[cfg(target_os = "android")]
fn looks_like_dns_failure_result(result: &Result<ureq::Response, ureq::Error>) -> bool {
    match result {
        Err(ureq::Error::Transport(error)) => looks_like_dns_failure(&error.to_string()),
        _ => false,
    }
}

fn http_agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .user_agent(USER_AGENT)
        // Phones whose network silently drops a request must still get an answer: the
        // connect and overall limits end the attempt with a message instead of a spinner.
        .timeout_connect(Duration::from_secs(6))
        .timeout(Duration::from_secs(15))
        .build()
}

fn stream_agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .user_agent(USER_AGENT)
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(60))
        .build()
}

fn github_get(agent: &ureq::Agent, url: &str, accept: &str) -> Result<ureq::Response, String> {
    let result = call_with_dns_fallback(agent, url, accept);
    match result {
        Ok(response) => Ok(response),
        Err(ureq::Error::Status(404, _)) => {
            Err("No published release was found on GitHub yet. Please try again later.".to_owned())
        }
        Err(ureq::Error::Status(code @ (403 | 429), _)) => Err(format!(
            "GitHub asked Paperlane to slow down (HTTP {code}). Please try again in a few minutes."
        )),
        Err(ureq::Error::Status(code, _)) if code >= 500 => Err(format!(
            "GitHub is having trouble right now (HTTP {code}). Please try again shortly."
        )),
        Err(ureq::Error::Status(code, _)) => {
            Err(format!("GitHub replied with an unexpected answer (HTTP {code})."))
        }
        Err(ureq::Error::Transport(error)) => Err(describe_transport_error(&error)),
    }
}

/// Turns a transport failure into a plain-English message. The phone's own wording
/// ("dns failed resolve dns name api.github.com:443 ...") stays in the brackets so it can be
/// reported, but the first sentence says what to do about it.
fn describe_transport_error(error: &ureq::Transport) -> String {
    describe_transport_error_string(&error.to_string())
}

/// The wording behind `describe_transport_error`, split out so the tests can check it
/// without building a `ureq::Transport`.
fn describe_transport_error_string(text: &str) -> String {
    let lower = text.to_lowercase();
    if looks_like_dns_failure(text) {
        format!(
            "The phone couldn't find GitHub's address on the network. \
             Check the Wi-Fi or mobile data connection and try again. ({text})"
        )
    } else if lower.contains("timed out") || lower.contains("timeout") {
        format!("GitHub took too long to answer. Please try again. ({text})")
    } else {
        format!("Couldn't reach GitHub. Check your internet connection and try again. ({text})")
    }
}

/// Where the "latest release" JSON is fetched from. The environment override exists so local
/// checks and automated tests can point at a stand-in server.
pub fn latest_release_url() -> String {
    if let Ok(url) = std::env::var("PAPERLANE_UPDATE_API") {
        let trimmed = url.trim();
        if !trimmed.is_empty() {
            return trimmed.to_owned();
        }
    }
    format!("https://api.github.com/repos/{}/releases/latest", repo())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseAsset {
    pub name: String,
    pub download_url: String,
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub version: Version,
    pub tag: String,
    pub title: String,
    pub notes: String,
    pub html_url: String,
    pub published_at: Option<String>,
    pub assets: Vec<ReleaseAsset>,
}

impl ReleaseInfo {
    /// The asset this computer can download and verify automatically.
    pub fn install_asset(&self) -> Option<&ReleaseAsset> {
        let wanted = expected_asset_name(std::env::consts::OS, std::env::consts::ARCH)?;
        self.assets.iter().find(|asset| asset.name == wanted)
    }

    pub fn checksum_url(asset: &ReleaseAsset) -> String {
        format!("{}.sha256", asset.download_url)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CheckOutcome {
    UpToDate { latest: Version },
    Available(ReleaseInfo),
}

/// Accepts tags such as `v0.3.0`, `0.3.0`, `V1.2.0` or `paperlane-v0.3.0`.
pub fn version_from_tag(tag: &str) -> Option<Version> {
    let trimmed = tag.trim();
    let without_prefix = trimmed
        .strip_prefix("paperlane-")
        .or_else(|| trimmed.strip_prefix("Paperlane-"))
        .unwrap_or(trimmed);
    let without_v = without_prefix
        .strip_prefix('v')
        .or_else(|| without_prefix.strip_prefix('V'))
        .unwrap_or(without_prefix);
    Version::parse(without_v).ok()
}

/// Parses the JSON returned by GitHub's "latest release" endpoint.
pub fn parse_latest_release(json: &str) -> Result<ReleaseInfo, String> {
    let value: Value = serde_json::from_str(json)
        .map_err(|_| "GitHub sent an answer Paperlane couldn't read. Please try again.".to_owned())?;
    parse_release_value(&value)
}

fn parse_release_value(value: &Value) -> Result<ReleaseInfo, String> {
    if value.get("message").and_then(Value::as_str) == Some("Not Found") {
        return Err("No published release was found on GitHub yet. Please try again later.".to_owned());
    }
    let tag = value
        .get("tag_name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|tag| !tag.is_empty())
        .ok_or_else(|| "The latest GitHub release has no version tag.".to_owned())?
        .to_owned();
    let version = version_from_tag(&tag).ok_or_else(|| {
        format!("The latest GitHub release is tagged \"{tag}\", which isn't a version number Paperlane understands.")
    })?;
    let html_url = value
        .get("html_url")
        .and_then(Value::as_str)
        .filter(|url| url.starts_with("https://"))
        .map(str::to_owned)
        .unwrap_or_else(release_page_url);
    let title = value
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| format!("Paperlane {version}"));
    let notes = value
        .get("body")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_owned();
    let published_at = value
        .get("published_at")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let mut assets = Vec::new();
    if let Some(list) = value.get("assets").and_then(Value::as_array) {
        for item in list {
            let Some(name) = item.get("name").and_then(Value::as_str) else {
                continue;
            };
            let Some(url) = item.get("browser_download_url").and_then(Value::as_str) else {
                continue;
            };
            if !(url.starts_with("https://") || url.starts_with("http://127.0.0.1") || url.starts_with("http://localhost")) {
                continue;
            }
            assets.push(ReleaseAsset {
                name: name.to_owned(),
                download_url: url.to_owned(),
                size: item.get("size").and_then(Value::as_u64).unwrap_or(0),
            });
        }
    }
    Ok(ReleaseInfo {
        version,
        tag,
        title,
        notes,
        html_url,
        published_at,
        assets,
    })
}

/// Asks GitHub for the latest release and compares it with `current`, under one overall
/// deadline: a network that accepts the request and then says nothing must still end with a
/// message instead of a spinner that never stops.
pub fn check_for_update(current: &Version) -> Result<CheckOutcome, String> {
    let current = current.clone();
    with_deadline(move || check_for_update_inner(&current))
}

fn check_for_update_inner(current: &Version) -> Result<CheckOutcome, String> {
    let body = fetch_latest_release_json()?;
    let release = parse_latest_release(&body)?;
    if release.version > *current {
        Ok(CheckOutcome::Available(release))
    } else {
        Ok(CheckOutcome::UpToDate {
            latest: release.version,
        })
    }
}

/// Fetches the "latest release" JSON. On Android the request goes through Java's
/// `HttpURLConnection` (the same networking stack the browser uses), because the phone's
/// network accepted ureq's socket and then said nothing — zero data used, spinner forever.
/// Everywhere else, and as a fallback when Java has nothing to say, ureq does the fetching.
fn fetch_latest_release_json() -> Result<String, String> {
    let url = latest_release_url();
    #[cfg(target_os = "android")]
    {
        if let Some(body) = crate::android_bridge::http_get(&url, USER_AGENT, 15) {
            return Ok(body);
        }
    }
    let agent = http_agent();
    let response = github_get(&agent, &url, "application/vnd.github+json")?;
    response
        .into_string()
        .map_err(|_| "GitHub sent an answer Paperlane couldn't read. Please try again.".to_owned())
}

/// Finds the first SHA-256 digest in a checksum file. Both `"<hex>"` and
/// `"<hex>  <file name>"` forms are accepted; a named entry must match `asset_name`.
pub fn parse_checksum(text: &str, asset_name: &str) -> Option<String> {
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(digest) = parts.next() else {
            continue;
        };
        if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        if let Some(name) = parts.next() {
            let name = name.trim_start_matches('*');
            if !name.eq_ignore_ascii_case(asset_name) {
                continue;
            }
        }
        return Some(digest.to_ascii_lowercase());
    }
    None
}

#[cfg(test)]
fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedUpdate {
    pub version: Version,
    pub path: PathBuf,
    pub sha256: String,
    pub size: u64,
}

/// Downloads the checksum file that sits beside the release asset.
pub fn fetch_expected_checksum(asset: &ReleaseAsset) -> Result<String, String> {
    let agent = http_agent();
    let url = ReleaseInfo::checksum_url(asset);
    let response = match agent.get(&url).set("Accept", "text/plain, */*").call() {
        Ok(response) => response,
        Err(ureq::Error::Status(404, _)) => {
            return Err("This release doesn't include a checksum, so Paperlane won't install it automatically.".to_owned())
        }
        Err(ureq::Error::Status(code, _)) => {
            return Err(format!("Couldn't download the update's checksum (HTTP {code})."))
        }
        Err(ureq::Error::Transport(error)) => {
            return Err(format!("Couldn't reach GitHub to fetch the update checksum. ({error})"))
        }
    };
    let mut text = String::new();
    response
        .into_reader()
        .take(8192)
        .read_to_string(&mut text)
        .map_err(|_| "Couldn't read the update's checksum file.".to_owned())?;
    parse_checksum(&text, &asset.name).ok_or_else(|| {
        "The update's checksum file didn't contain a valid SHA-256 for this download.".to_owned()
    })
}

/// Downloads `asset` into `dir`, checks its SHA-256 against the release's checksum file, and
/// only then keeps the file as an executable waiting to be installed.
pub fn download_and_verify(
    release: &ReleaseInfo,
    asset: &ReleaseAsset,
    dir: &Path,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<PreparedUpdate, String> {
    let expected = fetch_expected_checksum(asset)?;
    fs::create_dir_all(dir).map_err(|error| format!("Couldn't prepare the updates folder: {error}"))?;
    let safe_asset: String = asset
        .name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' })
        .collect();
    let final_path = dir.join(format!("paperlane-{}-{safe_asset}", release.version));
    let part_path = dir.join(format!("paperlane-{}-{safe_asset}.part", release.version));
    let _ = fs::remove_file(&part_path);

    let agent = stream_agent();
    let response = github_get(&agent, &asset.download_url, "application/octet-stream")?;
    let total = response
        .header("Content-Length")
        .and_then(|value| value.trim().parse::<u64>().ok())
        .or(if asset.size > 0 { Some(asset.size) } else { None });
    let mut reader = response.into_reader();
    let mut file = File::create(&part_path).map_err(|error| format!("Couldn't save the update: {error}"))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];
    let mut received: u64 = 0;
    let mut last_report = Instant::now();
    progress(0, total);
    loop {
        let read = match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => read,
            Err(error) => {
                let _ = fs::remove_file(&part_path);
                return Err(format!("The update download was interrupted: {error}"));
            }
        };
        received += read as u64;
        if received > MAX_DOWNLOAD_BYTES {
            let _ = fs::remove_file(&part_path);
            return Err("The update file is larger than Paperlane expects, so it was not installed.".to_owned());
        }
        hasher.update(&buffer[..read]);
        if let Err(error) = file.write_all(&buffer[..read]) {
            let _ = fs::remove_file(&part_path);
            return Err(format!("Couldn't save the update: {error}"));
        }
        if last_report.elapsed() >= Duration::from_millis(80) {
            progress(received, total);
            last_report = Instant::now();
        }
    }
    drop(file);
    progress(received, total);

    let actual = hasher.finalize();
    let actual_hex: String = actual.iter().map(|byte| format!("{byte:02x}")).collect();
    if actual_hex != expected {
        let _ = fs::remove_file(&part_path);
        return Err(
            "The downloaded update didn't match its checksum, so it was deleted. Please try again or download it from the release page."
                .to_owned(),
        );
    }
    if final_path.exists() {
        let _ = fs::remove_file(&final_path);
    }
    fs::rename(&part_path, &final_path).map_err(|error| {
        let _ = fs::remove_file(&part_path);
        format!("Couldn't finish saving the update: {error}")
    })?;
    Ok(PreparedUpdate {
        version: release.version.clone(),
        path: final_path,
        sha256: actual_hex,
        size: received,
    })
}

/// Picks this computer's asset from `release` and downloads it.
pub fn prepare_update(
    release: &ReleaseInfo,
    dir: &Path,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<PreparedUpdate, String> {
    let asset = release
        .install_asset()
        .ok_or_else(|| manual_update_note().to_owned())?;
    download_and_verify(release, asset, dir, progress)
}

/// Folder where downloaded updates wait to be installed.
pub fn updates_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("PAPERLANE_UPDATE_DIR") {
        if !dir.trim().is_empty() {
            return PathBuf::from(dir);
        }
    }
    #[cfg(target_os = "windows")]
    {
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            if !local.trim().is_empty() {
                return PathBuf::from(local).join("Paperlane").join("updates");
            }
        }
    }
    std::env::temp_dir().join("paperlane-updates")
}

fn powershell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

/// The small PowerShell helper that waits for the running Paperlane to exit, copies the verified
/// executable over it, deletes the downloaded copy and starts the new version.
fn install_helper_script(old_exe: &Path, new_exe: &Path, wait_pid: u32) -> String {
    let old = powershell_quote(&old_exe.to_string_lossy());
    let new = powershell_quote(&new_exe.to_string_lossy());
    format!(
        "$ErrorActionPreference = 'SilentlyContinue'\n\
         $old = {old}\n\
         $new = {new}\n\
         $targetPid = {wait_pid}\n\
         try {{ Wait-Process -Id $targetPid -Timeout 90 -ErrorAction SilentlyContinue }} catch {{}}\n\
         $copied = $false\n\
         for ($i = 0; $i -lt 120; $i++) {{\n\
           try {{\n\
             Copy-Item -LiteralPath $new -Destination $old -Force -ErrorAction Stop\n\
             $copied = $true\n\
             break\n\
           }} catch {{ Start-Sleep -Milliseconds 500 }}\n\
         }}\n\
         if ($copied) {{ Remove-Item -LiteralPath $new -Force -ErrorAction SilentlyContinue }}\n\
         Start-Process -FilePath $old\n"
    )
}

/// PowerShell's `-EncodedCommand` takes UTF-16LE text encoded as base64.
fn encode_powershell(script: &str) -> String {
    let bytes: Vec<u8> = script.encode_utf16().flat_map(|unit| unit.to_le_bytes()).collect();
    base64_encode(&bytes)
}

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        out.push(if chunk.len() > 1 { TABLE[((triple >> 6) & 0x3f) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[(triple & 0x3f) as usize] as char } else { '=' });
    }
    out
}

/// Starts the helper that replaces `old_exe` with `new_exe` after process `wait_pid` exits.
/// Windows only; other systems open the release page instead.
pub fn spawn_install_helper(old_exe: &Path, new_exe: &Path, wait_pid: u32) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let script = install_helper_script(old_exe, new_exe, wait_pid);
        let encoded = encode_powershell(&script);
        Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-WindowStyle",
                "Hidden",
                "-EncodedCommand",
                &encoded,
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|error| format!("Couldn't start the update helper: {error}"))?;
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (old_exe, new_exe, wait_pid);
        Err("Automatic install is available in the Windows app.".to_owned())
    }
}

/// Starts the helper for the currently running executable.
pub fn start_install(prepared: &PreparedUpdate) -> Result<(), String> {
    if !prepared.path.is_file() {
        return Err("The downloaded update file has gone missing. Please download it again.".to_owned());
    }
    let current = std::env::current_exe()
        .map_err(|error| format!("Couldn't find where Paperlane is installed: {error}"))?;
    #[cfg(target_os = "windows")]
    {
        if !current
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.eq_ignore_ascii_case("exe"))
            .unwrap_or(false)
        {
            return Err("Automatic install is only available for the Paperlane desktop app.".to_owned());
        }
    }
    spawn_install_helper(&current, &prepared.path, std::process::id())
}

/// Opens an https link in the computer's or phone's browser.
pub fn open_url(url: &str) -> Result<(), String> {
    if !url.starts_with("https://") {
        return Err("Paperlane only opens secure web links.".to_owned());
    }
    #[cfg(target_os = "android")]
    {
        crate::android_bridge::open_url(url);
        Ok(())
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        Command::new("cmd")
            .args(["/C", "start", "", url])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map(|_| ())
            .map_err(|error| format!("Couldn't open the release page: {error}"))
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(url)
            .spawn()
            .map(|_| ())
            .map_err(|error| format!("Couldn't open the release page: {error}"))
    }
    #[cfg(all(unix, not(target_os = "macos"), not(target_os = "android")))]
    {
        Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map(|_| ())
            .map_err(|error| format!("Couldn't open the release page: {error}"))
    }
}

// ---------------------------------------------------------------------------
// Background update manager used by the app
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum UpdatePhase {
    /// Nothing checked yet (or a silent background check failed and will be retried on open).
    Idle,
    Checking {
        manual: bool,
    },
    UpToDate {
        latest: Version,
    },
    Available {
        release: ReleaseInfo,
    },
    Downloading {
        release: ReleaseInfo,
        received: u64,
        total: Option<u64>,
    },
    Ready {
        release: ReleaseInfo,
        prepared: PreparedUpdate,
    },
    Installing,
    Failed {
        title: &'static str,
        message: String,
        manual: bool,
    },
}

pub enum UpdateEvent {
    CheckFinished {
        manual: bool,
        result: Result<CheckOutcome, String>,
    },
    DownloadProgress {
        received: u64,
        total: Option<u64>,
    },
    DownloadFinished {
        result: Result<(ReleaseInfo, PreparedUpdate), String>,
    },
}

/// Owns the update state machine and its background worker channel.
pub struct UpdateManager {
    pub phase: UpdatePhase,
    pub dialog_open: bool,
    pub auto_check: bool,
    rx: Option<Receiver<UpdateEvent>>,
    auto_check_started: bool,
    started: Instant,
    pending_notice: Option<Version>,
    auto_download: bool,
}

impl UpdateManager {
    pub fn new(auto_check: bool) -> Self {
        let auto_download = std::env::var("PAPERLANE_UPDATE_AUTODOWNLOAD")
            .map(|value| matches!(value.trim(), "1" | "true" | "yes"))
            .unwrap_or(false);
        Self {
            phase: UpdatePhase::Idle,
            dialog_open: false,
            auto_check,
            rx: None,
            auto_check_started: false,
            started: Instant::now(),
            pending_notice: None,
            auto_download,
        }
    }

    /// True while a check, download or installation hand-off is in progress.
    pub fn busy(&self) -> bool {
        matches!(
            self.phase,
            UpdatePhase::Checking { .. } | UpdatePhase::Downloading { .. } | UpdatePhase::Installing
        )
    }

    /// True when a verified update is waiting to be installed.
    pub fn ready(&self) -> bool {
        matches!(self.phase, UpdatePhase::Ready { .. })
    }

    /// True when a newer version is known (available, downloading or ready).
    pub fn has_update(&self) -> bool {
        matches!(
            self.phase,
            UpdatePhase::Available { .. } | UpdatePhase::Downloading { .. } | UpdatePhase::Ready { .. }
        )
    }

    /// Version of the update on offer, if any.
    pub fn available_version(&self) -> Option<&Version> {
        match &self.phase {
            UpdatePhase::Available { release }
            | UpdatePhase::Downloading { release, .. }
            | UpdatePhase::Ready { release, .. } => Some(&release.version),
            _ => None,
        }
    }

    /// Opens the Updates dialog and checks straight away if nothing has been checked yet.
    pub fn open_dialog(&mut self, ctx: &Context) {
        self.dialog_open = true;
        if matches!(self.phase, UpdatePhase::Idle) {
            self.start_check(ctx, true);
        }
    }

    /// Starts a background check. Manual checks show their result (including errors) in the dialog;
    /// silent start-up checks only speak up when an update is found.
    pub fn start_check(&mut self, ctx: &Context, manual: bool) {
        if self.busy() {
            return;
        }
        self.phase = UpdatePhase::Checking { manual };
        self.pending_notice = None;
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        let ctx = ctx.clone();
        thread::spawn(move || {
            let result = check_for_update(&current_version());
            let _ = tx.send(UpdateEvent::CheckFinished { manual, result });
            ctx.request_repaint();
        });
    }

    /// Downloads and verifies this computer's installer for `release` in the background.
    pub fn start_download(&mut self, ctx: &Context, release: ReleaseInfo) {
        if self.busy() {
            return;
        }
        let total = release.install_asset().map(|asset| asset.size).filter(|size| *size > 0);
        self.phase = UpdatePhase::Downloading {
            release: release.clone(),
            received: 0,
            total,
        };
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        let ctx = ctx.clone();
        let dir = updates_dir();
        thread::spawn(move || {
            let mut progress = |received: u64, total: Option<u64>| {
                let _ = tx.send(UpdateEvent::DownloadProgress { received, total });
                ctx.request_repaint();
            };
            let result = prepare_update(&release, &dir, &mut progress).map(|prepared| (release, prepared));
            let _ = tx.send(UpdateEvent::DownloadFinished { result });
            ctx.request_repaint();
        });
    }

    /// Applies one event from the background worker. Exposed for tests.
    pub fn handle_event(&mut self, ctx: &Context, event: UpdateEvent) {
        match event {
            UpdateEvent::CheckFinished { manual, result } => match result {
                Ok(CheckOutcome::UpToDate { latest }) => {
                    self.phase = UpdatePhase::UpToDate { latest };
                }
                Ok(CheckOutcome::Available(release)) => {
                    self.pending_notice = Some(release.version.clone());
                    self.phase = UpdatePhase::Available {
                        release: release.clone(),
                    };
                    if self.auto_download {
                        self.start_download(ctx, release);
                    }
                }
                Err(message) => {
                    self.phase = if manual {
                        UpdatePhase::Failed {
                            title: "Couldn't check for updates",
                            message,
                            manual: true,
                        }
                    } else {
                        // A quiet start-up check shouldn't leave an error badge in the toolbar.
                        UpdatePhase::Idle
                    };
                }
            },
            UpdateEvent::DownloadProgress { received, total } => {
                if let UpdatePhase::Downloading {
                    release,
                    received: current,
                    total: current_total,
                } = &mut self.phase
                {
                    if received >= *current || total.is_some() {
                        *current = received;
                        if total.is_some() {
                            *current_total = total;
                        }
                    }
                    let _ = release;
                }
            }
            UpdateEvent::DownloadFinished { result } => match result {
                Ok((release, prepared)) => {
                    self.phase = UpdatePhase::Ready { release, prepared };
                }
                Err(message) => {
                    self.phase = UpdatePhase::Failed {
                        title: "The update didn't finish",
                        message,
                        manual: true,
                    };
                }
            },
        }
    }

    /// Advances the state machine: starts the quiet start-up check when due and drains worker
    /// events. Cheap to call every frame.
    pub fn tick(&mut self, ctx: &Context) {
        if self.auto_check
            && !self.auto_check_started
            && self.phase == UpdatePhase::Idle
            && self.started.elapsed() >= Duration::from_millis(1200)
        {
            self.auto_check_started = true;
            self.start_check(ctx, false);
        }

        let mut events = Vec::new();
        let mut disconnected = false;
        if let Some(rx) = &self.rx {
            loop {
                match rx.try_recv() {
                    Ok(event) => events.push(event),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
        }
        for event in events {
            self.handle_event(ctx, event);
        }
        if disconnected && !self.busy() {
            self.rx = None;
        }

        if self.busy() {
            ctx.request_repaint_after(Duration::from_millis(60));
        }
    }

    /// Returns the newly available version once, so the app can show a toast.
    pub fn take_notice(&mut self) -> Option<Version> {
        self.pending_notice.take()
    }

    /// Starts the helper that swaps the executable, then returns. The app should close right
    /// after this succeeds so the helper can replace the file and relaunch it.
    pub fn begin_install(&mut self) -> Result<(), String> {
        let UpdatePhase::Ready { prepared, .. } = &self.phase else {
            return Err("No verified update is ready to install.".to_owned());
        };
        start_install(prepared)?;
        self.phase = UpdatePhase::Installing;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    const SAMPLE_JSON: &str = r###"{
        "tag_name": "v0.3.0",
        "name": "Paperlane 0.3.0",
        "body": "## Highlights\n- Faster updates\n- Sharper text",
        "html_url": "https://github.com/jaredtugaoliveira-bit/paperlane/releases/tag/v0.3.0",
        "published_at": "2026-12-15T02:00:00Z",
        "assets": [
            {"name": "Paperlane-android.apk", "browser_download_url": "https://example.invalid/Paperlane-android.apk", "size": 24000000},
            {"name": "paperlane-windows-x64.exe.sha256", "browser_download_url": "https://example.invalid/paperlane-windows-x64.exe.sha256", "size": 90},
            {"name": "paperlane-windows-x64.exe", "browser_download_url": "https://example.invalid/paperlane-windows-x64.exe", "size": 20000000}
        ]
    }"###;

    #[test]
    fn version_tags_accept_common_shapes() {
        assert_eq!(version_from_tag("v0.3.0"), Some(Version::new(0, 3, 0)));
        assert_eq!(version_from_tag("0.3.0"), Some(Version::new(0, 3, 0)));
        assert_eq!(version_from_tag("V1.2.3"), Some(Version::new(1, 2, 3)));
        assert_eq!(version_from_tag("paperlane-v0.2.1"), Some(Version::new(0, 2, 1)));
        assert_eq!(version_from_tag("latest"), None);
    }

    #[test]
    fn release_json_parses_title_notes_and_assets() {
        let release = parse_latest_release(SAMPLE_JSON).unwrap();
        assert_eq!(release.version, Version::new(0, 3, 0));
        assert_eq!(release.tag, "v0.3.0");
        assert_eq!(release.title, "Paperlane 0.3.0");
        assert!(release.notes.contains("Faster updates"));
        assert_eq!(release.assets.len(), 3);
        let exe = release.assets.iter().find(|a| a.name == WINDOWS_X64_ASSET).unwrap();
        assert_eq!(ReleaseInfo::checksum_url(exe), "https://example.invalid/paperlane-windows-x64.exe.sha256");
        if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
            assert_eq!(release.install_asset().unwrap().name, WINDOWS_X64_ASSET);
        }
        assert_eq!(expected_asset_name("windows", "x86_64"), Some(WINDOWS_X64_ASSET));
        assert_eq!(expected_asset_name("android", "aarch64"), None);
    }

    #[test]
    fn missing_release_and_bad_json_give_readable_errors() {
        let not_found = parse_latest_release(r#"{"message":"Not Found"}"#).unwrap_err();
        assert!(not_found.contains("No published release"));
        let bad = parse_latest_release("<html>oops</html>").unwrap_err();
        assert!(bad.contains("couldn't read"));
        let non_version = parse_latest_release(r#"{"tag_name":"nightly","assets":[]}"#).unwrap_err();
        assert!(non_version.contains("isn't a version number"));
        let insecure = parse_latest_release(
            r#"{"tag_name":"v0.3.0","assets":[{"name":"paperlane-windows-x64.exe","browser_download_url":"http://evil.example/x.exe","size":1}]}"#,
        )
        .unwrap();
        assert!(insecure.assets.is_empty(), "plain http assets must be ignored");
    }

    #[test]
    fn dns_failure_wording_is_recognised_and_explained_plainly() {
        assert!(looks_like_dns_failure(
            "dns failed resolve dns name api.github.com:443 failed to lookup address information"
        ));
        assert!(looks_like_dns_failure("Failed to resolve host"));
        assert!(!looks_like_dns_failure("connection refused"));
        assert!(!looks_like_dns_failure("timed out"));

        // The phone's exact message becomes a helpful first sentence that keeps the detail.
        let message = describe_transport_error_string(
            "dns failed resolve dns name api.github.com:443 failed to lookup address information",
        );
        assert!(message.starts_with("The phone couldn't find GitHub's address"));
        assert!(message.contains("api.github.com"));
        let timeout = describe_transport_error_string("operation timed out");
        assert!(timeout.starts_with("GitHub took too long"));
        let other = describe_transport_error_string("connection refused");
        assert!(other.starts_with("Couldn't reach GitHub"));
    }

    #[test]
    fn checksum_parser_accepts_bare_and_named_digests() {
        let digest = "a".repeat(64);
        assert_eq!(parse_checksum(&format!("{digest}\n"), WINDOWS_X64_ASSET), Some(digest.clone()));
        assert_eq!(
            parse_checksum(&format!("{digest}  paperlane-windows-x64.exe\r\n"), WINDOWS_X64_ASSET),
            Some(digest.clone())
        );
        assert_eq!(
            parse_checksum(&format!("{}  other.exe\n{digest} *Paperlane-Windows-X64.exe", "b".repeat(64)), WINDOWS_X64_ASSET),
            Some(digest.clone())
        );
        assert_eq!(parse_checksum("not-a-hash", WINDOWS_X64_ASSET), None);
        assert_eq!(parse_checksum(&format!("{digest}  other.exe"), WINDOWS_X64_ASSET), None);
    }

    #[test]
    fn base64_encoding_matches_known_vectors() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"hello world"), "aGVsbG8gd29ybGQ=");
    }

    #[test]
    fn install_helper_waits_for_exit_quotes_paths_and_relaunches() {
        let old = Path::new(r"C:\Users\Jane O'Neil\AppData\Local\Programs\Paperlane\paperlane.exe");
        let new = Path::new(r"C:\Users\Jane O'Neil\AppData\Local\Paperlane\updates\paperlane-0.3.0-paperlane-windows-x64.exe");
        let script = install_helper_script(old, new, 4321);
        assert!(script.contains("Wait-Process -Id $targetPid -Timeout 90"));
        assert!(script.contains("Copy-Item -LiteralPath $new -Destination $old -Force"));
        assert!(script.contains("Start-Process -FilePath $old"));
        assert!(script.contains(r"'C:\Users\Jane O''Neil\AppData\Local\Programs\Paperlane\paperlane.exe'"));
        let encoded = encode_powershell(&script);
        let decoded = decode_utf16le_base64_for_test(&encoded);
        assert_eq!(decoded, script);
    }

    fn decode_utf16le_base64_for_test(text: &str) -> String {
        let mut bytes = Vec::new();
        let table = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut buffer = 0u32;
        let mut bits = 0u32;
        for byte in text.bytes() {
            if byte == b'=' {
                break;
            }
            let value = table.iter().position(|c| *c == byte).unwrap() as u32;
            buffer = (buffer << 6) | value;
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                bytes.push(((buffer >> bits) & 0xff) as u8);
            }
        }
        let units: Vec<u16> = bytes.chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect();
        String::from_utf16(&units).unwrap()
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn install_helper_waits_then_replaces_relaunches_and_cleans_up() {
        let dir = std::env::temp_dir().join(format!("paperlane helper O'Neil {}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let old = dir.join("paperlane.cmd");
        let new = dir.join("paperlane-0.3.0-paperlane-windows-x64.exe");
        let marker = dir.join("relaunched.txt");
        fs::write(&old, "@echo off\r\necho old> \"%~dp0old-ran.txt\"\r\n").unwrap();
        let new_script = format!("@echo off\r\necho relaunched> \"{}\"\r\n", marker.display());
        fs::write(&new, &new_script).unwrap();

        let mut sleeper = Command::new("powershell.exe")
            .args(["-NoProfile", "-Command", "Start-Sleep -Milliseconds 1300"])
            .spawn()
            .unwrap();
        spawn_install_helper(&old, &new, sleeper.id()).unwrap();

        // While the "running app" is still alive, nothing may be overwritten or deleted.
        thread::sleep(Duration::from_millis(450));
        assert!(new.exists(), "helper must wait for the running process to exit");

        let deadline = Instant::now() + Duration::from_secs(25);
        let mut relaunched = false;
        while Instant::now() < deadline {
            if marker.exists() {
                relaunched = true;
                break;
            }
            thread::sleep(Duration::from_millis(120));
        }
        let _ = sleeper.wait();
        assert!(relaunched, "helper should start the replaced file after copying it");
        assert!(!new.exists(), "the downloaded copy should be deleted after copying");
        assert_eq!(fs::read_to_string(&old).unwrap(), new_script);
        assert!(!dir.join("old-ran.txt").exists(), "the old version must not run again");
        let _ = fs::remove_dir_all(&dir);
    }


    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("paperlane-updater-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Serves several fixed paths on localhost, one connection per request, then exits.
    fn serve_routes(routes: Vec<(String, Vec<u8>)>) -> (String, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let start = Instant::now();
            let mut served = 0usize;
            while served < routes.len() && start.elapsed() < Duration::from_secs(15) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
                        let mut reader = BufReader::new(stream.try_clone().unwrap());
                        let mut request_line = String::new();
                        let _ = reader.read_line(&mut request_line);
                        let path = request_line.split_whitespace().nth(1).unwrap_or("/").to_owned();
                        loop {
                            let mut header = String::new();
                            if reader.read_line(&mut header).unwrap_or(0) == 0 || header == "\r\n" {
                                break;
                            }
                        }
                        if let Some((_, body)) = routes.iter().find(|(route, _)| *route == path) {
                            let header = format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                body.len()
                            );
                            let _ = stream.write_all(header.as_bytes());
                            let _ = stream.write_all(body);
                            let _ = stream.flush();
                            served += 1;
                        } else {
                            let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                        }
                    }
                    Err(ref error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });
        (format!("http://127.0.0.1:{}", addr.port()), handle)
    }

    fn local_release(base: &str, size: usize) -> ReleaseInfo {
        ReleaseInfo {
            version: Version::new(0, 3, 0),
            tag: "v0.3.0".to_owned(),
            title: "Paperlane 0.3.0".to_owned(),
            notes: "## Highlights\n- Faster updates".to_owned(),
            html_url: "https://github.com/jaredtugaoliveira-bit/paperlane/releases/tag/v0.3.0".to_owned(),
            published_at: None,
            assets: vec![ReleaseAsset {
                name: WINDOWS_X64_ASSET.to_owned(),
                download_url: format!("{base}/paperlane-windows-x64.exe"),
                size: size as u64,
            }],
        }
    }

    #[test]
    fn real_download_and_verify_accepts_a_matching_checksum() {
        let payload = b"pretend this is the next Paperlane executable".repeat(2000);
        let digest = sha256_hex(&payload);
        let (base, server) = serve_routes(vec![
            (
                "/paperlane-windows-x64.exe.sha256".to_owned(),
                format!("{digest}  paperlane-windows-x64.exe\n").into_bytes(),
            ),
            ("/paperlane-windows-x64.exe".to_owned(), payload.clone()),
        ]);
        let release = local_release(&base, payload.len());
        let dir = temp_dir("real-ok");
        let mut reports = Vec::new();
        let mut progress = |received: u64, total: Option<u64>| reports.push((received, total));
        let prepared = download_and_verify(&release, &release.assets[0], &dir, &mut progress).unwrap();
        server.join().unwrap();
        assert_eq!(prepared.version, Version::new(0, 3, 0));
        assert_eq!(prepared.sha256, digest);
        assert_eq!(prepared.size, payload.len() as u64);
        assert_eq!(fs::read(&prepared.path).unwrap(), payload);
        assert!(prepared.path.to_string_lossy().contains("paperlane-0.3.0-paperlane-windows-x64.exe"));
        assert_eq!(reports.last().unwrap().0, payload.len() as u64);
        assert_eq!(reports.last().unwrap().1, Some(payload.len() as u64));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn real_download_and_verify_rejects_tampering_and_keeps_nothing() {
        let payload = b"tampered update bytes".to_vec();
        let (base, server) = serve_routes(vec![
            (
                "/paperlane-windows-x64.exe.sha256".to_owned(),
                format!("{}  paperlane-windows-x64.exe\n", "0".repeat(64)).into_bytes(),
            ),
            ("/paperlane-windows-x64.exe".to_owned(), payload.clone()),
        ]);
        let release = local_release(&base, payload.len());
        let dir = temp_dir("real-bad");
        let mut progress = |_received: u64, _total: Option<u64>| {};
        let error = download_and_verify(&release, &release.assets[0], &dir, &mut progress).unwrap_err();
        server.join().unwrap();
        assert!(error.contains("didn't match its checksum"));
        let leftovers: Vec<_> = fs::read_dir(&dir).unwrap().filter_map(Result::ok).collect();
        assert!(leftovers.is_empty(), "a file that fails verification must not be kept");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn manager_reports_available_and_up_to_date_events() {
        let ctx = Context::default();
        let mut manager = UpdateManager::new(false);
        let release = parse_latest_release(SAMPLE_JSON).unwrap();
        manager.handle_event(
            &ctx,
            UpdateEvent::CheckFinished {
                manual: true,
                result: Ok(CheckOutcome::Available(release.clone())),
            },
        );
        assert!(manager.has_update());
        assert_eq!(manager.available_version(), Some(&Version::new(0, 3, 0)));
        assert_eq!(manager.take_notice(), Some(Version::new(0, 3, 0)));
        assert_eq!(manager.take_notice(), None, "the notice is shown only once");
        assert!(matches!(manager.phase, UpdatePhase::Available { .. }));

        manager.handle_event(
            &ctx,
            UpdateEvent::CheckFinished {
                manual: true,
                result: Ok(CheckOutcome::UpToDate { latest: Version::new(0, 2, 0) }),
            },
        );
        assert!(matches!(&manager.phase, UpdatePhase::UpToDate { latest } if *latest == Version::new(0, 2, 0)));
        assert!(!manager.has_update());
    }

    #[test]
    fn silent_check_failure_stays_quiet_but_manual_failure_is_shown() {
        let ctx = Context::default();
        let mut manager = UpdateManager::new(false);
        manager.handle_event(
            &ctx,
            UpdateEvent::CheckFinished {
                manual: false,
                result: Err("offline".to_owned()),
            },
        );
        assert_eq!(manager.phase, UpdatePhase::Idle);
        manager.handle_event(
            &ctx,
            UpdateEvent::CheckFinished {
                manual: true,
                result: Err("offline".to_owned()),
            },
        );
        assert!(matches!(&manager.phase, UpdatePhase::Failed { title, message, manual: true } if *title == "Couldn't check for updates" && message == "offline"));
    }

    #[test]
    fn download_progress_and_ready_transition() {
        let ctx = Context::default();
        let mut manager = UpdateManager::new(false);
        let release = parse_latest_release(SAMPLE_JSON).unwrap();
        manager.phase = UpdatePhase::Downloading {
            release: release.clone(),
            received: 0,
            total: Some(100),
        };
        manager.handle_event(&ctx, UpdateEvent::DownloadProgress { received: 40, total: Some(100) });
        assert!(matches!(&manager.phase, UpdatePhase::Downloading { received: 40, total: Some(100), .. }));
        let prepared = PreparedUpdate {
            version: release.version.clone(),
            path: PathBuf::from("update.exe"),
            sha256: "a".repeat(64),
            size: 100,
        };
        manager.handle_event(
            &ctx,
            UpdateEvent::DownloadFinished {
                result: Ok((release.clone(), prepared)),
            },
        );
        assert!(manager.ready());
        assert_eq!(manager.available_version(), Some(&Version::new(0, 3, 0)));
    }
}
