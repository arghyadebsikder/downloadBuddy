use crate::types::{Checksum, HashAlgo};
use base64::Engine as _;
use md5::Md5;
use reqwest::header::HeaderMap;
use sha1::Sha1;
use sha2::{Digest, Sha256, Sha512};
use std::io::Read;
use std::path::Path;

/// 32 hex chars = MD5, 40 = SHA-1, 64 = SHA-256, 128 = SHA-512.
pub fn detect_algo(hex: &str) -> Option<HashAlgo> {
    if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    match hex.len() {
        32 => Some(HashAlgo::Md5),
        40 => Some(HashAlgo::Sha1),
        64 => Some(HashAlgo::Sha256),
        128 => Some(HashAlgo::Sha512),
        _ => None,
    }
}

pub fn parse_user_checksum(s: &str) -> Option<Checksum> {
    let s = s.trim().to_ascii_lowercase();
    detect_algo(&s).map(|algo| Checksum { algo, hex: s })
}

fn digest_reader<D: Digest>(path: &Path, mut progress: impl FnMut(f32)) -> std::io::Result<String> {
    let mut f = std::fs::File::open(path)?;
    let total = f.metadata()?.len().max(1);
    let (mut h, mut buf, mut done, mut last) = (D::new(), vec![0u8; 4 << 20], 0u64, 0.0f32);
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        done += n as u64;
        let p = done as f32 / total as f32;
        if p - last >= 0.01 {
            last = p;
            progress(p);
        }
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Hashes the file in 4 MiB blocks (call from a blocking thread).
pub fn hash_file(
    path: &Path,
    algo: HashAlgo,
    progress: impl FnMut(f32),
) -> std::io::Result<String> {
    match algo {
        HashAlgo::Md5 => digest_reader::<Md5>(path, progress),
        HashAlgo::Sha1 => digest_reader::<Sha1>(path, progress),
        HashAlgo::Sha256 => digest_reader::<Sha256>(path, progress),
        HashAlgo::Sha512 => digest_reader::<Sha512>(path, progress),
    }
}

fn b64_hex(s: &str) -> Option<String> {
    base64::engine::general_purpose::STANDARD
        .decode(s.trim())
        .ok()
        .map(|b| b.iter().map(|x| format!("{x:02x}")).collect())
}

fn algo_name(n: &str) -> Option<HashAlgo> {
    match n.trim().to_ascii_lowercase().as_str() {
        "md5" => Some(HashAlgo::Md5),
        "sha" | "sha-1" | "sha1" => Some(HashAlgo::Sha1),
        "sha-256" | "sha256" => Some(HashAlgo::Sha256),
        "sha-512" | "sha512" => Some(HashAlgo::Sha512),
        _ => None,
    }
}

/// Reads `Repr-Digest` (`sha-256=:base64:`), `Digest` (`SHA-256=base64`) or `Content-MD5`.
pub fn parse_server_digest(h: &HeaderMap) -> Option<Checksum> {
    let get = |k: &str| h.get(k).and_then(|v| v.to_str().ok());
    for name in ["repr-digest", "digest"] {
        for part in get(name).unwrap_or("").split(',') {
            let Some((a, v)) = part.split_once('=') else {
                continue;
            };
            let (Some(algo), v) = (algo_name(a), v.trim().trim_matches(':')) else {
                continue;
            };
            if let Some(hex) = b64_hex(v).or_else(|| detect_algo(v).map(|_| v.to_ascii_lowercase()))
            {
                return Some(Checksum { algo, hex });
            }
        }
    }
    get("content-md5").and_then(b64_hex).map(|hex| Checksum {
        algo: HashAlgo::Md5,
        hex,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn algo_detection() {
        assert_eq!(detect_algo(&"a".repeat(32)), Some(HashAlgo::Md5));
        assert_eq!(detect_algo(&"a".repeat(40)), Some(HashAlgo::Sha1));
        assert_eq!(detect_algo(&"a".repeat(64)), Some(HashAlgo::Sha256));
        assert_eq!(detect_algo(&"a".repeat(128)), Some(HashAlgo::Sha512));
        assert_eq!(detect_algo("xyz"), None);
    }

    #[test]
    fn hashes_known_values() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("f");
        std::fs::write(&p, b"abc").unwrap();
        assert_eq!(
            hash_file(&p, HashAlgo::Md5, |_| {}).unwrap(),
            "900150983cd24fb0d6963f7d28e17f72"
        );
        assert_eq!(
            hash_file(&p, HashAlgo::Sha1, |_| {}).unwrap(),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
        assert_eq!(
            hash_file(&p, HashAlgo::Sha256, |_| {}).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn server_digests() {
        let mut h = HeaderMap::new();
        h.insert(
            "repr-digest",
            "sha-256=:ungWv48Bz+pBQUDeXa4iI7ADYaOWF3qctBD/YfIAFa0=:"
                .parse()
                .unwrap(),
        );
        let c = parse_server_digest(&h).unwrap();
        assert_eq!(c.algo, HashAlgo::Sha256);
        assert_eq!(
            c.hex,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let mut h = HeaderMap::new();
        h.insert("content-md5", "kAFQmDzST7DWlj99KOF/cg==".parse().unwrap());
        assert_eq!(
            parse_server_digest(&h).unwrap().hex,
            "900150983cd24fb0d6963f7d28e17f72"
        );
    }
}
