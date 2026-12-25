//! Update from the GitHub releases of the repository: finds the newest one, downloads the .zip,
//! checks the SHA-256 GitHub states, swaps the program and goes back by itself if the new one does
//! not open. Only the program file is touched.

use sha2::{Digest, Sha256};
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

pub const REPO: &str = "FelipeWASD83/raio-x-do-disco";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const EXE: &str = "raio-x-do-disco.exe";
const LARGEST: u64 = 100 * 1024 * 1024;
const DETACHED: u32 = 0x0000_0008 | 0x0000_0200;
const NO_WINDOW: u32 = 0x0800_0000;
/// How long an answer of GitHub is good for, unless the button is pressed.
const REMEMBERED: Duration = Duration::from_secs(6 * 3600);

#[derive(Clone, Debug)]
pub struct Release {
    pub version: String,
    pub notes: String,
    asset: String,
    digest: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Error {
    Offline,
    NotFound,
    Refused,
    /// Missing or different checksum, or a package that is not what it says.
    Broken,
    /// Running from where it was compiled: that one is updated with git.
    Development,
    CannotReplace,
}

fn numbers(v: &str) -> [u32; 3] {
    let mut parts = v.trim().trim_start_matches(['v', 'V']).split('.').map(|p| p.parse().unwrap_or(0));
    std::array::from_fn(|_| parts.next().unwrap_or(0))
}

pub fn newer(a: &str, b: &str) -> bool {
    numbers(a) > numbers(b)
}

/// A program without console cannot print, so `--version` answers through its exit code.
pub fn version_code(v: &str) -> i32 {
    let [x, y, z] = numbers(v);
    (x * 10_000 + y * 100 + z) as i32
}

fn data() -> PathBuf {
    let dir = std::env::var_os("LOCALAPPDATA").map_or_else(std::env::temp_dir, PathBuf::from).join("raio-x-do-disco");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn marker() -> PathBuf {
    data().join("update-ok")
}

fn sibling(exe: &Path, what: &str) -> PathBuf {
    exe.with_extension(format!("{what}.exe"))
}

fn get(url: &str, accept: &str) -> Result<Vec<u8>, Error> {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    if !url.starts_with("https://api.github.com/") {
        return Err(Error::Broken);
    }
    let agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .https_only(true)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(Duration::from_secs(300)))
        .tls_config(TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build())
        .build()
        .new_agent();
    let request = agent.get(url).header("Accept", accept).header("User-Agent", format!("raio-x-do-disco/{VERSION}"));
    let answer = request.call().map_err(|_| Error::Offline)?;
    match answer.status().as_u16() {
        200 => {}
        404 => return Err(Error::NotFound),
        401 | 403 | 429 => return Err(Error::Refused),
        _ => return Err(Error::Offline),
    }
    let mut bytes = Vec::new();
    answer.into_body().into_reader().take(LARGEST).read_to_end(&mut bytes).map_err(|_| Error::Offline)?;
    Ok(bytes)
}

/// `None`: this is already the newest. Unless `now`, an answer of the last hours will do.
pub fn check(now: bool) -> Result<Option<Release>, Error> {
    let kept = data().join("latest-release.json");
    let recent = || {
        let age = std::fs::metadata(&kept).ok()?.modified().ok()?.elapsed().ok()?;
        if age < REMEMBERED { std::fs::read(&kept).ok() } else { None }
    };
    if !now && let Some(json) = recent() {
        return read_release(&json);
    }
    let json = get(&format!("https://api.github.com/repos/{REPO}/releases/latest"), "application/vnd.github+json")?;
    let release = read_release(&json)?;
    let _ = std::fs::write(&kept, &json);
    Ok(release)
}

fn read_release(json: &[u8]) -> Result<Option<Release>, Error> {
    let r: serde_json::Value = serde_json::from_slice(json).map_err(|_| Error::Broken)?;
    let text = |v: &serde_json::Value| v.as_str().unwrap_or_default().to_owned();
    let version = text(&r["tag_name"]).trim_start_matches(['v', 'V']).to_owned();
    if !newer(&version, VERSION) {
        return Ok(None);
    }
    let asset = r["assets"]
        .as_array()
        .and_then(|a| a.iter().find(|a| a["name"].as_str().is_some_and(|n| n.ends_with(".zip"))))
        .ok_or(Error::Broken)?;
    Ok(Some(Release { version, notes: text(&r["body"]), asset: text(&asset["url"]), digest: text(&asset["digest"]) }))
}

fn unpack(package: &[u8], digest: &str) -> Result<Vec<u8>, Error> {
    let expected = digest.strip_prefix("sha256:").ok_or(Error::Broken)?;
    let got: String = Sha256::digest(package).iter().map(|b| format!("{b:02x}")).collect();
    if !got.eq_ignore_ascii_case(expected) {
        return Err(Error::Broken);
    }
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(package)).map_err(|_| Error::Broken)?;
    let mut program = Vec::new();
    zip.by_name(EXE).map_err(|_| Error::Broken)?.take(LARGEST).read_to_end(&mut program).map_err(|_| Error::Broken)?;
    Ok(program)
}

fn in_development(exe: &Path) -> bool {
    exe.parent().and_then(Path::parent).is_some_and(|p| p.ends_with("target"))
}

/// On `Ok` the app must close: the new version is starting, watched by the old one.
pub fn install(release: &Release) -> Result<(), Error> {
    let exe = std::env::current_exe().map_err(|_| Error::CannotReplace)?;
    if in_development(&exe) {
        return Err(Error::Development);
    }
    let program = unpack(&get(&release.asset, "application/octet-stream")?, &release.digest)?;
    replace(&exe, &program, &release.version)
}

fn replace(exe: &Path, program: &[u8], version: &str) -> Result<(), Error> {
    let staged = sibling(exe, "new");
    std::fs::write(&staged, program).map_err(|_| Error::CannotReplace)?;
    // It has to run here, and be the version it says it is, before it takes the place of this one.
    let says = Command::new(&staged).arg("--version").creation_flags(NO_WINDOW).status().ok().and_then(|s| s.code());
    if says != Some(version_code(version)) {
        let _ = std::fs::remove_file(&staged);
        return Err(Error::Broken);
    }
    let old = sibling(exe, "old");
    let _ = std::fs::remove_file(&old);
    let _ = std::fs::remove_file(marker());
    std::fs::rename(exe, &old).map_err(|_| Error::CannotReplace)?;
    if std::fs::rename(&staged, exe).is_err() {
        let _ = std::fs::rename(&old, exe);
        return Err(Error::CannotReplace);
    }
    let started = Command::new(exe).arg("--after-update").creation_flags(DETACHED).spawn();
    let watched = started
        .and_then(|child| Command::new(&old).args(["--watch-update", &child.id().to_string()]).creation_flags(DETACHED).spawn());
    if watched.is_err() {
        let _ = std::fs::remove_file(exe);
        let _ = std::fs::rename(&old, exe);
        return Err(Error::CannotReplace);
    }
    Ok(())
}

/// The new version calls this once its window is up.
pub fn started() {
    if std::env::args().any(|a| a == "--after-update") {
        let _ = std::fs::write(marker(), std::process::id().to_string());
    }
}

/// Runs as the old program: puts itself back if the new one dies or never shows its window.
pub fn watch(pid: u32) {
    let start = Instant::now();
    loop {
        if std::fs::read_to_string(marker()).is_ok_and(|s| s.trim() == pid.to_string()) {
            return;
        }
        if !alive(pid) || start.elapsed() > Duration::from_secs(90) {
            break;
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    kill(pid);
    std::thread::sleep(Duration::from_secs(1));
    let Ok(old) = std::env::current_exe() else { return };
    // "x.old.exe" back to "x.exe".
    let exe = old.with_extension("").with_extension("exe");
    let _ = std::fs::rename(&exe, sibling(&exe, "failed"));
    // A rename needs no free space, and a full disk is a likely reason to be using this app.
    if std::fs::rename(&old, &exe).is_ok() || std::fs::copy(&old, &exe).is_ok() {
        let _ = Command::new(&exe).creation_flags(DETACHED).spawn();
    } else {
        let _ = std::fs::rename(sibling(&exe, "failed"), &exe);
    }
}

/// What a finished update leaves behind.
pub fn clean() {
    if let Ok(exe) = std::env::current_exe() {
        for what in ["old", "failed", "new"] {
            let _ = std::fs::remove_file(sibling(&exe, what));
        }
    }
    let _ = std::fs::remove_file(marker());
}

fn alive(pid: u32) -> bool {
    use windows::Win32::Foundation::{CloseHandle, WAIT_TIMEOUT};
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else { return false };
        let running = WaitForSingleObject(h, 0) == WAIT_TIMEOUT;
        let _ = CloseHandle(h);
        running
    }
}

fn kill(pid: u32) {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};
    unsafe {
        if let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, pid) {
            let _ = TerminateProcess(h, 1);
            let _ = CloseHandle(h);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn package(name: &str, content: &[u8]) -> (Vec<u8>, String) {
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        z.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(content).unwrap();
        let bytes = z.finish().unwrap().into_inner();
        let sum: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
        (bytes, format!("sha256:{sum}"))
    }

    #[test]
    fn only_a_package_that_matches_is_accepted() {
        let (bytes, sum) = package(EXE, b"program");
        assert_eq!(unpack(&bytes, &sum).unwrap(), b"program");
        assert_eq!(unpack(&bytes, ""), Err(Error::Broken));
        assert_eq!(unpack(&bytes[1..], &sum), Err(Error::Broken));
        let (bytes, sum) = package("other.exe", b"program");
        assert_eq!(unpack(&bytes, &sum), Err(Error::Broken));
    }

    /// The swap for real, with windows: `RAIOX_EXE` is a copy, in a folder of its own, that gets
    /// replaced by `RAIOX_NEW`, which says it is version `RAIOX_VERSION`.
    #[test]
    #[ignore = "opens windows; needs two programs"]
    fn swaps_for_real() {
        let of = |name| std::env::var(name).unwrap();
        replace(Path::new(&of("RAIOX_EXE")), &std::fs::read(of("RAIOX_NEW")).unwrap(), &of("RAIOX_VERSION")).unwrap();
    }

    /// The package on GitHub is one this program would take.
    #[test]
    #[ignore = "asks GitHub; needs the release published"]
    fn the_published_package_is_accepted() {
        let json = get(&format!("https://api.github.com/repos/{REPO}/releases/latest"), "application/vnd.github+json").unwrap();
        assert!(read_release(&json).unwrap().is_none(), "there is a newer version than this one");
        let as_newer = String::from_utf8(json).unwrap().replacen(&format!("\"v{VERSION}\""), "\"v99.0.0\"", 1);
        let release = read_release(as_newer.as_bytes()).unwrap().unwrap();
        assert!(!release.notes.is_empty());
        let program = unpack(&get(&release.asset, "application/octet-stream").unwrap(), &release.digest).unwrap();
        let exe = std::env::temp_dir().join("raiox-published.exe");
        std::fs::write(&exe, program).unwrap();
        let says = Command::new(&exe).arg("--version").status().unwrap().code();
        std::fs::remove_file(exe).unwrap();
        assert_eq!(says, Some(version_code(VERSION)));
    }

    #[test]
    fn versions_and_releases() {
        assert!(newer("1.10.0", "1.9.9") && newer("v3.0.1", "3.0.0") && !newer("3.0.0", "3.0.0"));
        assert_eq!(version_code("1.2.3"), 10203);
        assert!(read_release(br#"{"tag_name":"v0.0.1","assets":[]}"#).unwrap().is_none());
        let new = br#"{"tag_name":"v99.0.0","body":"n","assets":[{"name":"a.zip","url":"u","digest":"sha256:0"}]}"#;
        assert_eq!(read_release(new).unwrap().unwrap().version, "99.0.0");
        assert_eq!(read_release(br#"{"tag_name":"v99.0.0","assets":[]}"#).err(), Some(Error::Broken));
        assert_eq!(read_release(br#"{"message":"rate limit"}"#).unwrap().map(|r| r.version), None);
    }

    #[test]
    fn names_next_to_the_program() {
        let exe = Path::new(r"C:\x\raio-x-do-disco.exe");
        let old = sibling(exe, "old");
        assert_eq!(old, Path::new(r"C:\x\raio-x-do-disco.old.exe"));
        assert_eq!(old.with_extension("").with_extension("exe"), exe);
        assert!(in_development(Path::new(r"C:\p\target\release\raio-x-do-disco.exe")));
        assert!(!in_development(exe));
    }

    #[test]
    fn only_github_is_asked() {
        assert_eq!(get("https://example.com/x", "").err(), Some(Error::Broken));
        assert_eq!(get("http://api.github.com/x", "").err(), Some(Error::Broken));
    }
}
