//! The helper programs: yt-dlp (sites), FFmpeg (joining) and Deno (some sites' signatures).
//! The installers carry them in a `tools` folder next to the app. Newer copies are downloaded into
//! `<data>/tools`, each checked against the SHA-256 list the publisher puts next to the release.
use crate::error::{BuddyError, Result};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Tool {
    YtDlp,
    Ffmpeg,
    Deno,
}

pub const ALL: [Tool; 3] = [Tool::YtDlp, Tool::Ffmpeg, Tool::Deno];

impl Tool {
    pub fn name(self) -> &'static str {
        match self {
            Tool::YtDlp => "yt-dlp",
            Tool::Ffmpeg => "ffmpeg",
            Tool::Deno => "deno",
        }
    }
    pub fn parse(s: &str) -> Option<Tool> {
        ALL.into_iter().find(|t| t.name() == s)
    }
    fn exe(self) -> String {
        format!("{}{}", self.name(), if cfg!(windows) { ".exe" } else { "" })
    }
}

/// Where a tool comes from on this computer.
pub struct Source {
    pub url: String,
    /// Publisher's checksum list (lines of "<sha256>  <file name>") or a file holding one checksum.
    pub sums_url: String,
    /// The name used in the checksum list.
    pub file: String,
    /// For a zip: (path ending inside the zip, name to save as).
    pub zip_entries: Vec<(String, String)>,
}

/// None when the tool has no download for this system (install it with your package manager).
pub fn source(t: Tool) -> Option<Source> {
    let gh = "https://github.com";
    let (os, arch) = (std::env::consts::OS, std::env::consts::ARCH);
    match (t, os, arch) {
        (Tool::YtDlp, o, a) => {
            let file = match (o, a) {
                ("windows", "aarch64") => "yt-dlp_arm64.exe",
                ("windows", _) => "yt-dlp.exe",
                ("macos", _) => "yt-dlp_macos",
                ("linux", "aarch64") => "yt-dlp_linux_aarch64",
                ("linux", _) => "yt-dlp_linux",
                _ => return None,
            };
            Some(Source {
                url: format!("{gh}/yt-dlp/yt-dlp/releases/latest/download/{file}"),
                sums_url: format!("{gh}/yt-dlp/yt-dlp/releases/latest/download/SHA2-256SUMS"),
                file: file.into(),
                zip_entries: vec![],
            })
        }
        (Tool::Ffmpeg, "windows", a @ ("x86_64" | "aarch64")) => {
            let builds = format!("{gh}/FFmpeg-Builds/FFmpeg-Builds/releases/download/latest");
            let bits = if a == "aarch64" { "arm64" } else { "64" };
            let file = format!("ffmpeg-master-latest-win{bits}-gpl.zip");
            Some(Source {
                url: format!("{builds}/{file}"),
                sums_url: format!("{builds}/checksums.sha256"),
                file,
                zip_entries: vec![("/bin/ffmpeg.exe".into(), "ffmpeg.exe".into())],
            })
        }
        (Tool::Deno, o, a) => {
            let file = match (o, a) {
                ("windows", "x86_64") => "deno-x86_64-pc-windows-msvc.zip",
                ("windows", "aarch64") => "deno-aarch64-pc-windows-msvc.zip",
                ("macos", "aarch64") => "deno-aarch64-apple-darwin.zip",
                ("macos", _) => "deno-x86_64-apple-darwin.zip",
                ("linux", "aarch64") => "deno-aarch64-unknown-linux-gnu.zip",
                ("linux", _) => "deno-x86_64-unknown-linux-gnu.zip",
                _ => return None,
            };
            Some(Source {
                url: format!("{gh}/denoland/deno/releases/latest/download/{file}"),
                sums_url: format!("{gh}/denoland/deno/releases/latest/download/{file}.sha256sum"),
                file: file.into(),
                zip_entries: vec![(Tool::Deno.exe(), Tool::Deno.exe())],
            })
        }
        _ => None,
    }
}

pub fn tools_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("tools")
}

/// The folders an installer may have put the tools in, for a program at `exe`.
fn bundled_dirs(exe: &Path) -> Vec<PathBuf> {
    let Some(dir) = exe.parent() else {
        return vec![];
    };
    vec![
        dir.join("tools"),                       // Windows
        dir.join("../Resources/tools"),          // macOS app bundle
        dir.join("../lib/Download Buddy/tools"), // deb, rpm and AppImage
    ]
}

/// The copy that came with the app.
fn bundled(t: Tool) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    bundled_dirs(&exe)
        .into_iter()
        .map(|d| d.join(t.exe()))
        .find(|p| p.is_file())
}

/// The installed program: a downloaded update first, then the one that came with the app, then
/// one found on the PATH.
pub fn find(data_dir: Option<&Path>, t: Tool) -> Option<PathBuf> {
    if let Some(d) = data_dir {
        let p = tools_dir(d).join(t.exe());
        if p.is_file() {
            return Some(p);
        }
    }
    if let Some(p) = bundled(t) {
        return Some(p);
    }
    let path = std::env::var_os("PATH")?;
    // A Mac app opened from Finder gets a PATH without Homebrew's folders.
    let brew: &[&str] = if cfg!(target_os = "macos") {
        &["/opt/homebrew/bin", "/usr/local/bin"]
    } else {
        &[]
    };
    std::env::split_paths(&path)
        .chain(brew.iter().map(PathBuf::from))
        .map(|d| d.join(t.exe()))
        .find(|p| p.is_file())
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolStatus {
    pub tool: Tool,
    pub installed: bool,
    /// True when Download Buddy installed it (so it can update it).
    pub managed: bool,
    pub version: Option<String>,
    pub path: Option<String>,
    /// There's a download for this system.
    pub downloadable: bool,
}

pub async fn version(path: &Path, t: Tool) -> Option<String> {
    let arg = match t {
        Tool::Ffmpeg => "-version",
        _ => "--version",
    };
    let out = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        super::proc::command(path).arg(arg).output(),
    )
    .await
    .ok()?
    .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let first = text.lines().next()?.trim().to_string();
    Some(match t {
        Tool::Ffmpeg | Tool::Deno => first
            .split_whitespace()
            .nth(if t == Tool::Ffmpeg { 2 } else { 1 })
            .unwrap_or(&first)
            .to_string(),
        Tool::YtDlp => first,
    })
}

pub async fn status(data_dir: Option<&Path>) -> Vec<ToolStatus> {
    let mut v = vec![];
    for t in ALL {
        let path = find(data_dir, t);
        // Ours to update: a downloaded copy, or the one that came with the app.
        let managed = data_dir.is_some_and(|d| {
            path.as_deref()
                .is_some_and(|p| p.starts_with(tools_dir(d)) || Some(p) == bundled(t).as_deref())
        });
        let version = match &path {
            Some(p) => version(p, t).await,
            None => None,
        };
        v.push(ToolStatus {
            tool: t,
            installed: path.is_some(),
            managed,
            version,
            path: path.map(|p| p.to_string_lossy().into_owned()),
            downloadable: source(t).is_some(),
        });
    }
    v
}

/// Finds `file`'s checksum in a list ("<hash>  <name>" or "<hash> *<name>"), or the only hash in
/// a file that holds just one.
pub fn checksum_for(list: &str, file: &str) -> Option<String> {
    let is_hash = |s: &str| s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit());
    for l in list.lines() {
        let mut it = l.split_whitespace();
        if let (Some(h), Some(n)) = (it.next(), it.next()) {
            if is_hash(h) && n.trim_start_matches('*') == file {
                return Some(h.to_lowercase());
            }
        }
    }
    // PowerShell's Get-FileHash layout (Deno on Windows): "Hash : <SHA256>" then "Path : …\<name>".
    let field = |key: &str| {
        list.lines().find_map(|l| {
            l.split_once(':')
                .filter(|(k, _)| k.trim() == key)
                .map(|(_, v)| v.trim())
        })
    };
    if let (Some(h), Some(p)) = (field("Hash"), field("Path")) {
        if is_hash(h) && p.rsplit(['\\', '/']).next() == Some(file) {
            return Some(h.to_lowercase());
        }
    }
    let toks: Vec<&str> = list.split_whitespace().collect();
    if toks.len() <= 2 && toks.first().is_some_and(|h| is_hash(h)) {
        return Some(toks[0].to_lowercase());
    }
    None
}

/// Downloads, verifies and unpacks a tool. `progress(done, total)` is called as bytes arrive.
pub async fn install_from(
    src: &Source,
    t: Tool,
    data_dir: &Path,
    progress: &(dyn Fn(u64, Option<u64>) + Sync),
) -> Result<PathBuf> {
    let dir = tools_dir(data_dir);
    tokio::fs::create_dir_all(&dir).await?;
    let client = crate::http::with_proxy(reqwest::Client::builder())
        .user_agent("DownloadBuddy-tools")
        .connect_timeout(std::time::Duration::from_secs(30))
        .read_timeout(std::time::Duration::from_secs(60))
        .build()
        .map_err(|e| BuddyError::Other(e.to_string()))?;
    let sums = client
        .get(&src.sums_url)
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    let want = checksum_for(&sums, &src.file).ok_or_else(|| {
        BuddyError::Other(format!(
            "The publisher's checksum list has no entry for {}.",
            src.file
        ))
    })?;
    let tmp = dir.join(format!("{}.download", t.name()));
    let resp = client.get(&src.url).send().await?;
    if !resp.status().is_success() {
        return Err(crate::http::status_error(
            resp.status().as_u16(),
            resp.headers(),
        ));
    }
    let total = resp.content_length();
    let mut file = tokio::fs::File::create(&tmp).await?;
    let mut hasher = Sha256::new();
    let mut done = 0u64;
    let mut st = resp.bytes_stream();
    use tokio::io::AsyncWriteExt;
    while let Some(c) = st.next().await {
        let c = c?;
        hasher.update(&c);
        file.write_all(&c).await?;
        done += c.len() as u64;
        progress(done, total);
    }
    file.flush().await?;
    drop(file);
    let got: String = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if got != want {
        let _ = tokio::fs::remove_file(&tmp).await;
        return Err(BuddyError::Coded(
            "E_TOOL_CHECKSUM".into(),
            format!(
                "{} didn't match its published checksum, so it was not installed.",
                t.name()
            ),
        ));
    }
    let dest = dir.join(t.exe());
    if src.zip_entries.is_empty() {
        replace(&tmp, &dest).await?;
    } else {
        let (z, d, entries) = (tmp.clone(), dir.clone(), src.zip_entries.clone());
        let unpacked = tokio::task::spawn_blocking(move || unzip(&z, &d, &entries)).await;
        let _ = tokio::fs::remove_file(&tmp).await;
        unpacked.map_err(|e| BuddyError::Io(e.to_string()))??;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o755))?;
    }
    let state = dir.join("state.json");
    let mut m: serde_json::Map<String, serde_json::Value> = std::fs::read(&state)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    m.insert(t.name().into(), crate::types::now_secs().into());
    let _ = std::fs::write(&state, serde_json::to_vec(&m).unwrap());
    Ok(dest)
}

pub async fn install(
    t: Tool,
    data_dir: &Path,
    progress: &(dyn Fn(u64, Option<u64>) + Sync),
) -> Result<PathBuf> {
    let src = source(t).ok_or_else(|| {
        BuddyError::Other(format!(
            "There is no download of {} for this system. Install it with your package manager.",
            t.name()
        ))
    })?;
    install_from(&src, t, data_dir, progress).await
}

/// Replaces a file even when the old one is a running program (Windows can rename it away).
async fn replace(from: &Path, to: &Path) -> Result<()> {
    if to.exists() {
        let old = to.with_extension("old");
        let _ = tokio::fs::remove_file(&old).await;
        let _ = tokio::fs::rename(to, &old).await;
    }
    tokio::fs::rename(from, to).await?;
    Ok(())
}

fn unzip(zip: &Path, dir: &Path, entries: &[(String, String)]) -> Result<()> {
    let mut a = zip::ZipArchive::new(std::fs::File::open(zip)?)
        .map_err(|e| BuddyError::Other(format!("The download isn't a valid archive: {e}")))?;
    for (suffix, name) in entries {
        let idx = (0..a.len())
            .find(|i| {
                a.by_index(*i)
                    .map(|f| f.name().ends_with(suffix.as_str()) && !f.is_dir())
                    .unwrap_or(false)
            })
            .ok_or_else(|| {
                BuddyError::Other(format!("{name} is not in the downloaded archive."))
            })?;
        let tmp = dir.join(format!("{name}.new"));
        let mut f = a
            .by_index(idx)
            .map_err(|e| BuddyError::Other(e.to_string()))?;
        std::io::copy(&mut f, &mut std::fs::File::create(&tmp)?)?;
        let dest = dir.join(name);
        if dest.exists() {
            let old = dir.join(format!("{name}.old"));
            let _ = std::fs::remove_file(&old);
            let _ = std::fs::rename(&dest, &old);
        }
        std::fs::rename(&tmp, &dest)?;
    }
    Ok(())
}

fn older_than_a_week(p: &Path) -> bool {
    std::fs::metadata(p)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|age| age.as_secs() > 7 * 86400)
}

/// yt-dlp changes often; a managed copy older than a week is replaced.
pub fn update_due(data_dir: &Path, t: Tool) -> bool {
    let state = tools_dir(data_dir).join("state.json");
    let when = std::fs::read(&state)
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .and_then(|v| v.get(t.name())?.as_i64());
    match when {
        Some(w) => crate::types::now_secs() - w > 7 * 86400,
        // Never downloaded: the copy that came with the app ages too. Others are left alone.
        None => bundled(t).is_some_and(|p| older_than_a_week(&p)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_checksum_lines() {
        let h = "a".repeat(64);
        let list = format!("{h}  yt-dlp.exe\n{}  other\n", "b".repeat(64));
        assert_eq!(checksum_for(&list, "yt-dlp.exe"), Some(h.clone()));
        assert_eq!(checksum_for(&list, "nope"), None);
        assert_eq!(
            checksum_for(&format!("{h} *file.zip\n"), "file.zip"),
            Some(h.clone())
        );
        assert_eq!(
            checksum_for(&format!("{h}\n"), "whatever.zip"),
            Some(h.clone())
        );
        let ps = format!(
            "\r\nAlgorithm : SHA256\r\nHash      : {}\r\nPath      : C:\\a\\x\\deno.zip\r\n",
            h.to_uppercase()
        );
        assert_eq!(checksum_for(&ps, "deno.zip"), Some(h));
        assert_eq!(checksum_for(&ps, "other.zip"), None);
    }

    #[test]
    fn looks_where_the_installers_put_the_tools() {
        let dirs = bundled_dirs(Path::new("/opt/app/bin/download-buddy"));
        assert!(dirs.contains(&PathBuf::from("/opt/app/bin/tools")));
        assert!(dirs.contains(&PathBuf::from("/opt/app/bin/../Resources/tools")));
    }

    #[test]
    fn every_tool_has_a_name_round_trip() {
        for t in ALL {
            assert_eq!(Tool::parse(t.name()), Some(t));
        }
    }
}
