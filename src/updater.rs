use flate2::read::GzDecoder;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::env;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const DEFAULT_GITHUB_LATEST_API_URL: &str =
    "https://api.github.com/repos/Sunshow/gesturegear/releases/latest";
pub const DEFAULT_RELEASES_PAGE_URL: &str = "https://github.com/Sunshow/gesturegear/releases";

const DEFAULT_INITIAL_CHECK_DELAY: Duration = Duration::from_secs(8);
const DEFAULT_PERIODIC_CHECK_INTERVAL: Duration = Duration::from_secs(6 * 3600);

const MAX_RELEASE_JSON_BYTES: u64 = 4 * 1024 * 1024; // 4 MiB
const MAX_CHECKSUMS_BYTES: u64 = 512 * 1024; // 512 KiB
const MAX_PACKAGE_BYTES: u64 = 512 * 1024 * 1024; // 512 MiB
const STALE_ARTIFACT_MAX_AGE: Duration = Duration::from_secs(24 * 3600);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateState {
    Idle,
    Checking,
    UpToDate,
    Available,
    Downloading,
    Verifying,
    Installing,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ReleaseAsset {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub browser_download_url: String,
    #[serde(default)]
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct GitHubRelease {
    #[serde(default)]
    pub tag_name: String,
    #[allow(dead_code)]
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub html_url: String,
    #[serde(default)]
    pub draft: bool,
    #[allow(dead_code)]
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub published_at: String,
    #[serde(default)]
    pub assets: Vec<ReleaseAsset>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectedAsset {
    pub asset: ReleaseAsset,
    pub checksums_url: String,
}

#[derive(Debug, Clone)]
pub struct UpdateStatus {
    pub state: UpdateState,
    pub current_version: String,
    pub latest_version: String,
    pub release_notes: String,
    pub release_url: String,
    pub published_at: String,
    pub asset_name: String,
    pub asset_size: u64,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub progress_percent: u8,
    pub can_auto_install: bool,
    pub install_mode_hint: String,
    pub last_checked_unix_ms: u64,
    pub last_error: String,
}

impl Default for UpdateStatus {
    fn default() -> Self {
        Self {
            state: UpdateState::Idle,
            current_version: normalize_version(env!("CARGO_PKG_VERSION")),
            latest_version: String::new(),
            release_notes: String::new(),
            release_url: DEFAULT_RELEASES_PAGE_URL.to_string(),
            published_at: String::new(),
            asset_name: String::new(),
            asset_size: 0,
            downloaded_bytes: 0,
            total_bytes: 0,
            progress_percent: 0,
            can_auto_install: false,
            install_mode_hint: String::new(),
            last_checked_unix_ms: 0,
            last_error: String::new(),
        }
    }
}

impl UpdateStatus {
    pub fn has_newer_version(&self) -> bool {
        !self.latest_version.is_empty()
            && is_newer_version(&self.current_version, &self.latest_version)
    }

    pub fn tray_menu_label(&self) -> String {
        match self.state {
            UpdateState::Available => {
                if !self.latest_version.is_empty() {
                    format!("发现新版本 v{}…", self.latest_version)
                } else {
                    "发现新版本…".into()
                }
            }
            UpdateState::Checking => "正在检查更新…".into(),
            UpdateState::Downloading => {
                format!("正在下载更新 ({}%)…", self.progress_percent)
            }
            UpdateState::Verifying | UpdateState::Installing => "正在安装更新…".into(),
            _ => "检查更新…".into(),
        }
    }
}

// ====================== SemVer 2.0 解析与版本比较 ======================

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedSemver {
    major: u64,
    minor: u64,
    patch: u64,
    prerelease: String,
}

pub fn normalize_version(raw: &str) -> String {
    let s = raw.trim();
    let stripped = s
        .strip_prefix('v')
        .or_else(|| s.strip_prefix('V'))
        .unwrap_or(s);
    stripped.trim().to_string()
}

fn parse_semver(raw: &str) -> Option<ParsedSemver> {
    let mut s = normalize_version(raw);
    if s.is_empty() {
        return None;
    }
    if let Some(plus_idx) = s.find('+') {
        s.truncate(plus_idx);
    }
    let (core, prerelease) = match s.find('-') {
        Some(dash_idx) => {
            let pre = s[dash_idx + 1..].to_string();
            if pre.is_empty() {
                return None;
            }
            (&s[..dash_idx], pre)
        }
        None => (s.as_str(), String::new()),
    };

    let parts: Vec<&str> = core.split('.').collect();
    if parts.len() < 2 || parts.len() > 3 {
        return None;
    }
    let major = parts[0].parse::<u64>().ok()?;
    let minor = parts[1].parse::<u64>().ok()?;
    let patch = if parts.len() == 3 {
        parts[2].parse::<u64>().ok()?
    } else {
        0
    };

    Some(ParsedSemver {
        major,
        minor,
        patch,
        prerelease,
    })
}

fn compare_prerelease(a: &str, b: &str) -> Ordering {
    if a == b {
        return Ordering::Equal;
    }
    if a.is_empty() {
        return Ordering::Greater;
    }
    if b.is_empty() {
        return Ordering::Less;
    }

    let a_parts: Vec<&str> = a.split('.').collect();
    let b_parts: Vec<&str> = b.split('.').collect();
    let max_len = a_parts.len().max(b_parts.len());

    for i in 0..max_len {
        if i >= a_parts.len() {
            return Ordering::Less;
        }
        if i >= b_parts.len() {
            return Ordering::Greater;
        }
        let ai = a_parts[i];
        let bi = b_parts[i];
        if ai == bi {
            continue;
        }
        let a_num = ai.parse::<u64>();
        let b_num = bi.parse::<u64>();
        match (a_num, b_num) {
            (Ok(an), Ok(bn)) => return an.cmp(&bn),
            (Ok(_), Err(_)) => return Ordering::Less,
            (Err(_), Ok(_)) => return Ordering::Greater,
            (Err(_), Err(_)) => return ai.cmp(bi),
        }
    }
    Ordering::Equal
}

pub fn compare_semver(a: &str, b: &str) -> Option<Ordering> {
    let va = parse_semver(a)?;
    let vb = parse_semver(b)?;
    match va.major.cmp(&vb.major) {
        Ordering::Equal => {}
        ord => return Some(ord),
    }
    match va.minor.cmp(&vb.minor) {
        Ordering::Equal => {}
        ord => return Some(ord),
    }
    match va.patch.cmp(&vb.patch) {
        Ordering::Equal => {}
        ord => return Some(ord),
    }
    Some(compare_prerelease(&va.prerelease, &vb.prerelease))
}

pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    matches!(compare_semver(current, candidate), Some(Ordering::Less))
}

// ====================== 安装包资产匹配与 SHA-256 清单解析 ======================

fn arch_label_for_target(arch: &str) -> Option<&'static str> {
    match arch.trim().to_ascii_lowercase().as_str() {
        "x86_64" | "amd64" | "x64" => Some("x64"),
        "aarch64" | "arm64" => Some("arm64"),
        _ => None,
    }
}

fn os_label_for_target(os: &str) -> Option<&'static str> {
    match os.trim().to_ascii_lowercase().as_str() {
        "macos" | "darwin" => Some("darwin"),
        "linux" => Some("linux"),
        _ => None,
    }
}

fn matches_arch_token(lower_name: &str, arch_label: &str) -> bool {
    match arch_label {
        "x64" => {
            lower_name.contains("_x64")
                || lower_name.contains("_amd64")
                || lower_name.contains("-x64")
                || lower_name.contains("-amd64")
                || lower_name.contains("_x86_64")
                || lower_name.contains("-x86_64")
        }
        "arm64" => {
            lower_name.contains("_arm64")
                || lower_name.contains("_aarch64")
                || lower_name.contains("-arm64")
                || lower_name.contains("-aarch64")
        }
        _ => false,
    }
}

pub fn select_release_asset(
    assets: &[ReleaseAsset],
    target_os: &str,
    target_arch: &str,
) -> Option<SelectedAsset> {
    let os_label = os_label_for_target(target_os)?;
    let arch_label = arch_label_for_target(target_arch)?;

    let mut checksums_url = String::new();
    let mut darwin_checksums_fallback = String::new();
    let mut linux_checksums_fallback = String::new();

    for a in assets {
        let lower = a.name.trim().to_ascii_lowercase();
        if lower == "checksums.txt" {
            checksums_url = a.browser_download_url.clone();
        } else if lower == "checksums_darwin.txt" || lower == "checksums_macos.txt" {
            darwin_checksums_fallback = a.browser_download_url.clone();
        } else if lower == "checksums_linux.txt" {
            linux_checksums_fallback = a.browser_download_url.clone();
        }
    }
    if checksums_url.is_empty() {
        checksums_url = match os_label {
            "darwin" => darwin_checksums_fallback,
            "linux" => linux_checksums_fallback,
            _ => String::new(),
        };
    }

    match os_label {
        "darwin" => {
            for a in assets {
                let lower = a.name.trim().to_ascii_lowercase();
                if lower.ends_with(".dmg")
                    && (lower.contains("darwin") || lower.contains("macos"))
                    && matches_arch_token(&lower, arch_label)
                {
                    return Some(SelectedAsset {
                        asset: a.clone(),
                        checksums_url,
                    });
                }
            }
        }
        "linux" => {
            let mut tar_match: Option<ReleaseAsset> = None;
            let mut appimage_match: Option<ReleaseAsset> = None;
            for a in assets {
                let lower = a.name.trim().to_ascii_lowercase();
                if !lower.contains("linux") || !matches_arch_token(&lower, arch_label) {
                    continue;
                }
                if (lower.ends_with(".tar.gz") || lower.ends_with(".tgz")) && tar_match.is_none() {
                    tar_match = Some(a.clone());
                } else if lower.ends_with(".appimage") && appimage_match.is_none() {
                    appimage_match = Some(a.clone());
                }
            }
            if let Some(asset) = tar_match.or(appimage_match) {
                return Some(SelectedAsset {
                    asset,
                    checksums_url,
                });
            }
        }
        _ => {}
    }
    None
}

pub fn parse_checksums_txt(raw: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for raw_line in raw.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(hash_tok) = parts.next() else {
            continue;
        };
        let hash = hash_tok.trim().to_ascii_lowercase();
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        let rest = line[hash_tok.len()..].trim();
        let name_part = rest.strip_prefix('*').unwrap_or(rest).trim();
        if name_part.is_empty() {
            continue;
        }
        let normalized = name_part.replace('\\', "/");
        let base = normalized
            .rsplit('/')
            .next()
            .unwrap_or(normalized.as_str())
            .trim();
        if !base.is_empty() && base != "." && base != "/" {
            out.insert(base.to_string(), hash);
        }
    }
    out
}

pub fn resolve_mac_app_bundle_from_exe_path(exe_path: &Path) -> Option<PathBuf> {
    let raw = exe_path.to_str()?;
    let norm = raw.replace('\\', "/");
    let marker = ".app/Contents/MacOS/";
    let idx = norm.rfind(marker)?;
    let bundle_str = &norm[..idx + 4];
    if bundle_str.is_empty() || !bundle_str.ends_with(".app") {
        return None;
    }
    Some(PathBuf::from(bundle_str))
}

// ====================== URL 安全校验与流式 HTTP 传输 ======================

pub fn validate_remote_url(raw_url: &str) -> Result<String, String> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(format!("无效的更新地址: {:?}", raw_url));
    }
    let (scheme, after_scheme) = trimmed
        .split_once("://")
        .ok_or_else(|| format!("缺少协议头的更新地址: {}", trimmed))?;
    let authority = after_scheme.split('/').next().unwrap_or("");
    if authority.is_empty() {
        return Err(format!("更新地址缺少主机名: {}", trimmed));
    }

    let host = if let Some(stripped) = authority.strip_prefix('[') {
        stripped
            .split(']')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase()
    } else {
        authority
            .split(':')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase()
    };
    if host.is_empty() {
        return Err(format!("更新地址主机名无效: {}", trimmed));
    }

    match scheme.to_ascii_lowercase().as_str() {
        "https" => Ok(trimmed.to_string()),
        "http" => {
            if host == "127.0.0.1"
                || host == "localhost"
                || host == "::1"
                || host.starts_with("127.")
            {
                Ok(trimmed.to_string())
            } else {
                Err(format!("已拒绝非 HTTPS 的不安全更新地址: {}", trimmed))
            }
        }
        other => Err(format!("不支持的更新协议 {:?}: {}", other, trimmed)),
    }
}

fn parse_last_http_headers(raw_headers: &str) -> (Option<u16>, Option<u64>) {
    let mut status_code: Option<u16> = None;
    let mut content_length: Option<u64> = None;

    for raw_line in raw_headers.lines() {
        let line = raw_line.trim();
        if line.starts_with("HTTP/") {
            let mut toks = line.split_whitespace();
            let _proto = toks.next();
            if let Some(code_str) = toks.next() {
                if let Ok(code) = code_str.parse::<u16>() {
                    status_code = Some(code);
                    content_length = None;
                }
            }
        } else if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                if let Ok(len) = v.trim().parse::<u64>() {
                    content_length = Some(len);
                }
            }
        }
    }
    (status_code, content_length)
}

#[derive(Debug)]
enum TransferError {
    Cancelled,
    HttpStatus(u16),
    Message(String),
}

impl TransferError {
    fn into_message(self) -> String {
        match self {
            Self::Cancelled => "操作已取消".into(),
            Self::HttpStatus(code) => format!("HTTP 请求返回异常状态 ({})", code),
            Self::Message(msg) => msg,
        }
    }
}

fn unique_temp_path(dir: &Path, prefix: &str) -> PathBuf {
    let pid = std::process::id();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    dir.join(format!("{}{}-{}", prefix, pid, nanos))
}

fn resolve_curl_program() -> &'static str {
    if Path::new("/usr/bin/curl").exists() {
        "/usr/bin/curl"
    } else {
        "curl"
    }
}

#[allow(clippy::too_many_arguments)]
fn stream_http_get<W: Write, F: FnMut(u64, u64)>(
    raw_url: &str,
    accept_header: Option<&str>,
    current_version: &str,
    timeout_secs: u64,
    max_bytes: u64,
    expected_total_hint: u64,
    temp_dir: &Path,
    cancel_flag: Option<&AtomicBool>,
    writer: &mut W,
    mut hasher: Option<&mut Sha256>,
    mut on_progress: F,
) -> Result<u64, TransferError> {
    let safe_url = validate_remote_url(raw_url).map_err(TransferError::Message)?;
    if cancel_flag
        .map(|f| f.load(AtomicOrdering::Relaxed))
        .unwrap_or(false)
    {
        return Err(TransferError::Cancelled);
    }

    let _ = fs::create_dir_all(temp_dir);
    let hdr_path = unique_temp_path(temp_dir, ".gg-hdr-");

    let ua = format!("GestureGear/{}", normalize_version(current_version));
    let timeout_str = timeout_secs.max(5).to_string();

    let mut cmd = Command::new(resolve_curl_program());
    cmd.arg("-sS")
        .arg("-L")
        .arg("--max-redirs")
        .arg("10")
        .arg("--connect-timeout")
        .arg("15")
        .arg("--max-time")
        .arg(&timeout_str)
        .arg("-H")
        .arg(format!("User-Agent: {}", ua));
    if let Some(acc) = accept_header {
        cmd.arg("-H").arg(format!("Accept: {}", acc));
    }
    cmd.arg("-D")
        .arg(&hdr_path)
        .arg("--")
        .arg(&safe_url)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd.spawn().map_err(|e| {
        let _ = fs::remove_file(&hdr_path);
        TransferError::Message(format!("启动网络请求 (curl) 失败: {}", e))
    })?;

    let mut stdout = child.stdout.take().ok_or_else(|| {
        let _ = child.kill();
        let _ = child.wait();
        let _ = fs::remove_file(&hdr_path);
        TransferError::Message("无法读取网络响应流".into())
    })?;

    let mut buf = [0u8; 32 * 1024];
    let mut downloaded: u64 = 0;
    let mut total_bytes: u64 = expected_total_hint;
    let mut headers_parsed = false;
    let mut last_pct: i32 = -1;
    let mut last_report = Instant::now() - Duration::from_secs(1);

    loop {
        if cancel_flag
            .map(|f| f.load(AtomicOrdering::Relaxed))
            .unwrap_or(false)
        {
            let _ = child.kill();
            let _ = child.wait();
            let _ = fs::remove_file(&hdr_path);
            return Err(TransferError::Cancelled);
        }

        let n = match stdout.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(ref e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = fs::remove_file(&hdr_path);
                return Err(TransferError::Message(format!("读取网络数据中断: {}", e)));
            }
        };

        if !headers_parsed {
            if let Ok(raw_hdr) = fs::read_to_string(&hdr_path) {
                let (code_opt, clen_opt) = parse_last_http_headers(&raw_hdr);
                if let Some(code) = code_opt {
                    headers_parsed = true;
                    if code >= 400 {
                        let _ = child.kill();
                        let _ = child.wait();
                        let _ = fs::remove_file(&hdr_path);
                        return Err(TransferError::HttpStatus(code));
                    }
                    if let Some(clen) = clen_opt {
                        if clen > 0 {
                            total_bytes = clen;
                        }
                    }
                    if total_bytes > max_bytes {
                        let _ = child.kill();
                        let _ = child.wait();
                        let _ = fs::remove_file(&hdr_path);
                        return Err(TransferError::Message(format!(
                            "响应文件大小超出安全上限 ({} 字节)",
                            total_bytes
                        )));
                    }
                }
            }
        }

        downloaded += n as u64;
        if downloaded > max_bytes {
            let _ = child.kill();
            let _ = child.wait();
            let _ = fs::remove_file(&hdr_path);
            return Err(TransferError::Message("下载体积超出安全上限".into()));
        }

        if let Err(e) = writer.write_all(&buf[..n]) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = fs::remove_file(&hdr_path);
            return Err(TransferError::Message(format!("写入更新缓存失败: {}", e)));
        }
        if let Some(h) = hasher.as_deref_mut() {
            h.update(&buf[..n]);
        }

        let pct = if total_bytes > 0 {
            ((downloaded.saturating_mul(100)) / total_bytes).min(100) as i32
        } else {
            0
        };
        let now = Instant::now();
        if pct != last_pct || now.duration_since(last_report) >= Duration::from_millis(110) {
            last_pct = pct;
            last_report = now;
            on_progress(downloaded, total_bytes);
        }
    }

    let mut stderr_msg = String::new();
    if let Some(mut se) = child.stderr.take() {
        let _ = se.read_to_string(&mut stderr_msg);
    }
    let exit_status = child.wait().ok();
    let raw_hdr = fs::read_to_string(&hdr_path).unwrap_or_default();
    let _ = fs::remove_file(&hdr_path);

    if cancel_flag
        .map(|f| f.load(AtomicOrdering::Relaxed))
        .unwrap_or(false)
    {
        return Err(TransferError::Cancelled);
    }

    let (status_opt, _) = parse_last_http_headers(&raw_hdr);
    if let Some(code) = status_opt {
        if code != 200 {
            return Err(TransferError::HttpStatus(code));
        }
    }
    if !exit_status.map(|s| s.success()).unwrap_or(false) {
        let detail = stderr_msg.trim();
        return Err(TransferError::Message(if detail.is_empty() {
            "连接更新服务器失败，请检查网络或代理设置".into()
        } else {
            format!("连接更新服务器失败: {}", detail)
        }));
    }

    Ok(downloaded)
}

pub fn fetch_latest_release(
    api_url: &str,
    current_version: &str,
    temp_dir: &Path,
) -> Result<Option<GitHubRelease>, String> {
    let mut body = Vec::new();
    match stream_http_get(
        api_url,
        Some("application/vnd.github+json"),
        current_version,
        25,
        MAX_RELEASE_JSON_BYTES,
        0,
        temp_dir,
        None,
        &mut body,
        None,
        |_, _| {},
    ) {
        Ok(_) => {}
        Err(TransferError::HttpStatus(404)) => return Ok(None),
        Err(TransferError::HttpStatus(code @ (403 | 429))) => {
            return Err(format!(
                "GitHub API 请求过于频繁 (HTTP {})，请稍后再试或前往发布页查看",
                code
            ));
        }
        Err(TransferError::HttpStatus(code)) => {
            return Err(format!("获取版本信息失败 (HTTP {})", code));
        }
        Err(other) => return Err(other.into_message()),
    }

    let rel: GitHubRelease = serde_json::from_slice(&body)
        .map_err(|e| format!("解析 GitHub 版本信息失败: {}", e))?;
    Ok(Some(rel))
}

fn fetch_expected_checksum(
    checksums_url: &str,
    asset_name: &str,
    current_version: &str,
    temp_dir: &Path,
    cancel_flag: &AtomicBool,
) -> Result<String, TransferError> {
    if checksums_url.trim().is_empty() {
        return Ok(String::new());
    }
    let mut body = Vec::new();
    stream_http_get(
        checksums_url,
        None,
        current_version,
        25,
        MAX_CHECKSUMS_BYTES,
        0,
        temp_dir,
        Some(cancel_flag),
        &mut body,
        None,
        |_, _| {},
    )
    .map_err(|e| match e {
        TransferError::HttpStatus(code) => {
            TransferError::Message(format!("下载 SHA-256 校验清单失败 (HTTP {})", code))
        }
        other => other,
    })?;

    let raw = String::from_utf8_lossy(&body);
    let table = parse_checksums_txt(&raw);
    let base_name = Path::new(asset_name)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(asset_name);
    match table.get(base_name) {
        Some(hash) => Ok(hash.clone()),
        None => Err(TransferError::Message(format!(
            "校验清单 checksums.txt 中未找到安装包 {}",
            base_name
        ))),
    }
}

fn hex_encode_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn download_and_verify_asset<F: FnMut(u64, u64)>(
    download_url: &str,
    dest_path: &Path,
    expected_size: u64,
    expected_sha256: &str,
    current_version: &str,
    cancel_flag: &AtomicBool,
    mut on_progress: F,
) -> Result<(), TransferError> {
    let parent = dest_path
        .parent()
        .ok_or_else(|| TransferError::Message("更新目标路径无效".into()))?;
    fs::create_dir_all(parent)
        .map_err(|e| TransferError::Message(format!("创建更新缓存目录失败: {}", e)))?;

    let file_name = dest_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("update.pkg");
    let part_path = unique_temp_path(parent, &format!("{}.part-", file_name));

    let mut out_file = File::create(&part_path)
        .map_err(|e| TransferError::Message(format!("创建临时更新包失败: {}", e)))?;
    let mut hasher = Sha256::new();

    let res = stream_http_get(
        download_url,
        None,
        current_version,
        600,
        MAX_PACKAGE_BYTES,
        expected_size,
        parent,
        Some(cancel_flag),
        &mut out_file,
        Some(&mut hasher),
        &mut on_progress,
    );

    let downloaded = match res {
        Ok(n) => n,
        Err(TransferError::HttpStatus(code)) => {
            let _ = out_file.flush();
            drop(out_file);
            let _ = fs::remove_file(&part_path);
            return Err(TransferError::Message(format!(
                "下载更新包失败 (HTTP {})",
                code
            )));
        }
        Err(other) => {
            drop(out_file);
            let _ = fs::remove_file(&part_path);
            return Err(other);
        }
    };

    if let Err(e) = out_file.sync_all() {
        drop(out_file);
        let _ = fs::remove_file(&part_path);
        return Err(TransferError::Message(format!("刷盘更新文件失败: {}", e)));
    }
    drop(out_file);

    if cancel_flag.load(AtomicOrdering::Relaxed) {
        let _ = fs::remove_file(&part_path);
        return Err(TransferError::Cancelled);
    }

    if !expected_sha256.trim().is_empty() {
        let actual_sha = hex_encode_lower(&hasher.finalize());
        if !actual_sha.eq_ignore_ascii_case(expected_sha256.trim()) {
            let _ = fs::remove_file(&part_path);
            return Err(TransferError::Message(format!(
                "更新包 SHA-256 校验不匹配 (期望 {}…，实际 {}…)",
                &expected_sha256.trim()[..expected_sha256.trim().len().min(12)],
                &actual_sha[..12]
            )));
        }
    }

    let _ = fs::remove_file(dest_path);
    if let Err(e) = fs::rename(&part_path, dest_path) {
        let _ = fs::remove_file(&part_path);
        return Err(TransferError::Message(format!("保存更新包失败: {}", e)));
    }

    on_progress(downloaded, downloaded);
    Ok(())
}

// ====================== 归档解包、陈旧缓存清理与跨平台自更新安装器 ======================

/// 从 Linux `.tar.gz` 归档中安全提取 `gesturegear` ELF 可执行文件（防路径穿越并校验 `\x7fELF` 魔数）
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn extract_binary_from_linux_tar_gz(tar_gz_path: &Path, dest_bin_path: &Path) -> Result<(), String> {
    let f = File::open(tar_gz_path).map_err(|e| format!("打开 Linux 更新包失败: {}", e))?;
    let gzr = GzDecoder::new(f);
    let mut archive = tar::Archive::new(gzr);

    let entries = archive
        .entries()
        .map_err(|e| format!("读取 Linux 更新归档失败: {}", e))?;

    for entry_res in entries {
        let mut entry = entry_res.map_err(|e| format!("读取归档条目失败: {}", e))?;
        let entry_type = entry.header().entry_type();
        if !entry_type.is_file() {
            continue;
        }
        let raw_path = entry
            .path()
            .map_err(|e| format!("无效的归档路径: {}", e))?
            .to_string_lossy()
            .replace('\\', "/");
        let base = raw_path.rsplit('/').next().unwrap_or("").to_ascii_lowercase();
        if base != "gesturegear" {
            continue;
        }
        let size = entry.header().size().unwrap_or(0);
        if size <= 4 || size > MAX_PACKAGE_BYTES {
            return Err("Linux 更新包内可执行文件大小异常".into());
        }

        if let Some(parent) = dest_bin_path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("创建目标目录失败: {}", e))?;
        }
        let mut magic = [0u8; 4];
        entry
            .read_exact(&mut magic)
            .map_err(|_| "更新包中的可执行文件不是有效的 Linux ELF 程序".to_string())?;
        if magic != [0x7f, b'E', b'L', b'F'] {
            return Err("更新包中的可执行文件不是有效的 Linux ELF 程序".into());
        }

        let mut out = File::create(dest_bin_path)
            .map_err(|e| format!("创建新版本可执行文件失败: {}", e))?;
        if let Err(e) = out
            .write_all(&magic)
            .and_then(|_| std::io::copy(&mut (&mut entry).take(MAX_PACKAGE_BYTES), &mut out).map(|_| ()))
            .and_then(|_| out.set_permissions(fs::Permissions::from_mode(0o755)))
            .and_then(|_| out.sync_all())
        {
            drop(out);
            let _ = fs::remove_file(dest_bin_path);
            return Err(format!("写入新版本可执行文件失败: {}", e));
        }
        return Ok(());
    }

    Err("Linux 更新归档中未找到可执行文件 gesturegear".into())
}

pub fn default_updates_dir() -> PathBuf {
    let base = env::var("XDG_STATE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            let home = env::var("HOME").unwrap_or_else(|_| ".".into());
            PathBuf::from(home).join(".local").join("state")
        });
    base.join("gesturegear").join("updates")
}

fn is_dir_writable(dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    let probe = unique_temp_path(dir, ".gesturegear-writecheck-");
    match File::create(&probe) {
        Ok(f) => {
            drop(f);
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

fn clean_stale_artifacts(updates_dir: &Path, exe_path: Option<&Path>) {
    let now = SystemTime::now();
    if let Ok(entries) = fs::read_dir(updates_dir) {
        for ent in entries.flatten() {
            let name = ent.file_name().to_string_lossy().to_string();
            let path = ent.path();
            let is_temp = name.contains(".part-")
                || name.starts_with(".gg-hdr-")
                || name.starts_with("mnt-")
                || name.starts_with("stage-")
                || name.starts_with("apply_update_");
            let is_expired = ent
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|mtime| now.duration_since(mtime).ok())
                .map(|age| age >= STALE_ARTIFACT_MAX_AGE)
                .unwrap_or(false);

            if is_temp || is_expired {
                if path.is_dir() {
                    let _ = fs::remove_dir_all(&path);
                } else {
                    let _ = fs::remove_file(&path);
                }
            }
        }
    }

    if let Some(exe) = exe_path {
        if let Some(exe_dir) = exe.parent() {
            if let Ok(entries) = fs::read_dir(exe_dir) {
                for ent in entries.flatten() {
                    let name = ent.file_name().to_string_lossy().to_string();
                    if name.starts_with(".gesturegear.update-") {
                        let _ = fs::remove_file(ent.path());
                    }
                }
            }
        }
    }
}

#[derive(Debug, Clone)]
struct PlatformInstaller {
    exe_path: Option<PathBuf>,
    #[cfg(target_os = "macos")]
    app_bundle_path: Option<PathBuf>,
    can_auto_install: bool,
    mode_hint: String,
}

impl PlatformInstaller {
    fn detect() -> Self {
        let exe_path = env::current_exe()
            .ok()
            .map(|p| fs::canonicalize(&p).unwrap_or(p));

        #[cfg(target_os = "macos")]
        {
            let app_bundle_path = exe_path
                .as_deref()
                .and_then(resolve_mac_app_bundle_from_exe_path);
            let can_auto_install = app_bundle_path
                .as_deref()
                .and_then(|b| b.parent())
                .map(is_dir_writable)
                .unwrap_or(false);
            let mode_hint = match (&app_bundle_path, can_auto_install) {
                (Some(bundle), true) => {
                    format!("macOS 应用包无缝覆盖并自动重启 ({})", bundle.display())
                }
                (Some(bundle), false) => {
                    format!("当前应用所在目录只读 ({})，将引导下载 DMG 手动替换", bundle.display())
                }
                (None, _) => "当前以命令行裸二进制运行（非 .app 包），将引导前往发布页下载 DMG".into(),
            };
            Self {
                exe_path,
                app_bundle_path,
                can_auto_install,
                mode_hint,
            }
        }

        #[cfg(target_os = "linux")]
        {
            let can_auto_install = exe_path
                .as_deref()
                .and_then(|e| e.parent())
                .map(is_dir_writable)
                .unwrap_or(false);
            let mode_hint = match (&exe_path, can_auto_install) {
                (Some(exe), true) => {
                    format!("Linux 可执行文件原子替换并自动重启 ({})", exe.display())
                }
                (Some(exe), false) => format!(
                    "当前安装目录只读 ({})，请通过包管理器或发布页升级",
                    exe.display()
                ),
                (None, _) => "无法解析当前可执行文件路径，请前往发布页手动下载升级".into(),
            };
            Self {
                exe_path,
                can_auto_install,
                mode_hint,
            }
        }

        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        {
            Self {
                exe_path,
                can_auto_install: false,
                mode_hint: "当前系统暂不支持自动覆盖安装，请前往发布页手动下载".into(),
            }
        }
    }

    fn clean_stale(&self, updates_dir: &Path) {
        clean_stale_artifacts(updates_dir, self.exe_path.as_deref());
    }

    fn install_and_restart(
        &self,
        package_path: &Path,
        updates_dir: &Path,
        trigger_quit: &dyn Fn(),
    ) -> Result<(), String> {
        #[cfg(target_os = "macos")]
        {
            self.install_and_restart_macos(package_path, updates_dir, trigger_quit)
        }
        #[cfg(target_os = "linux")]
        {
            let _ = updates_dir;
            self.install_and_restart_linux(package_path, trigger_quit)
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        {
            let _ = (package_path, updates_dir, trigger_quit);
            Err("当前平台暂不支持自动安装".into())
        }
    }

    #[cfg(target_os = "macos")]
    fn install_and_restart_macos(
        &self,
        package_path: &Path,
        updates_dir: &Path,
        trigger_quit: &dyn Fn(),
    ) -> Result<(), String> {
        let Some(target_app) = &self.app_bundle_path else {
            return Err("当前未以 .app 应用包运行，请前往发布页下载 DMG 手动替换安装".into());
        };
        if !self.can_auto_install {
            return Err("当前 .app 所在目录无写入权限，请前往发布页下载 DMG 手动替换安装".into());
        }
        let lower_name = package_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !lower_name.ends_with(".dmg") {
            return Err(format!("不支持的 macOS 更新包格式: {}", lower_name));
        }

        fs::create_dir_all(updates_dir).map_err(|e| format!("创建更新目录失败: {}", e))?;
        let mount_dir = unique_temp_path(updates_dir, "mnt-");
        fs::create_dir_all(&mount_dir).map_err(|e| format!("创建挂载目录失败: {}", e))?;

        struct MountCleanup {
            dir: PathBuf,
            attached: bool,
        }
        impl MountCleanup {
            fn detach_now(&mut self) {
                if self.attached {
                    self.attached = false;
                    let _ = Command::new("/usr/bin/hdiutil")
                        .args(["detach"])
                        .arg(&self.dir)
                        .arg("-force")
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status();
                }
                let _ = fs::remove_dir_all(&self.dir);
            }
        }
        impl Drop for MountCleanup {
            fn drop(&mut self) {
                self.detach_now();
            }
        }

        let mut mnt_guard = MountCleanup {
            dir: mount_dir.clone(),
            attached: false,
        };

        let attach_out = Command::new("/usr/bin/hdiutil")
            .args([
                "attach",
                "-nobrowse",
                "-readonly",
                "-noverify",
                "-mountpoint",
            ])
            .arg(&mount_dir)
            .arg(package_path)
            .output()
            .map_err(|e| format!("调用 hdiutil 挂载镜像失败: {}", e))?;

        if !attach_out.status.success() {
            let err_txt = String::from_utf8_lossy(&attach_out.stderr);
            return Err(format!("挂载 DMG 更新镜像失败: {}", err_txt.trim()));
        }
        mnt_guard.attached = true;

        let preferred_app = mount_dir.join("GestureGear.app");
        let src_app = if preferred_app.is_dir() {
            preferred_app
        } else {
            let mut found = None;
            if let Ok(entries) = fs::read_dir(&mount_dir) {
                for ent in entries.flatten() {
                    let p = ent.path();
                    if p.is_dir()
                        && p.file_name()
                            .and_then(|s| s.to_str())
                            .map(|n| n.to_ascii_lowercase().ends_with(".app"))
                            .unwrap_or(false)
                    {
                        found = Some(p);
                        break;
                    }
                }
            }
            found.ok_or_else(|| "DMG 镜像中未找到 GestureGear.app 应用包".to_string())?
        };

        let stage_dir = unique_temp_path(updates_dir, "stage-");
        fs::create_dir_all(&stage_dir).map_err(|e| format!("创建暂存目录失败: {}", e))?;
        let bundle_basename = target_app
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("GestureGear.app");
        let staged_app = stage_dir.join(bundle_basename);

        let ditto_out = Command::new("/usr/bin/ditto")
            .arg(&src_app)
            .arg(&staged_app)
            .output()
            .map_err(|e| {
                let _ = fs::remove_dir_all(&stage_dir);
                format!("调用 ditto 解包新版本失败: {}", e)
            })?;
        if !ditto_out.status.success() {
            let _ = fs::remove_dir_all(&stage_dir);
            return Err(format!(
                "解包新版本应用失败: {}",
                String::from_utf8_lossy(&ditto_out.stderr).trim()
            ));
        }

        // 提前卸载只读 DMG 挂载点
        mnt_guard.detach_now();

        // 移除隔离属性，避免 Gatekeeper 拦截无缝重启并保持辅助功能 TCC 签名延续
        let _ = Command::new("/usr/bin/xattr")
            .args(["-dr", "com.apple.quarantine"])
            .arg(&staged_app)
            .status();

        let verify_out = Command::new("/usr/bin/codesign")
            .args(["--verify", "--deep", "--strict"])
            .arg(&staged_app)
            .output()
            .map_err(|e| {
                let _ = fs::remove_dir_all(&stage_dir);
                format!("调用 codesign 校验签名失败: {}", e)
            })?;
        if !verify_out.status.success() {
            let _ = fs::remove_dir_all(&stage_dir);
            return Err(format!(
                "新版本代码签名完整性校验未通过: {}",
                String::from_utf8_lossy(&verify_out.stderr).trim()
            ));
        }

        const APPLY_SCRIPT: &str = r#"#!/bin/sh
OLD_PID="$1"
STAGED_APP="$2"
TARGET_APP="$3"
STAGE_DIR="$4"
DMG_FILE="$5"

i=0
while [ "$i" -lt 60 ]; do
  if ! kill -0 "$OLD_PID" 2>/dev/null; then
    break
  fi
  sleep 0.25
  i=$((i + 1))
done

BACKUP_APP="${TARGET_APP}.backup.$$"
rm -rf "$BACKUP_APP"
if mv "$TARGET_APP" "$BACKUP_APP"; then
  if mv "$STAGED_APP" "$TARGET_APP"; then
    rm -rf "$BACKUP_APP"
  else
    mv "$BACKUP_APP" "$TARGET_APP"
    rm -rf "$STAGE_DIR"
    rm -f "$0"
    exit 1
  fi
else
  rm -rf "$STAGE_DIR"
  rm -f "$0"
  exit 1
fi

rm -rf "$STAGE_DIR" "$DMG_FILE"
open "$TARGET_APP"
rm -f "$0"
"#;

        let pid = std::process::id();
        let script_path = updates_dir.join(format!("apply_update_{}.sh", pid));
        fs::write(&script_path, APPLY_SCRIPT.as_bytes()).map_err(|e| {
            let _ = fs::remove_dir_all(&stage_dir);
            format!("写入后台替换脚本失败: {}", e)
        })?;
        let _ = fs::set_permissions(&script_path, fs::Permissions::from_mode(0o700));

        let mut helper = Command::new("/bin/sh");
        helper
            .arg(&script_path)
            .arg(pid.to_string())
            .arg(&staged_app)
            .arg(target_app)
            .arg(&stage_dir)
            .arg(package_path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        unsafe {
            helper.pre_exec(|| {
                libc::setsid();
                Ok(())
            });
        }

        let mut child = helper.spawn().map_err(|e| {
            let _ = fs::remove_file(&script_path);
            let _ = fs::remove_dir_all(&stage_dir);
            format!("启动后台更新助手失败: {}", e)
        })?;
        thread::spawn(move || {
            let _ = child.wait();
        });

        trigger_quit();
        Ok(())
    }

    #[cfg(target_os = "linux")]
    fn install_and_restart_linux(
        &self,
        package_path: &Path,
        trigger_quit: &dyn Fn(),
    ) -> Result<(), String> {
        let Some(exe_path) = &self.exe_path else {
            return Err("无法定位当前运行程序路径".into());
        };
        let Some(exe_dir) = exe_path.parent() else {
            return Err("无法定位当前安装目录".into());
        };
        if !is_dir_writable(exe_dir) {
            return Err(format!(
                "当前安装目录 {} 无写入权限（若由包管理器安装，请通过包管理器或发布页升级）",
                exe_dir.display()
            ));
        }

        let pid = std::process::id();
        let staged_bin = exe_dir.join(format!(".gesturegear.update-{}", pid));

        let lower_pkg = package_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if lower_pkg.ends_with(".tar.gz") || lower_pkg.ends_with(".tgz") {
            extract_binary_from_linux_tar_gz(package_path, &staged_bin)?;
        } else if lower_pkg.ends_with(".appimage") {
            copy_verified_elf_file(package_path, &staged_bin)?;
        } else {
            return Err(format!("不支持的 Linux 更新包格式: {}", lower_pkg));
        }

        // Unix 支持在当前进程运行中原子重命名新 inode 覆盖原可执行文件路径
        if let Err(e) = fs::rename(&staged_bin, exe_path) {
            let _ = fs::remove_file(&staged_bin);
            return Err(format!("替换可执行文件失败: {}", e));
        }
        let _ = fs::remove_file(package_path);

        let extra_args: Vec<String> = env::args().skip(1).collect();
        let script = r#"OLD_PID="$1"; TARGET_BIN="$2"; shift 2; i=0; while [ "$i" -lt 60 ]; do kill -0 "$OLD_PID" 2>/dev/null || break; sleep 0.1; i=$((i+1)); done; exec "$TARGET_BIN" "$@""#;
        let mut cmd = Command::new("/bin/sh");
        cmd.arg("-c")
            .arg(script)
            .arg("gesturegear-linux-updater")
            .arg(pid.to_string())
            .arg(exe_path)
            .args(&extra_args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        unsafe {
            cmd.pre_exec(|| {
                libc::setsid();
                Ok(())
            });
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("启动新版本进程失败: {}", e))?;
        thread::spawn(move || {
            let _ = child.wait();
        });

        trigger_quit();
        Ok(())
    }
}

#[cfg(target_os = "linux")]
fn copy_verified_elf_file(src_path: &Path, dest_path: &Path) -> Result<(), String> {
    let mut input = File::open(src_path).map_err(|e| format!("打开更新文件失败: {}", e))?;
    let mut magic = [0u8; 4];
    input
        .read_exact(&mut magic)
        .map_err(|_| "更新文件不是有效的 Linux ELF 可执行文件".to_string())?;
    if magic != [0x7f, b'E', b'L', b'F'] {
        return Err("更新文件不是有效的 Linux ELF 可执行文件".into());
    }
    let mut out = File::create(dest_path).map_err(|e| format!("创建目标文件失败: {}", e))?;
    if let Err(e) = out
        .write_all(&magic)
        .and_then(|_| std::io::copy(&mut input.take(MAX_PACKAGE_BYTES), &mut out).map(|_| ()))
        .and_then(|_| out.set_permissions(fs::Permissions::from_mode(0o755)))
        .and_then(|_| out.sync_all())
    {
        drop(out);
        let _ = fs::remove_file(dest_path);
        return Err(format!("复制更新文件失败: {}", e));
    }
    Ok(())
}

// ====================== 后台自动检查与下载安装服务状态机 ======================

struct UpdaterMutable {
    status: UpdateStatus,
    latest_asset: Option<SelectedAsset>,
    auto_check_enabled: bool,
    check_inflight: bool,
    download_gen: u64,
    download_cancel: Option<Arc<AtomicBool>>,
    started: bool,
    stopping: bool,
}

struct UpdaterInner {
    updates_dir: PathBuf,
    api_url: String,
    current_version: String,
    target_os: String,
    target_arch: String,
    initial_delay: Duration,
    periodic_interval: Duration,
    installer: PlatformInstaller,
    on_change: Arc<dyn Fn() + Send + Sync>,
    trigger_quit: Arc<dyn Fn() + Send + Sync>,
    ui_dirty: AtomicBool,
    mu: Mutex<UpdaterMutable>,
    cv: Condvar,
}

#[derive(Clone)]
pub struct UpdaterHandle {
    inner: Arc<UpdaterInner>,
}

impl UpdaterHandle {
    pub fn new(
        auto_check_enabled: bool,
        on_change: Arc<dyn Fn() + Send + Sync>,
        trigger_quit: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        let api_url = env::var("GESTUREGEAR_UPDATE_API_URL")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| DEFAULT_GITHUB_LATEST_API_URL.to_string());
        let current_version = {
            let v = normalize_version(env!("CARGO_PKG_VERSION"));
            if v.is_empty() {
                "0.2.0".to_string()
            } else {
                v
            }
        };
        let installer = PlatformInstaller::detect();
        let status = UpdateStatus {
            state: UpdateState::Idle,
            current_version: current_version.clone(),
            latest_version: String::new(),
            release_notes: String::new(),
            release_url: DEFAULT_RELEASES_PAGE_URL.to_string(),
            published_at: String::new(),
            asset_name: String::new(),
            asset_size: 0,
            downloaded_bytes: 0,
            total_bytes: 0,
            progress_percent: 0,
            can_auto_install: installer.can_auto_install,
            install_mode_hint: installer.mode_hint.clone(),
            last_checked_unix_ms: 0,
            last_error: String::new(),
        };

        let inner = Arc::new(UpdaterInner {
            updates_dir: default_updates_dir(),
            api_url,
            current_version,
            target_os: env::consts::OS.to_string(),
            target_arch: env::consts::ARCH.to_string(),
            initial_delay: DEFAULT_INITIAL_CHECK_DELAY,
            periodic_interval: DEFAULT_PERIODIC_CHECK_INTERVAL,
            installer,
            on_change,
            trigger_quit,
            ui_dirty: AtomicBool::new(false),
            mu: Mutex::new(UpdaterMutable {
                status,
                latest_asset: None,
                auto_check_enabled,
                check_inflight: false,
                download_gen: 0,
                download_cancel: None,
                started: false,
                stopping: false,
            }),
            cv: Condvar::new(),
        });

        Self { inner }
    }

    pub fn start(&self) {
        {
            let mut g = self.inner.mu.lock().unwrap();
            if g.started {
                return;
            }
            g.started = true;
        }
        let handle = self.clone();
        let _ = thread::Builder::new()
            .name("gesturegear-updater".into())
            .spawn(move || {
                handle.inner.installer.clean_stale(&handle.inner.updates_dir);
                handle.scheduler_loop();
            });
    }

    fn notify_ui(&self) {
        self.inner.ui_dirty.store(true, AtomicOrdering::Release);
        (self.inner.on_change)();
    }

    pub fn take_ui_dirty(&self) -> bool {
        self.inner.ui_dirty.swap(false, AtomicOrdering::AcqRel)
    }

    pub fn status(&self) -> UpdateStatus {
        self.inner.mu.lock().unwrap().status.clone()
    }

    pub fn set_auto_check_enabled(&self, enabled: bool) {
        let mut trigger_immediate = false;
        {
            let mut g = self.inner.mu.lock().unwrap();
            let prev = g.auto_check_enabled;
            g.auto_check_enabled = enabled;
            if enabled
                && !prev
                && g.status.last_checked_unix_ms == 0
                && g.status.state == UpdateState::Idle
                && !g.check_inflight
            {
                trigger_immediate = true;
            }
            self.inner.cv.notify_all();
        }
        if trigger_immediate {
            self.check_for_updates_async();
        }
    }

    fn scheduler_loop(&self) {
        let mut next_deadline = Instant::now() + self.inner.initial_delay;
        loop {
            let should_check = {
                let mut g = self.inner.mu.lock().unwrap();
                loop {
                    if g.stopping {
                        return;
                    }
                    let now = Instant::now();
                    if now >= next_deadline {
                        next_deadline = now + self.inner.periodic_interval;
                        break g.auto_check_enabled;
                    }
                    let wait_dur = next_deadline.saturating_duration_since(now);
                    let (ng, _) = self.inner.cv.wait_timeout(g, wait_dur).unwrap();
                    g = ng;
                }
            };

            if should_check {
                let _ = self.check_for_updates_blocking();
            }
        }
    }

    pub fn check_for_updates_async(&self) {
        {
            let g = self.inner.mu.lock().unwrap();
            if g.check_inflight
                || matches!(
                    g.status.state,
                    UpdateState::Checking
                        | UpdateState::Downloading
                        | UpdateState::Verifying
                        | UpdateState::Installing
                )
            {
                return;
            }
        }
        let handle = self.clone();
        let _ = thread::Builder::new()
            .name("gesturegear-update-check".into())
            .spawn(move || {
                let _ = handle.check_for_updates_blocking();
            });
    }

    pub fn check_for_updates_blocking(&self) -> Result<UpdateStatus, String> {
        {
            let mut g = self.inner.mu.lock().unwrap();
            if g.check_inflight
                || matches!(
                    g.status.state,
                    UpdateState::Downloading | UpdateState::Verifying | UpdateState::Installing
                )
            {
                return Ok(g.status.clone());
            }
            g.check_inflight = true;
            g.status.state = UpdateState::Checking;
            g.status.last_error.clear();
        }
        self.notify_ui();

        let fetch_res = fetch_latest_release(
            &self.inner.api_url,
            &self.inner.current_version,
            &self.inner.updates_dir,
        );

        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;

        let out = {
            let mut g = self.inner.mu.lock().unwrap();
            g.check_inflight = false;
            g.status.last_checked_unix_ms = now_ms;
            g.status.can_auto_install = self.inner.installer.can_auto_install;
            g.status.install_mode_hint = self.inner.installer.mode_hint.clone();

            match fetch_res {
                Err(err) => {
                    g.status.state = UpdateState::Error;
                    g.status.last_error = err.clone();
                    Err(err)
                }
                Ok(None) => {
                    g.latest_asset = None;
                    g.status.state = UpdateState::UpToDate;
                    g.status.latest_version = self.inner.current_version.clone();
                    g.status.last_error.clear();
                    Ok(g.status.clone())
                }
                Ok(Some(rel)) if rel.draft || rel.tag_name.trim().is_empty() => {
                    g.latest_asset = None;
                    g.status.state = UpdateState::UpToDate;
                    g.status.latest_version = self.inner.current_version.clone();
                    g.status.last_error.clear();
                    Ok(g.status.clone())
                }
                Ok(Some(rel)) => {
                    let latest_ver = normalize_version(&rel.tag_name);
                    let release_url = if rel.html_url.trim().is_empty() {
                        DEFAULT_RELEASES_PAGE_URL.to_string()
                    } else {
                        rel.html_url.trim().to_string()
                    };

                    if !is_newer_version(&self.inner.current_version, &latest_ver) {
                        g.latest_asset = None;
                        g.status.state = UpdateState::UpToDate;
                        g.status.latest_version = latest_ver;
                        g.status.release_url = release_url;
                        g.status.published_at = rel.published_at;
                        g.status.release_notes = rel.body.trim().to_string();
                        g.status.asset_name.clear();
                        g.status.asset_size = 0;
                        g.status.downloaded_bytes = 0;
                        g.status.total_bytes = 0;
                        g.status.progress_percent = 0;
                        g.status.last_error.clear();
                        Ok(g.status.clone())
                    } else {
                        if let Some(sel) = select_release_asset(
                            &rel.assets,
                            &self.inner.target_os,
                            &self.inner.target_arch,
                        ) {
                            g.status.asset_name = sel.asset.name.clone();
                            g.status.asset_size = sel.asset.size;
                            g.status.can_auto_install = self.inner.installer.can_auto_install;
                            g.latest_asset = Some(sel);
                        } else {
                            g.latest_asset = None;
                            g.status.asset_name.clear();
                            g.status.asset_size = 0;
                            g.status.can_auto_install = false;
                        }
                        g.status.state = UpdateState::Available;
                        g.status.latest_version = latest_ver;
                        g.status.release_notes = rel.body.trim().to_string();
                        g.status.release_url = release_url;
                        g.status.published_at = rel.published_at;
                        g.status.downloaded_bytes = 0;
                        g.status.total_bytes = g.status.asset_size;
                        g.status.progress_percent = 0;
                        g.status.last_error.clear();
                        Ok(g.status.clone())
                    }
                }
            }
        };

        self.notify_ui();
        out
    }

    pub fn start_download_and_install(&self) {
        let (gen, cancel_flag, selected) = {
            let mut g = self.inner.mu.lock().unwrap();
            if matches!(
                g.status.state,
                UpdateState::Downloading | UpdateState::Verifying | UpdateState::Installing
            ) {
                return;
            }
            let Some(sel) = g.latest_asset.clone() else {
                g.status.state = UpdateState::Error;
                g.status.last_error = "当前没有可自动下载的安装包，请先检查更新或前往发布页下载".into();
                drop(g);
                self.notify_ui();
                return;
            };
            if !self.inner.installer.can_auto_install {
                g.status.state = UpdateState::Error;
                g.status.last_error =
                    "当前运行环境不支持自动覆盖安装，请点击「前往 GitHub 发布页」手动下载安装".into();
                drop(g);
                self.notify_ui();
                return;
            }

            g.download_gen += 1;
            let gen = g.download_gen;
            let cancel = Arc::new(AtomicBool::new(false));
            g.download_cancel = Some(cancel.clone());
            g.status.state = UpdateState::Downloading;
            g.status.downloaded_bytes = 0;
            g.status.total_bytes = sel.asset.size;
            g.status.progress_percent = 0;
            g.status.last_error.clear();
            (gen, cancel, sel)
        };
        self.notify_ui();

        let handle = self.clone();
        let _ = thread::Builder::new()
            .name("gesturegear-update-download".into())
            .spawn(move || {
                handle.execute_download_and_install(gen, cancel_flag, selected);
            });
    }

    fn execute_download_and_install(
        &self,
        gen: u64,
        cancel_flag: Arc<AtomicBool>,
        selected: SelectedAsset,
    ) {
        let expected_sha = match fetch_expected_checksum(
            &selected.checksums_url,
            &selected.asset.name,
            &self.inner.current_version,
            &self.inner.updates_dir,
            &cancel_flag,
        ) {
            Ok(sha) => sha,
            Err(err) => {
                self.finish_download_error_or_cancel(gen, &cancel_flag, err);
                return;
            }
        };

        let safe_base = Path::new(&selected.asset.name)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("gesturegear-update.pkg");
        let dest_path = self.inner.updates_dir.join(safe_base);

        let dl_res = download_and_verify_asset(
            &selected.asset.browser_download_url,
            &dest_path,
            selected.asset.size,
            &expected_sha,
            &self.inner.current_version,
            &cancel_flag,
            |downloaded, total| {
                let mut changed = false;
                {
                    let mut g = self.inner.mu.lock().unwrap();
                    if g.download_gen == gen && g.status.state == UpdateState::Downloading {
                        g.status.downloaded_bytes = downloaded;
                        if total > 0 {
                            g.status.total_bytes = total;
                            g.status.progress_percent =
                                ((downloaded.saturating_mul(100)) / total).min(100) as u8;
                        }
                        changed = true;
                    }
                }
                if changed {
                    self.notify_ui();
                }
            },
        );

        if let Err(err) = dl_res {
            self.finish_download_error_or_cancel(gen, &cancel_flag, err);
            return;
        }

        {
            let mut g = self.inner.mu.lock().unwrap();
            if g.download_gen != gen {
                return;
            }
            if cancel_flag.load(AtomicOrdering::Relaxed) {
                g.download_cancel = None;
                g.status.state = UpdateState::Available;
                g.status.downloaded_bytes = 0;
                g.status.progress_percent = 0;
                g.status.last_error.clear();
                drop(g);
                let _ = fs::remove_file(&dest_path);
                self.notify_ui();
                return;
            }
            g.download_cancel = None;
            g.status.state = UpdateState::Verifying;
            g.status.progress_percent = 100;
        }
        self.notify_ui();

        {
            let mut g = self.inner.mu.lock().unwrap();
            if g.download_gen != gen {
                return;
            }
            g.status.state = UpdateState::Installing;
        }
        self.notify_ui();

        if let Err(err) = self.inner.installer.install_and_restart(
            &dest_path,
            &self.inner.updates_dir,
            self.inner.trigger_quit.as_ref(),
        ) {
            let _ = fs::remove_file(&dest_path);
            {
                let mut g = self.inner.mu.lock().unwrap();
                if g.download_gen != gen {
                    return;
                }
                g.status.state = UpdateState::Error;
                g.status.last_error = format!("安装更新失败: {}", err);
            }
            self.notify_ui();
        }
    }

    fn finish_download_error_or_cancel(
        &self,
        gen: u64,
        cancel_flag: &AtomicBool,
        err: TransferError,
    ) {
        {
            let mut g = self.inner.mu.lock().unwrap();
            if g.download_gen != gen {
                return;
            }
            g.download_cancel = None;
            if cancel_flag.load(AtomicOrdering::Relaxed) || matches!(err, TransferError::Cancelled)
            {
                g.status.state = UpdateState::Available;
                g.status.downloaded_bytes = 0;
                g.status.progress_percent = 0;
                g.status.last_error.clear();
            } else {
                g.status.state = UpdateState::Error;
                g.status.last_error = err.into_message();
            }
        }
        self.notify_ui();
    }

    pub fn cancel_download(&self) {
        let cancel_opt = {
            let mut g = self.inner.mu.lock().unwrap();
            g.download_gen += 1;
            let c = g.download_cancel.take();
            if g.status.state == UpdateState::Downloading {
                g.status.state = UpdateState::Available;
                g.status.downloaded_bytes = 0;
                g.status.progress_percent = 0;
                g.status.last_error.clear();
            }
            c
        };
        if let Some(c) = cancel_opt {
            c.store(true, AtomicOrdering::Relaxed);
        }
        self.notify_ui();
    }

    pub fn open_release_page(&self) {
        let raw_url = {
            let g = self.inner.mu.lock().unwrap();
            if g.status.release_url.trim().is_empty() {
                DEFAULT_RELEASES_PAGE_URL.to_string()
            } else {
                g.status.release_url.clone()
            }
        };
        let url = match validate_remote_url(&raw_url) {
            Ok(u) if u.starts_with("https://") => u,
            _ => DEFAULT_RELEASES_PAGE_URL.to_string(),
        };

        #[cfg(target_os = "macos")]
        {
            let _ = Command::new("/usr/bin/open")
                .arg(&url)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
        }
        #[cfg(target_os = "linux")]
        {
            let _ = Command::new("xdg-open")
                .arg(&url)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
        }
    }
}

impl Drop for UpdaterInner {
    fn drop(&mut self) {
        if let Ok(mut g) = self.mu.lock() {
            g.stopping = true;
            if let Some(c) = g.download_cancel.take() {
                c.store(true, AtomicOrdering::Relaxed);
            }
            self.cv.notify_all();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::GzEncoder;
    use flate2::Compression;
    use std::io::BufRead;
    use std::net::TcpListener;

    #[test]
    fn test_semver_comparison_and_prerelease() {
        assert_eq!(normalize_version("v0.2.0"), "0.2.0");
        assert_eq!(normalize_version(" V1.2.3-rc.1 "), "1.2.3-rc.1");

        assert!(is_newer_version("0.2.0", "0.2.1"));
        assert!(is_newer_version("0.2.0", "0.3.0"));
        assert!(is_newer_version("0.2.0", "v1.0.0"));
        assert!(!is_newer_version("0.2.0", "0.2.0"));
        assert!(!is_newer_version("0.2.1", "0.2.0"));

        // 预发布号优先级符合 SemVer 2.0：0.3.0-rc.1 < 0.3.0-rc.2 < 0.3.0
        assert!(is_newer_version("0.3.0-rc.1", "0.3.0-rc.2"));
        assert!(is_newer_version("0.3.0-rc.2", "0.3.0"));
        assert!(!is_newer_version("0.3.0", "0.3.0-rc.1"));
        assert!(!is_newer_version("dev", "0.3.0"));
    }

    #[test]
    fn test_select_release_asset_for_all_platforms() {
        let assets = vec![
            ReleaseAsset {
                name: "GestureGear_0.3.0_darwin_arm64.dmg".into(),
                browser_download_url: "https://github.com/Sunshow/gesturegear/releases/download/v0.3.0/GestureGear_0.3.0_darwin_arm64.dmg".into(),
                size: 2_400_000,
            },
            ReleaseAsset {
                name: "GestureGear_0.3.0_darwin_x64.dmg".into(),
                browser_download_url: "https://github.com/Sunshow/gesturegear/releases/download/v0.3.0/GestureGear_0.3.0_darwin_x64.dmg".into(),
                size: 2_500_000,
            },
            ReleaseAsset {
                name: "GestureGear_0.3.0_linux_x64.tar.gz".into(),
                browser_download_url: "https://github.com/Sunshow/gesturegear/releases/download/v0.3.0/GestureGear_0.3.0_linux_x64.tar.gz".into(),
                size: 1_800_000,
            },
            ReleaseAsset {
                name: "GestureGear_0.3.0_linux_arm64.tar.gz".into(),
                browser_download_url: "https://github.com/Sunshow/gesturegear/releases/download/v0.3.0/GestureGear_0.3.0_linux_arm64.tar.gz".into(),
                size: 1_750_000,
            },
            ReleaseAsset {
                name: "checksums.txt".into(),
                browser_download_url: "https://github.com/Sunshow/gesturegear/releases/download/v0.3.0/checksums.txt".into(),
                size: 380,
            },
        ];

        let mac_arm = select_release_asset(&assets, "macos", "aarch64").unwrap();
        assert_eq!(mac_arm.asset.name, "GestureGear_0.3.0_darwin_arm64.dmg");
        assert!(mac_arm.checksums_url.ends_with("/checksums.txt"));

        let mac_x64 = select_release_asset(&assets, "darwin", "x86_64").unwrap();
        assert_eq!(mac_x64.asset.name, "GestureGear_0.3.0_darwin_x64.dmg");

        let lin_x64 = select_release_asset(&assets, "linux", "x86_64").unwrap();
        assert_eq!(lin_x64.asset.name, "GestureGear_0.3.0_linux_x64.tar.gz");

        let lin_arm = select_release_asset(&assets, "linux", "aarch64").unwrap();
        assert_eq!(lin_arm.asset.name, "GestureGear_0.3.0_linux_arm64.tar.gz");
    }

    #[test]
    fn test_parse_checksums_and_url_validation() {
        let sha_a = "a3f5c8e90123456789abcdef0123456789abcdef0123456789abcdef01234567";
        let sha_b = "B4E6D9F00123456789ABCDEF0123456789ABCDEF0123456789ABCDEF76543210";
        let raw = format!(
            "# GestureGear SHA-256\n{}  dist/GestureGear_0.3.0_darwin_arm64.dmg\n{} *GestureGear_0.3.0_linux_x64.tar.gz\n",
            sha_a, sha_b
        );
        let map = parse_checksums_txt(&raw);
        assert_eq!(
            map.get("GestureGear_0.3.0_darwin_arm64.dmg").map(String::as_str),
            Some(sha_a)
        );
        assert_eq!(
            map.get("GestureGear_0.3.0_linux_x64.tar.gz").map(String::as_str),
            Some(sha_b.to_ascii_lowercase().as_str())
        );

        assert!(validate_remote_url("https://api.github.com/repos/Sunshow/gesturegear/releases/latest").is_ok());
        assert!(validate_remote_url("http://127.0.0.1:18923/releases/latest").is_ok());
        assert!(validate_remote_url("http://evil.example.com/payload.dmg").is_err());
        assert!(validate_remote_url("file:///etc/passwd").is_err());
    }

    #[test]
    fn test_resolve_mac_app_bundle_path() {
        assert_eq!(
            resolve_mac_app_bundle_from_exe_path(Path::new(
                "/Applications/GestureGear.app/Contents/MacOS/gesturegear"
            )),
            Some(PathBuf::from("/Applications/GestureGear.app"))
        );
        assert_eq!(
            resolve_mac_app_bundle_from_exe_path(Path::new("/usr/local/bin/gesturegear")),
            None
        );
    }

    #[test]
    fn test_extract_elf_from_linux_tar_gz_and_reject_invalid() {
        let tmp_dir = unique_temp_path(&env::temp_dir(), "gg-updater-tar-test-");
        fs::create_dir_all(&tmp_dir).unwrap();
        let tar_path = tmp_dir.join("GestureGear_0.3.0_linux_x64.tar.gz");

        let mut fake_elf = vec![0x7f, b'E', b'L', b'F'];
        fake_elf.extend_from_slice(b"gesturegear-linux-test-payload");

        {
            let tar_file = File::create(&tar_path).unwrap();
            let enc = GzEncoder::new(tar_file, Compression::default());
            let mut builder = tar::Builder::new(enc);
            let mut header = tar::Header::new_gnu();
            header.set_size(fake_elf.len() as u64);
            header.set_mode(0o755);
            header.set_cksum();
            builder
                .append_data(&mut header, "gesturegear", fake_elf.as_slice())
                .unwrap();
            builder.finish().unwrap();
        }

        let out_bin = tmp_dir.join("extracted-gesturegear");
        extract_binary_from_linux_tar_gz(&tar_path, &out_bin).unwrap();
        let extracted = fs::read(&out_bin).unwrap();
        assert_eq!(extracted, fake_elf);

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_end_to_end_http_download_and_sha256_tamper_rejection() {
        let payload = b"GestureGear-DMG-Binary-Stream-Payload-For-SHA256-Test".repeat(64);
        let mut hasher = Sha256::new();
        hasher.update(&payload);
        let real_sha = hex_encode_lower(&hasher.finalize());

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let payload_srv = payload.clone();
        let sha_srv = real_sha.clone();

        let srv = thread::spawn(move || {
            for _ in 0..3 {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                let mut reader = std::io::BufReader::new(stream.try_clone().unwrap());
                let mut req_line = String::new();
                let _ = reader.read_line(&mut req_line);
                loop {
                    let mut h = String::new();
                    if reader.read_line(&mut h).unwrap_or(0) == 0 || h.trim().is_empty() {
                        break;
                    }
                }
                if req_line.contains("/checksums.txt") {
                    let body = format!("{}  GestureGear_9.9.9_darwin_arm64.dmg\n", sha_srv);
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(resp.as_bytes());
                } else {
                    let resp_hdr = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        payload_srv.len()
                    );
                    let _ = stream.write_all(resp_hdr.as_bytes());
                    let _ = stream.write_all(&payload_srv);
                }
            }
        });

        let tmp_dir = unique_temp_path(&env::temp_dir(), "gg-updater-dl-test-");
        fs::create_dir_all(&tmp_dir).unwrap();
        let cancel = AtomicBool::new(false);

        let checksum_url = format!("http://{}/checksums.txt", addr);
        let pkg_url = format!("http://{}/GestureGear_9.9.9_darwin_arm64.dmg", addr);

        let fetched_sha = fetch_expected_checksum(
            &checksum_url,
            "GestureGear_9.9.9_darwin_arm64.dmg",
            "0.2.0",
            &tmp_dir,
            &cancel,
        )
        .unwrap();
        assert_eq!(fetched_sha, real_sha);

        // 1. 正确 SHA-256 下载校验应成功落盘
        let dest_ok = tmp_dir.join("ok.dmg");
        let mut saw_progress = false;
        download_and_verify_asset(
            &pkg_url,
            &dest_ok,
            payload.len() as u64,
            &fetched_sha,
            "0.2.0",
            &cancel,
            |dl, total| {
                if dl > 0 && total > 0 {
                    saw_progress = true;
                }
            },
        )
        .unwrap();
        assert!(saw_progress);
        assert_eq!(fs::read(&dest_ok).unwrap(), payload);

        // 2. 篡改后的期望 SHA-256 必须被拦截并清理临时文件
        let dest_bad = tmp_dir.join("tampered.dmg");
        let bad_sha = "0000000000000000000000000000000000000000000000000000000000000000";
        let err = download_and_verify_asset(
            &pkg_url,
            &dest_bad,
            payload.len() as u64,
            bad_sha,
            "0.2.0",
            &cancel,
            |_, _| {},
        );
        assert!(err.is_err());
        assert!(!dest_bad.exists());

        let _ = srv.join();
        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_updater_service_state_machine_with_mock_github_api() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let srv = thread::spawn(move || {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            let mut reader = std::io::BufReader::new(stream.try_clone().unwrap());
            loop {
                let mut h = String::new();
                if reader.read_line(&mut h).unwrap_or(0) == 0 || h.trim().is_empty() {
                    break;
                }
            }
            let json_body = format!(
                r###"{{
                    "tag_name": "v9.8.7",
                    "name": "GestureGear v9.8.7",
                    "body": "## 更新内容\n- 支持自动更新",
                    "html_url": "https://github.com/Sunshow/gesturegear/releases/tag/v9.8.7",
                    "draft": false,
                    "prerelease": false,
                    "published_at": "2026-12-26T02:00:00Z",
                    "assets": [
                        {{
                            "name": "GestureGear_9.8.7_darwin_arm64.dmg",
                            "browser_download_url": "http://{addr}/GestureGear_9.8.7_darwin_arm64.dmg",
                            "size": 2456789
                        }},
                        {{
                            "name": "GestureGear_9.8.7_darwin_x64.dmg",
                            "browser_download_url": "http://{addr}/GestureGear_9.8.7_darwin_x64.dmg",
                            "size": 2556789
                        }},
                        {{
                            "name": "GestureGear_9.8.7_linux_x64.tar.gz",
                            "browser_download_url": "http://{addr}/GestureGear_9.8.7_linux_x64.tar.gz",
                            "size": 1856789
                        }},
                        {{
                            "name": "GestureGear_9.8.7_linux_arm64.tar.gz",
                            "browser_download_url": "http://{addr}/GestureGear_9.8.7_linux_arm64.tar.gz",
                            "size": 1756789
                        }},
                        {{
                            "name": "checksums.txt",
                            "browser_download_url": "http://{addr}/checksums.txt",
                            "size": 320
                        }}
                    ]
                }}"###
            );
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                json_body.len(),
                json_body
            );
            let _ = stream.write_all(resp.as_bytes());
        });

        let tmp_updates = unique_temp_path(&env::temp_dir(), "gg-updater-svc-test-");
        fs::create_dir_all(&tmp_updates).unwrap();
        let notified = Arc::new(AtomicBool::new(false));
        let notified_cb = notified.clone();

        let handle = UpdaterHandle {
            inner: Arc::new(UpdaterInner {
                updates_dir: tmp_updates.clone(),
                api_url: format!("http://{}/repos/Sunshow/gesturegear/releases/latest", addr),
                current_version: "0.2.0".into(),
                target_os: env::consts::OS.to_string(),
                target_arch: env::consts::ARCH.to_string(),
                initial_delay: DEFAULT_INITIAL_CHECK_DELAY,
                periodic_interval: DEFAULT_PERIODIC_CHECK_INTERVAL,
                installer: PlatformInstaller::detect(),
                on_change: Arc::new(move || {
                    notified_cb.store(true, AtomicOrdering::Relaxed);
                }),
                trigger_quit: Arc::new(|| {}),
                ui_dirty: AtomicBool::new(false),
                mu: Mutex::new(UpdaterMutable {
                    status: UpdateStatus {
                        current_version: "0.2.0".into(),
                        ..UpdateStatus::default()
                    },
                    latest_asset: None,
                    auto_check_enabled: true,
                    check_inflight: false,
                    download_gen: 0,
                    download_cancel: None,
                    started: false,
                    stopping: false,
                }),
                cv: Condvar::new(),
            }),
        };

        let st = handle.check_for_updates_blocking().unwrap();
        assert_eq!(st.state, UpdateState::Available);
        assert_eq!(st.latest_version, "9.8.7");
        assert!(st.has_newer_version());
        assert_eq!(st.tray_menu_label(), "发现新版本 v9.8.7…");
        assert!(!st.asset_name.is_empty());
        assert!(notified.load(AtomicOrdering::Relaxed));
        assert!(handle.take_ui_dirty());

        let _ = srv.join();
        let _ = fs::remove_dir_all(&tmp_updates);
    }
}
