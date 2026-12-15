use crate::types::ProbeInfo;
use percent_encoding::percent_decode_str;
use std::path::{Path, PathBuf};

pub const PART_SUFFIX: &str = ".buddypart";

/// Extracts a file name from a Content-Disposition header (`filename*` first, then `filename`).
pub fn disposition_name(h: &str) -> Option<String> {
    let mut plain = None;
    for part in split_params(h).into_iter().skip(1) {
        let Some((k, v)) = part.split_once('=') else {
            continue;
        };
        let (k, v) = (k.trim().to_ascii_lowercase(), v.trim());
        if k == "filename*" {
            // charset'lang'percent-encoded
            let enc = v.splitn(3, '\'').nth(2).unwrap_or(v);
            return Some(percent_decode_str(enc).decode_utf8_lossy().into_owned());
        }
        if k == "filename" {
            plain = Some(v.trim_matches('"').replace("\\\"", "\""));
        }
    }
    plain
}

fn split_params(h: &str) -> Vec<&str> {
    let (mut out, mut start, mut quoted) = (vec![], 0, false);
    for (i, c) in h.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ';' if !quoted => {
                out.push(&h[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(&h[start..]);
    out
}

/// Disposition name, then URL path, then "download"; adds an extension from the MIME type if missing.
pub fn pick_name(p: &ProbeInfo, url: &str) -> String {
    let from_url = |u: &str| {
        url::Url::parse(u)
            .ok()
            .and_then(|u| u.path_segments().and_then(|s| s.last().map(str::to_string)))
            .filter(|s| !s.is_empty())
            .map(|s| percent_decode_str(&s).decode_utf8_lossy().into_owned())
    };
    let raw = p
        .disposition_name
        .clone()
        .or_else(|| from_url(&p.final_url))
        .or_else(|| from_url(url))
        .unwrap_or_else(|| "download".into());
    let mut name = sanitize(&raw);
    if !name.trim_start_matches('.').contains('.') {
        if let Some(m) = p
            .mime
            .as_deref()
            .filter(|m| *m != "application/octet-stream")
        {
            if let Some(ext) = mime_guess::get_mime_extensions_str(m).and_then(|e| e.first()) {
                name = format!("{name}.{ext}");
            }
        }
    }
    name
}

const RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Removes `<>:"/\|?*` and control chars, trims dots/spaces, avoids reserved Windows names, max 200 bytes.
pub fn sanitize(name: &str) -> String {
    let mut s: String = name
        .chars()
        .map(|c| {
            if "<>:\"/\\|?*".contains(c) || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    s = s.trim_matches(|c| c == '.' || c == ' ').to_string();
    if s.is_empty() {
        return "download".into();
    }
    let stem = s.split('.').next().unwrap_or("").to_ascii_uppercase();
    if RESERVED.contains(&stem.as_str()) {
        s = format!("_{s}");
    }
    if s.len() > 200 {
        let ext = Path::new(&s)
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy()))
            .filter(|e| e.len() <= 20)
            .unwrap_or_default();
        let mut cut = 200 - ext.len();
        while !s.is_char_boundary(cut) {
            cut -= 1;
        }
        s = format!("{}{ext}", &s[..cut]);
    }
    s
}

/// Adds " 1", " 2"… until neither the file nor its part file exists.
pub fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let taken = |n: &str| dir.join(n).exists() || dir.join(format!("{n}{PART_SUFFIX}")).exists();
    if !taken(name) {
        return dir.join(name);
    }
    let p = Path::new(name);
    let stem = p
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = p
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    (1..)
        .map(|i| format!("{stem} {i}{ext}"))
        .find(|n| !taken(n))
        .map(|n| dir.join(n))
        .unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc6266() {
        assert_eq!(
            disposition_name("attachment; filename*=UTF-8''r%C3%A9sum%C3%A9.pdf").unwrap(),
            "résumé.pdf"
        );
        assert_eq!(
            disposition_name("attachment; filename=\"a b.txt\"; size=3").unwrap(),
            "a b.txt"
        );
        assert_eq!(
            disposition_name("attachment; filename=\"x.txt\"; filename*=UTF-8''y.txt").unwrap(),
            "y.txt"
        );
        assert_eq!(disposition_name("inline"), None);
    }

    #[test]
    fn sanitizes() {
        assert_eq!(sanitize("a<b>:c.txt"), "a_b__c.txt");
        assert_eq!(sanitize("CON"), "_CON");
        assert_eq!(sanitize("nul.txt"), "_nul.txt");
        assert_eq!(sanitize("..  "), "download");
        assert_eq!(sanitize("a.txt. "), "a.txt");
        let long = format!("{}.mp4", "é".repeat(300));
        let s = sanitize(&long);
        assert!(s.len() <= 200 && s.ends_with(".mp4"));
    }

    fn probe(mime: Option<&str>, disp: Option<&str>) -> ProbeInfo {
        ProbeInfo {
            final_url: "http://h/dl/report".into(),
            size: None,
            ranges: false,
            etag: None,
            last_modified: None,
            mime: mime.map(Into::into),
            disposition_name: disp.map(Into::into),
            suggested_name: String::new(),
            base_name: String::new(),
            digest: None,
        }
    }

    #[test]
    fn picks_names() {
        assert_eq!(
            pick_name(&probe(None, Some("x.zip")), "http://h/a"),
            "x.zip"
        );
        assert_eq!(
            pick_name(&probe(Some("application/pdf"), None), "http://h/a"),
            "report.pdf"
        );
        assert_eq!(
            pick_name(&probe(Some("application/octet-stream"), None), "http://h/a"),
            "report"
        );
        let mut p = probe(None, None);
        p.final_url = "http://h/".into();
        assert_eq!(pick_name(&p, "http://h/"), "download");
        p.final_url = "http://h/a%20b.iso".into();
        assert_eq!(pick_name(&p, "http://h/"), "a b.iso");
    }

    #[test]
    fn uniques() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("a.txt"), b"").unwrap();
        std::fs::write(d.path().join("a 1.txt.buddypart"), b"").unwrap();
        assert_eq!(unique_path(d.path(), "a.txt"), d.path().join("a 2.txt"));
        assert_eq!(unique_path(d.path(), "b.txt"), d.path().join("b.txt"));
    }
}
