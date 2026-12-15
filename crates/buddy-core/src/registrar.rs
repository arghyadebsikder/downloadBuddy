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
    /// Flatpak / Snap browsers can't start native hosts.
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
}

const BROWSERS: &[Browser] = &[
    Browser {
        id: "chrome",
        name: "Google Chrome",
        firefox: false,
        win_key: r"Software\Google\Chrome\NativeMessagingHosts",
        win_exe: "chrome.exe",
        mac_dir: "Library/Application Support/Google/Chrome/NativeMessagingHosts",
        mac_app: "/Applications/Google Chrome.app",
        linux_dir: ".config/google-chrome/NativeMessagingHosts",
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
    },
    Browser {
        id: "brave",
        name: "Brave",
        firefox: false,
        win_key: r"Software\BraveSoftware\Brave-Browser\NativeMessagingHosts",
        win_exe: "brave.exe",
        mac_dir: "Library/Application Support/BraveSoftware/Brave-Browser/NativeMessagingHosts",
        mac_app: "/Applications/Brave Browser.app",
        linux_dir: ".config/BraveSoftware/Brave-Browser/NativeMessagingHosts",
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
    },
    Browser {
        id: "firefox",
        name: "Firefox",
        firefox: true,
        win_key: r"Software\Mozilla\NativeMessagingHosts",
        win_exe: "firefox.exe",
        mac_dir: "Library/Application Support/Mozilla/NativeMessagingHosts",
        mac_app: "/Applications/Firefox.app",
        linux_dir: ".mozilla/native-messaging-hosts",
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
        let flat = match b.id {
            "chrome" => "com.google.Chrome",
            "firefox" => "org.mozilla.firefox",
            "brave" => "com.brave.Browser",
            "edge" => "com.microsoft.Edge",
            _ => "org.chromium.Chromium",
        };
        home.join(".var/app").join(flat).exists()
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

/// Writes the host manifest for each installed browser (all of them when BUDDY_REGISTER_ALL is set).
pub fn register_hosts(data_dir: &Path, host: &Path) -> Vec<BrowserStatus> {
    let all = std::env::var_os("BUDDY_REGISTER_ALL").is_some();
    for b in BROWSERS.iter().filter(|b| all || is_installed(b)) {
        let path = manifest_path(data_dir, b);
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(e) = std::fs::write(&path, manifest(host, b.firefox)) {
            tracing::warn!("couldn't write {}: {e}", path.display());
            continue;
        }
        #[cfg(windows)]
        {
            use winreg::{enums::HKEY_CURRENT_USER, RegKey};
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
