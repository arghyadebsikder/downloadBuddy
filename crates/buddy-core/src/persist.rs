use crate::types::DownloadRecord;
use std::path::Path;

/// Atomic save: write a temp file, then rename over the real one.
pub fn save_all(path: &Path, recs: &[&DownloadRecord]) -> std::io::Result<()> {
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec(recs).unwrap())?;
    std::fs::rename(tmp, path)
}

pub fn load_all(path: &Path) -> Vec<DownloadRecord> {
    std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}
