//! Tells browsers where the native messaging host lives. Run on every app start (idempotent).
use serde::Serialize;
use std::path::{Path, PathBuf};

pub const HOST_NAME: &str = "com.downloadbuddy.host";
pub const FIREFOX_ID: &str = "extension@downloadbuddy.app";
/// ID of the extension loaded unpacked (derived from the fixed `key` in its manifest).
pub const DEV_EXTENSION_ID: &str = "iggkdfdajmgdaiiicjjolaklhmpbahpi";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserStatus {
    pub id: &'static str,
    pub name: &'static str,
    pub installed: bool,
    pub registered: bool,
    /// Flatpak / Snap browsers may not be able to start native hosts.
    pub sandboxed: bool,
}

#[allow(dead_code)] // the mac/linux fields are unused on Windows
struct Browser {
    id: &'static str,
    name: &'static str,
    firefox: bool,
    /// Windows: registry path below HKCU; other systems: folder (relative to home) for the manifest.
    win_key: &'static str,
    win_exe: &'static str,
    mac_dir: &'static str,
    mac_app: &'static str,
    linux_dir: &'static str,
    /// Windows: where the program is when it has no "App Paths" entry, below %LOCALAPPDATA%.
    win_local: &'static str,
    /// Flatpak application id (Linux).
    flatpak: &'static str,
}

// Brave, Vivaldi and Opera read Google Chrome's registry key on Windows.
const CHROME_KEY: &str = r"Software\Google\Chrome\NativeMessagingHosts";
const MOZILLA_KEY: &str = r"Software\Mozilla\NativeMessagingHosts";

const BROWSERS: &[Browser] = &[
    Browser {
        id: "chrome",
        name: "Google Chrome",
        firefox: false,
        win_key: CHROME_KEY,
        win_exe: "chrome.exe",
        mac_dir: "Library/Application Support/Google/Chrome/NativeMessagingHosts",
        mac_app: "/Applications/Google Chrome.app",
        linux_dir: ".config/google-chrome/NativeMessagingHosts",
        win_local: r"Google\Chrome\Application\chrome.exe",
        flatpak: "com.google.Chrome",
    },
    Browser {
        id: "edge",
        name: "Microsoft Edge",
        firefox: false,
        win_key: r"Software\Microsoft\Edge\NativeMessagingHosts",
        win_exe: "msedge.exe",
        mac_dir: "Library/Application Support/Microsoft Edge/NativeMessagingHosts",
        mac_app: "/Applications/Microsoft Edge.app",
        linux_dir: ".config/microsoft-edge/NativeMessagingHosts",
        win_local: r"Microsoft\Edge\Application\msedge.exe",
        flatpak: "com.microsoft.Edge",
    },
    Browser {
        id: "brave",
        name: "Brave",
        firefox: false,
        win_key: CHROME_KEY,
        win_exe: "brave.exe",
        mac_dir: "Library/Application Support/BraveSoftware/Brave-Browser/NativeMessagingHosts",
        mac_app: "/Applications/Brave Browser.app",
        linux_dir: ".config/BraveSoftware/Brave-Browser/NativeMessagingHosts",
        win_local: r"BraveSoftware\Brave-Browser\Application\brave.exe",
        flatpak: "com.brave.Browser",
    },
    Browser {
        id: "vivaldi",
        name: "Vivaldi",
        firefox: false,
        win_key: CHROME_KEY,
        win_exe: "vivaldi.exe",
        mac_dir: "Library/Application Support/Vivaldi/NativeMessagingHosts",
        mac_app: "/Applications/Vivaldi.app",
        linux_dir: ".config/vivaldi/NativeMessagingHosts",
        win_local: r"Vivaldi\Application\vivaldi.exe",
        flatpak: "com.vivaldi.Vivaldi",
    },
    Browser {
        id: "opera",
        name: "Opera",
        firefox: false,
        win_key: CHROME_KEY,
        win_exe: "opera.exe",
        mac_dir: "Library/Application Support/com.operasoftware.Opera/NativeMessagingHosts",
        mac_app: "/Applications/Opera.app",
        linux_dir: ".config/opera/NativeMessagingHosts",
        win_local: r"Programs\Opera\opera.exe",
        flatpak: "com.opera.Opera",
    },
    Browser {
        id: "chromium",
        name: "Chromium",
        firefox: false,
        win_key: r"Software\Chromium\NativeMessagingHosts",
        win_exe: "chromium.exe",
        mac_dir: "Library/Application Support/Chromium/NativeMessagingHosts",
        mac_app: "/Applications/Chromium.app",
        linux_dir: ".config/chromium/NativeMessagingHosts",
        win_local: r"Chromium\Application\chrome.exe",
        flatpak: "org.chromium.Chromium",
    },
    Browser {
        id: "firefox",
        name: "Firefox",
        firefox: true,
        win_key: MOZILLA_KEY,
        win_exe: "firefox.exe",
        mac_dir: "Library/Application Support/Mozilla/NativeMessagingHosts",
        mac_app: "/Applications/Firefox.app",
        linux_dir: ".mozilla/native-messaging-hosts",
        win_local: r"Mozilla Firefox\firefox.exe",
        flatpak: "org.mozilla.firefox",
    },
    Browser {
        id: "librewolf",
        name: "LibreWolf",
        firefox: true,
        win_key: MOZILLA_KEY,
        win_exe: "librewolf.exe",
        mac_dir: "Library/Application Support/librewolf/NativeMessagingHosts",
        mac_app: "/Applications/LibreWolf.app",
        linux_dir: ".librewolf/native-messaging-hosts",
        win_local: r"Programs\LibreWolf\librewolf.exe",
        flatpak: "io.gitlab.librewolf-community",
    },
];

fn manifest(host: &Path, firefox: bool) -> String {
    let mut m = serde_json::json!({
        "name": HOST_NAME,
        "description": "Download Buddy",
        "path": host.to_string_lossy(),
        "type": "stdio",
    });
    if firefox {
        m["allowed_extensions"] = serde_json::json!([FIREFOX_ID]);
    } else {
        m["allowed_origins"] =
            serde_json::json!([format!("chrome-extension://{DEV_EXTENSION_ID}/")]);
    }
    serde_json::to_string_pretty(&m).unwrap()
}

fn is_installed(b: &Browser) -> bool {
    #[cfg(windows)]
    {
        use winreg::{enums::*, RegKey};
        let sub = format!(
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{}",
            b.win_exe
        );
        [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER]
            .iter()
            .any(|h| RegKey::predef(*h).open_subkey(&sub).is_ok())
            || dirs::data_local_dir().is_some_and(|d| d.join(b.win_local).is_file())
    }
    #[cfg(target_os = "macos")]
    {
        Path::new(b.mac_app).exists()
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        dirs::home_dir().is_some_and(|h| h.join(b.linux_dir).parent().is_some_and(|p| p.exists()))
    }
}

fn is_sandboxed(b: &Browser) -> bool {
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let home = dirs::home_dir().unwrap_or_default();
        home.join(".var/app").join(b.flatpak).exists()
            || (b.id == "chromium" && Path::new("/snap/chromium").exists())
            || (b.id == "firefox" && Path::new("/snap/firefox").exists())
    }
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    {
        let _ = b;
        false
    }
}

/// Where the manifest for this browser is stored.
fn manifest_path(data_dir: &Path, b: &Browser) -> PathBuf {
    #[cfg(windows)]
    {
        data_dir.join("native-messaging").join(format!(
            "{}.json",
            if b.firefox { "firefox" } else { "chromium" }
        ))
    }
    #[cfg(not(windows))]
    {
        let _ = data_dir;
        let rel = if cfg!(target_os = "macos") {
            b.mac_dir
        } else {
            b.linux_dir
        };
        dirs::home_dir()
            .unwrap_or_default()
            .join(rel)
            .join(format!("{HOST_NAME}.json"))
    }
}

/// Every place this browser may look: its own, and for Opera outside Windows also Chrome's,
/// which some of its versions read instead.
fn manifest_paths(data_dir: &Path, b: &Browser) -> Vec<PathBuf> {
    let mut paths = vec![manifest_path(data_dir, b)];
    if !cfg!(windows) && b.id == "opera" {
        paths.push(manifest_path(data_dir, &BROWSERS[0]));
    }
    paths
}

fn status_of(data_dir: &Path, host: &Path, b: &Browser) -> BrowserStatus {
    let want = manifest(host, b.firefox);
    let file_ok = std::fs::read_to_string(manifest_path(data_dir, b)).is_ok_and(|s| s == want);
    #[cfg(windows)]
    let registered = file_ok && {
        use winreg::{enums::HKEY_CURRENT_USER, RegKey};
        RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey(format!(r"{}\{HOST_NAME}", b.win_key))
            .and_then(|k| k.get_value::<String, _>(""))
            .is_ok_and(|v| Path::new(&v) == manifest_path(data_dir, b))
    };
    #[cfg(not(windows))]
    let registered = file_ok;
    BrowserStatus {
        id: b.id,
        name: b.name,
        installed: is_installed(b),
        registered,
        sandboxed: is_sandboxed(b),
    }
}

pub fn check_hosts(data_dir: &Path, host: &Path) -> Vec<BrowserStatus> {
    BROWSERS
        .iter()
        .map(|b| status_of(data_dir, host, b))
        .collect()
}

/// Writes the host manifest for each installed browser (all of them when BUDDY_REGISTER_ALL is
/// set). On Windows the Chrome and Firefox keys are always written: other browsers built on the
/// same engines read them, and not all of them can be detected.
pub fn register_hosts(data_dir: &Path, host: &Path) -> Vec<BrowserStatus> {
    let all = std::env::var_os("BUDDY_REGISTER_ALL").is_some();
    let shared = |b: &Browser| cfg!(windows) && matches!(b.id, "chrome" | "firefox");
    for b in BROWSERS
        .iter()
        .filter(|b| all || shared(b) || is_installed(b))
    {
        let mut written = false;
        for path in manifest_paths(data_dir, b) {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            match std::fs::write(&path, manifest(host, b.firefox)) {
                Ok(()) => written = true,
                Err(e) => tracing::warn!("couldn't write {}: {e}", path.display()),
            }
        }
        if !written {
            continue;
        }
        #[cfg(windows)]
        {
            use winreg::{enums::HKEY_CURRENT_USER, RegKey};
            let path = manifest_path(data_dir, b);
            match RegKey::predef(HKEY_CURRENT_USER)
                .create_subkey(format!(r"{}\{HOST_NAME}", b.win_key))
            {
                Ok((k, _)) => {
                    if let Err(e) = k.set_value("", &path.to_string_lossy().to_string()) {
                        tracing::warn!("registry write failed for {}: {e}", b.name);
                    }
                }
                Err(e) => tracing::warn!("registry key failed for {}: {e}", b.name),
            }
        }
    }
    check_hosts(data_dir, host)
}

/// The host binary sits next to the app (or next to the test binary).
pub fn host_exe() -> PathBuf {
    let name = if cfg!(windows) {
        "buddy-host.exe"
    } else {
        "buddy-host"
    };
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join(name)))
        .unwrap_or_else(|| PathBuf::from(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_browser_is_listed_once() {
        let mut ids: Vec<_> = BROWSERS.iter().map(|b| b.id).collect();
        assert_eq!(ids[0], "chrome", "Opera borrows the first entry's folder");
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), BROWSERS.len());
        assert!(BROWSERS
            .iter()
            .all(|b| b.id == crate::ipc::protocol::browser_id(b.id)));
    }

    #[test]
    fn manifests_have_the_right_allow_lists() {
        let m: serde_json::Value =
            serde_json::from_str(&manifest(Path::new("C:/x/buddy-host.exe"), false)).unwrap();
        assert_eq!(m["name"], HOST_NAME);
        assert_eq!(m["type"], "stdio");
        assert_eq!(
            m["allowed_origins"][0],
            format!("chrome-extension://{DEV_EXTENSION_ID}/")
        );
        let f: serde_json::Value =
            serde_json::from_str(&manifest(Path::new("C:/x/buddy-host.exe"), true)).unwrap();
        assert_eq!(f["allowed_extensions"][0], FIREFOX_ID);
        assert!(f.get("allowed_origins").is_none());
    }
}
