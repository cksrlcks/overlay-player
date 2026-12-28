use std::path::Path;
use std::sync::OnceLock;
use std::{env, fs, io};

use serde::{Deserialize, Serialize};
use windows::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};
use windows::Win32::System::Com::Urlmon::URLOpenBlockingStreamW;
use windows::core::HSTRING;

const LATEST: &str = "https://api.github.com/repos/cksrlcks/overlay-player/releases/latest";
const DOWNLOADS: &str = "https://github.com/cksrlcks/overlay-player/releases/download";
const EXE: &str = "overlay-player.exe";

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    body: Option<String>,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    /// "sha256:…", computed by GitHub on upload.
    digest: Option<String>,
}

#[derive(Clone, Serialize)]
pub struct Update {
    version: String,
    notes: String,
    #[serde(skip)]
    url: String,
    #[serde(skip)]
    digest: String,
}

/// Asked once per run: the start page is loaded again on every visit.
static FOUND: OnceLock<Option<Update>> = OnceLock::new();

/// The newer release, if there is one.
pub fn check() -> Result<Option<Update>, String> {
    if let Some(found) = FOUND.get() {
        return Ok(found.clone());
    }
    // Left by the last update; it could not be deleted while it was still running.
    if let Ok(exe) = env::current_exe() {
        let _ = fs::remove_file(exe.with_extension("exe.old"));
    }
    let json = fetch(LATEST).map_err(|e| e.to_string())?;
    let release = serde_json::from_slice(&json).map_err(|e| e.to_string())?;
    Ok(FOUND.get_or_init(|| newer(release, env!("CARGO_PKG_VERSION"))).clone())
}

/// Puts the new exe in place of the running one; the caller restarts.
pub fn install() -> Result<(), String> {
    let Some(update) = FOUND.get().and_then(Option::as_ref) else { return Err("설치할 업데이트가 없습니다.".into()) };
    let bytes = fetch(&update.url).map_err(|e| format!("내려받지 못했습니다: {e}"))?;
    if sha256(&bytes) != update.digest {
        return Err("내려받은 파일이 올바르지 않습니다. 다시 시도해 주세요.".into());
    }
    env::current_exe().and_then(|exe| swap(&exe, &bytes)).map_err(|e| format!("파일을 바꾸지 못했습니다: {e}"))
}

fn newer(release: Release, current: &str) -> Option<Update> {
    let version = release.tag_name.trim_start_matches('v');
    if parts(version)? <= parts(current)? {
        return None;
    }
    let asset = release.assets.into_iter().find(|a| a.name == EXE)?;
    Some(Update {
        version: version.into(),
        // The rest of the release text is about installing by hand.
        notes: release.body.unwrap_or_default().split("##").next().unwrap_or_default().trim().into(),
        url: format!("{DOWNLOADS}/{}/{EXE}", release.tag_name),
        digest: asset.digest?,
    })
}

fn parts(version: &str) -> Option<Vec<u32>> {
    version.split('.').map(|n| n.parse().ok()).collect()
}

/// Windows' own HTTPS download, with the user's proxy settings.
fn fetch(url: &str) -> windows::core::Result<Vec<u8>> {
    let mut stream = None;
    unsafe { URLOpenBlockingStreamW(None, &HSTRING::from(url), &mut stream, 0, None)? };
    let stream = stream.ok_or_else(windows::core::Error::empty)?;
    let (mut bytes, mut chunk) = (Vec::new(), vec![0u8; 64 * 1024]);
    loop {
        let mut read = 0;
        unsafe { stream.Read(chunk.as_mut_ptr().cast(), chunk.len() as u32, Some(&mut read)).ok()? };
        if read == 0 {
            return Ok(bytes);
        }
        bytes.extend_from_slice(&chunk[..read as usize]);
    }
}

fn sha256(bytes: &[u8]) -> String {
    let mut hash = [0u8; 32];
    // On failure the hash stays zero and matches no file.
    let _ = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, bytes, &mut hash) };
    hash.iter().fold("sha256:".into(), |hex, byte| format!("{hex}{byte:02x}"))
}

/// Windows lets a running exe be renamed, but not overwritten or deleted.
fn swap(exe: &Path, bytes: &[u8]) -> io::Result<()> {
    let (new, old) = (exe.with_extension("exe.new"), exe.with_extension("exe.old"));
    fs::write(&new, bytes)?;
    fs::rename(exe, &old)?;
    fs::rename(&new, exe).inspect_err(|_| {
        let _ = fs::rename(&old, exe);
    })
}

#[cfg(test)]
mod tests {
    use super::{Asset, EXE, Release, newer, sha256, swap};
    use std::fs;

    fn release(tag: &str, asset: &str) -> Release {
        Release {
            tag_name: tag.into(),
            body: Some("고쳤습니다.\n\n## 설치\n받으세요".into()),
            assets: vec![Asset { name: asset.into(), digest: Some("sha256:00".into()) }],
        }
    }

    #[test]
    fn only_a_higher_version_with_an_exe_is_offered() {
        let offered = |tag, asset| newer(release(tag, asset), "0.1.9").map(|u| (u.version, u.notes, u.url));
        let url = "https://github.com/cksrlcks/overlay-player/releases/download/v0.1.10/overlay-player.exe";
        assert_eq!(offered("v0.1.10", EXE), Some(("0.1.10".into(), "고쳤습니다.".into(), url.into())));
        assert_eq!(offered("v0.1.9", EXE), None);
        assert_eq!(offered("v0.1.8", EXE), None);
        assert_eq!(offered("nightly", EXE), None);
        assert_eq!(offered("v0.2.0", "source.zip"), None);
    }

    #[test]
    fn hash_matches_the_way_github_writes_it() {
        assert_eq!(sha256(b"abc"), "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn swap_keeps_the_old_exe_aside() {
        let dir = std::env::temp_dir().join(format!("overlay-swap-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("player.exe");
        fs::write(&exe, "old").unwrap();
        swap(&exe, b"new").unwrap();
        assert_eq!(fs::read(&exe).unwrap(), b"new");
        assert_eq!(fs::read(dir.join("player.exe.old")).unwrap(), b"old");
        assert!(!dir.join("player.exe.new").exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
