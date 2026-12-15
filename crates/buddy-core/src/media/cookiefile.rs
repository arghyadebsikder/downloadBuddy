//! yt-dlp reads cookies from a Netscape-format file. The file holds the user's own browser
//! cookies for one download, is readable only by the user, and is deleted when the job ends.
use std::path::{Path, PathBuf};

/// Turns a `Cookie: a=b; c=d` header into the file's lines for `host`.
pub fn netscape(host: &str, cookie_header: &str) -> String {
    let mut s = String::from("# Netscape HTTP Cookie File\n");
    let domain = host.trim_start_matches('.');
    for pair in cookie_header.split(';') {
        let Some((k, v)) = pair.trim().split_once('=') else {
            continue;
        };
        if k.is_empty() || k.contains(['\t', '\n']) || v.contains(['\t', '\n']) {
            continue;
        }
        s.push_str(&format!(".{domain}\tTRUE\t/\tFALSE\t0\t{k}\t{v}\n"));
    }
    s
}

pub struct CookieFile(PathBuf);

impl CookieFile {
    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for CookieFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub fn write(dir: &Path, host: &str, cookie_header: &str) -> std::io::Result<CookieFile> {
    std::fs::create_dir_all(dir)?;
    let p = dir.join(format!("cookies-{}.txt", uuid::Uuid::new_v4()));
    std::fs::write(&p, netscape(host, cookie_header))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(CookieFile(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_lines() {
        let t = netscape("www.example.com", "a=1; b=two");
        assert!(t.contains(".www.example.com\tTRUE\t/\tFALSE\t0\ta\t1\n"));
        assert!(t.contains("\tb\ttwo\n"));
    }

    #[test]
    fn file_is_removed_on_drop() {
        let d = tempfile_dir();
        let f = write(&d, "h.com", "a=1").unwrap();
        let p = f.path().to_path_buf();
        assert!(p.exists());
        drop(f);
        assert!(!p.exists());
    }

    fn tempfile_dir() -> PathBuf {
        let d = std::env::temp_dir().join(format!("bb-cookie-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }
}
