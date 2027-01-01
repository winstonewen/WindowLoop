use super::*;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use windows_sys::Win32::{Networking::WinHttp::*, Security::Cryptography::*};

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const LATEST_RELEASE_URL: &str =
    "https://api.github.com/repos/winstonewen/WindowLoop/releases/latest";
const ALLOWED_DOWNLOAD_PREFIX: &str =
    "https://github.com/winstonewen/WindowLoop/releases/download/";
const ASSET_EXE: &str = "WindowLoop.exe";
const ASSET_SUMS: &str = "SHA256SUMS.txt";
const MIN_EXE_BYTES: usize = 64 * 1024;
const MAX_EXE_BYTES: usize = 32 * 1024 * 1024;
const MAX_META_BYTES: usize = 512 * 1024;

static UPDATING: AtomicBool = AtomicBool::new(false);
static PENDING_NOTICE: OnceLock<Mutex<Option<UpdateNotice>>> = OnceLock::new();

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateNotice {
    Ready { manual: bool },
    UpToDate,
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ReleaseInfo {
    tag: String,
    exe_url: String,
    sums_url: String,
}

fn notice_slot() -> &'static Mutex<Option<UpdateNotice>> {
    PENDING_NOTICE.get_or_init(|| Mutex::new(None))
}

pub fn take_notice() -> Option<UpdateNotice> {
    notice_slot().lock().ok().and_then(|mut g| g.take())
}

pub fn start_check(manual: bool) -> bool {
    if UPDATING
        .compare_exchange(false, true, SeqCst, SeqCst)
        .is_err()
    {
        return false;
    }
    std::thread::spawn(move || {
        let notice = match check_and_stage() {
            Ok(Some(_version)) => Some(UpdateNotice::Ready { manual }),
            Ok(None) => manual.then_some(UpdateNotice::UpToDate),
            Err(err) => manual.then_some(UpdateNotice::Failed(err)),
        };
        UPDATING.store(false, SeqCst);
        if let Some(n) = notice {
            if let Ok(mut g) = notice_slot().lock() {
                *g = Some(n);
            }
            unsafe { send(UPDATE_EVENT, 0, 0) };
        }
    });
    true
}

pub fn parse_wait_pid() -> Option<u32> {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--wait-pid" {
            return args.next().and_then(|v| v.parse::<u32>().ok());
        }
    }
    None
}

pub unsafe fn wait_for_pid(pid: u32) {
    if pid == 0 || pid == GetCurrentProcessId() {
        return;
    }
    let h = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
    if !h.is_null() {
        WaitForSingleObject(h, 5000);
        CloseHandle(h);
    }
}

fn sibling_paths(exe: &Path) -> (PathBuf, PathBuf, PathBuf) {
    let name = exe
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(ASSET_EXE);
    (
        exe.with_file_name(format!("{name}.new.part")),
        exe.with_file_name(format!("{name}.new")),
        exe.with_file_name(format!("{name}.old")),
    )
}

fn cleanup_staged_for(exe: &Path, is_primary: bool) {
    if !is_primary {
        return;
    }
    let (part, staged, old) = sibling_paths(exe);
    let _ = std::fs::remove_file(&part);
    let _ = std::fs::remove_file(&staged);
    for _ in 0..10 {
        if !old.exists() || std::fs::remove_file(&old).is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(80));
    }
}

pub fn cleanup_old_exe(is_primary: bool) {
    if !is_primary {
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    cleanup_staged_for(&exe, true);
}

fn validate_staged_exe(staged: &Path) -> Result<(), String> {
    let meta = std::fs::metadata(staged).map_err(|_| {
        i18n::tr("未找到已下载的更新文件。", "Staged update file not found.").to_string()
    })?;
    let len = meta.len() as usize;
    if !meta.is_file() || !(MIN_EXE_BYTES..=MAX_EXE_BYTES).contains(&len) {
        return Err("staged update file has invalid size".into());
    }
    let mut header = [0u8; 2];
    let mut file = std::fs::File::open(staged).map_err(|e| format!("open staged exe: {e}"))?;
    use std::io::Read;
    file.read_exact(&mut header)
        .map_err(|e| format!("read staged exe header: {e}"))?;
    if &header != b"MZ" {
        return Err("staged update file is not a valid Windows executable".into());
    }
    Ok(())
}

fn apply_staged_for<F>(exe: &Path, spawn_fn: F) -> Result<(), String>
where
    F: FnOnce(&Path) -> std::io::Result<()>,
{
    let (_, staged, old) = sibling_paths(exe);
    validate_staged_exe(&staged)?;
    let _ = std::fs::remove_file(&old);
    std::fs::rename(exe, &old).map_err(|e| format!("rename current exe: {e}"))?;
    if let Err(e) = std::fs::rename(&staged, exe) {
        let _ = std::fs::rename(&old, exe);
        return Err(format!("promote new exe: {e}"));
    }
    if let Err(e) = spawn_fn(exe) {
        // Restore previous binary if launching the updated one fails.
        let _ = std::fs::rename(exe, &staged);
        let _ = std::fs::rename(&old, exe);
        return Err(format!("launch updated exe: {e}"));
    }
    Ok(())
}

pub fn apply_and_restart() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    apply_staged_for(&exe, |path| {
        let mut cmd = std::process::Command::new(path);
        cmd.arg("--wait-pid").arg(std::process::id().to_string());
        if let Some(dir) = path.parent() {
            cmd.current_dir(dir);
        }
        cmd.spawn().map(|_| ())
    })
}

fn check_and_stage() -> Result<Option<String>, String> {
    let json_bytes = http_get(LATEST_RELEASE_URL, MAX_META_BYTES)?;
    let json =
        std::str::from_utf8(&json_bytes).map_err(|_| "invalid UTF-8 response".to_string())?;
    let release = parse_release_json(json)
        .ok_or_else(|| "unable to parse GitHub release metadata".to_string())?;
    if !is_newer(&release.tag, CURRENT_VERSION) {
        return Ok(None);
    }
    if !release.exe_url.starts_with(ALLOWED_DOWNLOAD_PREFIX)
        || !release.sums_url.starts_with(ALLOWED_DOWNLOAD_PREFIX)
    {
        return Err("unexpected release asset URL".into());
    }
    let sums_bytes = http_get(&release.sums_url, 64 * 1024)?;
    let sums_text =
        std::str::from_utf8(&sums_bytes).map_err(|_| "invalid SHA256SUMS.txt".to_string())?;
    let expected_sha = parse_sha256sums(sums_text, ASSET_EXE)
        .ok_or_else(|| "WindowLoop.exe checksum missing in SHA256SUMS.txt".to_string())?;

    let exe_bytes = http_get(&release.exe_url, MAX_EXE_BYTES)?;
    if exe_bytes.len() < MIN_EXE_BYTES || !exe_bytes.starts_with(b"MZ") {
        return Err("downloaded file is not a valid Windows executable".into());
    }
    let actual_sha = sha256_hex(&exe_bytes)?;
    if !actual_sha.eq_ignore_ascii_case(&expected_sha) {
        return Err("SHA-256 checksum mismatch".into());
    }

    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let (part, staged, _) = sibling_paths(&exe);
    let _ = std::fs::remove_file(&part);
    let _ = std::fs::remove_file(&staged);
    std::fs::write(&part, &exe_bytes).map_err(|e| format!("write staged exe: {e}"))?;
    if let Err(e) = std::fs::rename(&part, &staged) {
        let _ = std::fs::remove_file(&part);
        return Err(format!("finalize staged exe: {e}"));
    }
    Ok(Some(release.tag))
}

fn parse_semver(raw: &str) -> Option<(u32, u32, u32)> {
    let s = raw.trim().trim_start_matches(['v', 'V']);
    if s.contains('-') || s.contains('+') {
        return None;
    }
    let mut parts = s.split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next()?.parse::<u32>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u32>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

pub fn is_newer(remote_tag: &str, current: &str) -> bool {
    match (parse_semver(remote_tag), parse_semver(current)) {
        (Some(r), Some(c)) => r > c,
        _ => false,
    }
}

fn parse_sha256sums(text: &str, target_file: &str) -> Option<String> {
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let hash = parts.next()?;
        let name = parts.next()?.trim_start_matches('*');
        if hash.len() == 64
            && hash.bytes().all(|b| b.is_ascii_hexdigit())
            && name.eq_ignore_ascii_case(target_file)
        {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

// Minimal, depth-aware JSON scanner for GitHub's `/releases/latest` payload.
struct JsonCursor<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> JsonCursor<'a> {
    fn new(s: &'a str) -> Self {
        Self {
            b: s.as_bytes(),
            i: 0,
        }
    }
    fn ws(&mut self) {
        while self.i < self.b.len() && self.b[self.i].is_ascii_whitespace() {
            self.i += 1;
        }
    }
    fn peek(&mut self) -> Option<u8> {
        self.ws();
        self.b.get(self.i).copied()
    }
    fn eat(&mut self, ch: u8) -> bool {
        self.ws();
        if self.b.get(self.i) == Some(&ch) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn string(&mut self) -> Option<String> {
        if !self.eat(b'"') {
            return None;
        }
        let mut out = String::new();
        while self.i < self.b.len() {
            let c = self.b[self.i];
            self.i += 1;
            match c {
                b'"' => return Some(out),
                b'\\' => {
                    let esc = *self.b.get(self.i)?;
                    self.i += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{0008}'),
                        b'f' => out.push('\u{000C}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let hex = std::str::from_utf8(self.b.get(self.i..self.i + 4)?).ok()?;
                            self.i += 4;
                            let code = u16::from_str_radix(hex, 16).ok()?;
                            if let Some(ch) = char::from_u32(code as u32) {
                                out.push(ch);
                            }
                        }
                        _ => return None,
                    }
                }
                _ => {
                    // Copy UTF-8 bytes directly.
                    let start = self.i - 1;
                    while self.i < self.b.len() && self.b[self.i] != b'"' && self.b[self.i] != b'\\'
                    {
                        self.i += 1;
                    }
                    out.push_str(std::str::from_utf8(&self.b[start..self.i]).ok()?);
                }
            }
        }
        None
    }
    fn bool_val(&mut self) -> Option<bool> {
        self.ws();
        if self.b[self.i..].starts_with(b"true") {
            self.i += 4;
            Some(true)
        } else if self.b[self.i..].starts_with(b"false") {
            self.i += 5;
            Some(false)
        } else {
            None
        }
    }
    fn skip_value(&mut self) -> Option<()> {
        match self.peek()? {
            b'"' => {
                self.string()?;
                Some(())
            }
            b'{' => {
                self.i += 1;
                if self.eat(b'}') {
                    return Some(());
                }
                loop {
                    self.string()?;
                    if !self.eat(b':') {
                        return None;
                    }
                    self.skip_value()?;
                    if self.eat(b',') {
                        continue;
                    }
                    return self.eat(b'}').then_some(());
                }
            }
            b'[' => {
                self.i += 1;
                if self.eat(b']') {
                    return Some(());
                }
                loop {
                    self.skip_value()?;
                    if self.eat(b',') {
                        continue;
                    }
                    return self.eat(b']').then_some(());
                }
            }
            _ => {
                while self.i < self.b.len()
                    && !matches!(
                        self.b[self.i],
                        b',' | b'}' | b']' | b' ' | b'\t' | b'\r' | b'\n'
                    )
                {
                    self.i += 1;
                }
                Some(())
            }
        }
    }
}

fn parse_release_json(json: &str) -> Option<ReleaseInfo> {
    let mut c = JsonCursor::new(json);
    if !c.eat(b'{') {
        return None;
    }
    let mut tag = None;
    let mut draft = false;
    let mut prerelease = false;
    let mut exe_url = None;
    let mut sums_url = None;
    if !c.eat(b'}') {
        loop {
            let key = c.string()?;
            if !c.eat(b':') {
                return None;
            }
            match key.as_str() {
                "tag_name" => tag = c.string(),
                "draft" => draft = c.bool_val().unwrap_or(false),
                "prerelease" => prerelease = c.bool_val().unwrap_or(false),
                "assets" => {
                    if !c.eat(b'[') {
                        return None;
                    }
                    if !c.eat(b']') {
                        loop {
                            if !c.eat(b'{') {
                                return None;
                            }
                            let mut a_name = None;
                            let mut a_url = None;
                            if !c.eat(b'}') {
                                loop {
                                    let ak = c.string()?;
                                    if !c.eat(b':') {
                                        return None;
                                    }
                                    match ak.as_str() {
                                        "name" => a_name = c.string(),
                                        "browser_download_url" => a_url = c.string(),
                                        _ => c.skip_value()?,
                                    }
                                    if c.eat(b',') {
                                        continue;
                                    }
                                    if !c.eat(b'}') {
                                        return None;
                                    }
                                    break;
                                }
                            }
                            if let (Some(name), Some(url)) = (a_name, a_url) {
                                if name.eq_ignore_ascii_case(ASSET_EXE) {
                                    exe_url = Some(url);
                                } else if name.eq_ignore_ascii_case(ASSET_SUMS) {
                                    sums_url = Some(url);
                                }
                            }
                            if c.eat(b',') {
                                continue;
                            }
                            if !c.eat(b']') {
                                return None;
                            }
                            break;
                        }
                    }
                }
                _ => c.skip_value()?,
            }
            if c.eat(b',') {
                continue;
            }
            if !c.eat(b'}') {
                return None;
            }
            break;
        }
    }
    if draft || prerelease {
        return None;
    }
    Some(ReleaseInfo {
        tag: tag?,
        exe_url: exe_url?,
        sums_url: sums_url?,
    })
}

fn parse_https_url(url: &str) -> Result<(String, u16, String), String> {
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| "only HTTPS URLs are allowed".to_string())?;
    let (authority, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => (
            h,
            p.parse::<u16>()
                .map_err(|_| "invalid port in URL".to_string())?,
        ),
        None => (authority, INTERNET_DEFAULT_HTTPS_PORT),
    };
    if host.is_empty() {
        return Err("empty host in URL".into());
    }
    Ok((host.to_string(), port, path.to_string()))
}

struct WinHttpGuard(*mut core::ffi::c_void);
impl Drop for WinHttpGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}

fn http_get(url: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
    let (host, port, path) = parse_https_url(url)?;
    unsafe {
        let ua = w(&format!("WindowLoop/{CURRENT_VERSION}"));
        let mut session = WinHttpOpen(
            ua.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        );
        if session.is_null() {
            session = WinHttpOpen(
                ua.as_ptr(),
                WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                null(),
                null(),
                0,
            );
        }
        if session.is_null() {
            return Err(format!("WinHttpOpen failed ({})", GetLastError()));
        }
        let _session = WinHttpGuard(session);
        WinHttpSetTimeouts(session, 10_000, 15_000, 15_000, 30_000);

        let conn = WinHttpConnect(session, w(&host).as_ptr(), port, 0);
        if conn.is_null() {
            return Err(format!("WinHttpConnect failed ({})", GetLastError()));
        }
        let _conn = WinHttpGuard(conn);

        let req = WinHttpOpenRequest(
            conn,
            w("GET").as_ptr(),
            w(&path).as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        );
        if req.is_null() {
            return Err(format!("WinHttpOpenRequest failed ({})", GetLastError()));
        }
        let _req = WinHttpGuard(req);

        let headers = w("Accept: application/vnd.github+json\r\n");
        if WinHttpSendRequest(req, headers.as_ptr(), u32::MAX, null(), 0, 0, 0) == 0 {
            return Err(format!("WinHttpSendRequest failed ({})", GetLastError()));
        }
        if WinHttpReceiveResponse(req, null_mut()) == 0 {
            return Err(format!(
                "WinHttpReceiveResponse failed ({})",
                GetLastError()
            ));
        }

        let mut status: u32 = 0;
        let mut status_len = size_of::<u32>() as u32;
        if WinHttpQueryHeaders(
            req,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&mut status as *mut u32).cast(),
            &mut status_len,
            null_mut(),
        ) == 0
        {
            return Err(format!("WinHttpQueryHeaders failed ({})", GetLastError()));
        }
        if status != 200 {
            return Err(format!("HTTP {status}"));
        }

        let mut body = Vec::new();
        loop {
            let mut avail: u32 = 0;
            if WinHttpQueryDataAvailable(req, &mut avail) == 0 {
                return Err(format!(
                    "WinHttpQueryDataAvailable failed ({})",
                    GetLastError()
                ));
            }
            if avail == 0 {
                break;
            }
            let chunk = (avail as usize).min(65536);
            if body.len().saturating_add(chunk) > max_bytes {
                return Err("response exceeded maximum allowed size".into());
            }
            let old_len = body.len();
            body.resize(old_len + chunk, 0);
            let mut read: u32 = 0;
            if WinHttpReadData(
                req,
                body[old_len..].as_mut_ptr().cast(),
                chunk as u32,
                &mut read,
            ) == 0
            {
                return Err(format!("WinHttpReadData failed ({})", GetLastError()));
            }
            body.truncate(old_len + read as usize);
            if read == 0 {
                break;
            }
        }
        Ok(body)
    }
}

fn sha256_hex(data: &[u8]) -> Result<String, String> {
    unsafe {
        let mut alg: BCRYPT_ALG_HANDLE = null_mut();
        let status = BCryptOpenAlgorithmProvider(&mut alg, BCRYPT_SHA256_ALGORITHM, null(), 0);
        if status < 0 {
            return Err(format!("BCryptOpenAlgorithmProvider failed ({status})"));
        }
        let mut hash: BCRYPT_HASH_HANDLE = null_mut();
        let res = (|| {
            let st = BCryptCreateHash(alg, &mut hash, null_mut(), 0, null(), 0, 0);
            if st < 0 {
                return Err(format!("BCryptCreateHash failed ({st})"));
            }
            if !data.is_empty() {
                let st = BCryptHashData(hash, data.as_ptr(), data.len() as u32, 0);
                if st < 0 {
                    return Err(format!("BCryptHashData failed ({st})"));
                }
            }
            let mut digest = [0u8; 32];
            let st = BCryptFinishHash(hash, digest.as_mut_ptr(), digest.len() as u32, 0);
            if st < 0 {
                return Err(format!("BCryptFinishHash failed ({st})"));
            }
            let mut hex = String::with_capacity(64);
            for b in digest {
                use std::fmt::Write;
                let _ = write!(&mut hex, "{b:02x}");
            }
            Ok(hex)
        })();
        if !hash.is_null() {
            BCryptDestroyHash(hash);
        }
        BCryptCloseAlgorithmProvider(alg, 0);
        res
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison() {
        assert!(is_newer("v0.2.2", "0.2.1"));
        assert!(is_newer("v0.2.10", "0.2.2"));
        assert!(is_newer("v1.0.0", "0.9.9"));
        assert!(!is_newer("v0.2.1", "0.2.1"));
        assert!(!is_newer("v0.2.0", "0.2.1"));
        assert!(!is_newer("v0.3.0-beta.1", "0.2.1"));
        assert!(!is_newer("invalid", "0.2.1"));
    }

    #[test]
    fn parses_github_release_json_with_nested_uploader() {
        let sample = r#"{
            "tag_name": "v0.2.2",
            "draft": false,
            "prerelease": false,
            "name": "v0.2.2",
            "assets": [
                {
                    "uploader": { "name": "WindowLoop.exe", "id": 1 },
                    "name": "SHA256SUMS.txt",
                    "browser_download_url": "https://github.com/winstonewen/WindowLoop/releases/download/v0.2.2/SHA256SUMS.txt"
                },
                {
                    "name": "WindowLoop.exe",
                    "browser_download_url": "https://github.com/winstonewen/WindowLoop/releases/download/v0.2.2/WindowLoop.exe"
                }
            ]
        }"#;
        let info = parse_release_json(sample).unwrap();
        assert_eq!(info.tag, "v0.2.2");
        assert_eq!(
            info.exe_url,
            "https://github.com/winstonewen/WindowLoop/releases/download/v0.2.2/WindowLoop.exe"
        );
        assert_eq!(
            info.sums_url,
            "https://github.com/winstonewen/WindowLoop/releases/download/v0.2.2/SHA256SUMS.txt"
        );

        let prerelease = sample.replace("\"prerelease\": false", "\"prerelease\": true");
        assert_eq!(parse_release_json(&prerelease), None);
    }

    #[test]
    fn parses_sha256sums_and_hashes_with_bcrypt() {
        let expected = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
        assert_eq!(sha256_hex(b"").unwrap(), expected);
        assert_eq!(
            sha256_hex(b"hello world").unwrap(),
            "b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9"
        );
        let sums = format!(
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef  WindowLoop-v0.2.2-x86_64-windows-portable.zip\r\n{expected}  WindowLoop.exe\r\n"
        );
        assert_eq!(
            parse_sha256sums(&sums, "WindowLoop.exe").as_deref(),
            Some(expected)
        );
        assert_eq!(
            parse_sha256sums("notahash WindowLoop.exe", "WindowLoop.exe"),
            None
        );
    }

    #[test]
    fn duplicate_instance_never_deletes_staged_update_and_missing_new_fails_safely() {
        let dir = std::env::temp_dir().join(format!(
            "windowloop-updater-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("WindowLoop.exe");
        let (part, staged, old) = sibling_paths(&exe);
        let orig_bytes = vec![b'M', b'Z', 1, 2, 3, 4];
        let mut valid_new = vec![0u8; MIN_EXE_BYTES];
        valid_new[0] = b'M';
        valid_new[1] = b'Z';
        valid_new[2] = 9;
        std::fs::write(&exe, &orig_bytes).unwrap();
        std::fs::write(&part, b"partial").unwrap();
        std::fs::write(&staged, &valid_new).unwrap();
        std::fs::write(&old, b"old").unwrap();

        // Duplicate instance (is_primary = false) must never remove staged or partial files.
        cleanup_staged_for(&exe, false);
        assert!(part.exists());
        assert!(staged.exists());
        assert!(old.exists());

        // Spawn failure rolls back both exe and staged file without losing the running binary.
        let err = apply_staged_for(&exe, |_| {
            Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "spawn denied",
            ))
        });
        assert!(err.is_err());
        assert_eq!(std::fs::read(&exe).unwrap(), orig_bytes);
        assert_eq!(std::fs::read(&staged).unwrap(), valid_new);
        assert!(!old.exists());

        // Primary instance cleanup removes staged/partial/old files.
        cleanup_staged_for(&exe, true);
        assert!(!part.exists());
        assert!(!staged.exists());
        assert!(!old.exists());

        // Missing .new fails cleanly before touching current exe or spawning.
        let mut spawned = false;
        let missing = apply_staged_for(&exe, |_| {
            spawned = true;
            Ok(())
        });
        assert!(missing.is_err());
        assert!(!spawned);
        assert_eq!(std::fs::read(&exe).unwrap(), orig_bytes);

        // Invalid (corrupt/small) .new also fails safely.
        std::fs::write(&staged, b"bad").unwrap();
        let bad = apply_staged_for(&exe, |_| {
            spawned = true;
            Ok(())
        });
        assert!(bad.is_err());
        assert!(!spawned);
        assert_eq!(std::fs::read(&exe).unwrap(), orig_bytes);

        // Valid .new + successful spawn replaces exe and moves previous binary to .old.
        std::fs::write(&staged, &valid_new).unwrap();
        let ok = apply_staged_for(&exe, |_| {
            spawned = true;
            Ok(())
        });
        assert!(ok.is_ok());
        assert!(spawned);
        assert_eq!(std::fs::read(&exe).unwrap(), valid_new);
        assert_eq!(std::fs::read(&old).unwrap(), orig_bytes);
        assert!(!staged.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore = "live GitHub network integration"]
    fn live_github_latest_release_and_checksum() {
        let json_bytes = http_get(LATEST_RELEASE_URL, MAX_META_BYTES).unwrap();
        let json = std::str::from_utf8(&json_bytes).unwrap();
        let rel = parse_release_json(json).expect("live release JSON should parse");
        assert!(rel.tag.starts_with('v'));
        assert!(rel.exe_url.starts_with(ALLOWED_DOWNLOAD_PREFIX));
        assert!(rel.sums_url.starts_with(ALLOWED_DOWNLOAD_PREFIX));
        let sums = http_get(&rel.sums_url, 64 * 1024).unwrap();
        let expected = parse_sha256sums(std::str::from_utf8(&sums).unwrap(), ASSET_EXE).unwrap();
        let exe = http_get(&rel.exe_url, MAX_EXE_BYTES).unwrap();
        assert!(exe.len() >= MIN_EXE_BYTES && exe.starts_with(b"MZ"));
        let actual = sha256_hex(&exe).unwrap();
        assert!(actual.eq_ignore_ascii_case(&expected));
    }
}
