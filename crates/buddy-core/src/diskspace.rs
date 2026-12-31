use crate::error::{BuddyError, Result};
use std::path::Path;

const MARGIN: u64 = 100 * 1024 * 1024;

/// Fails with `DiskFull` unless `needed` bytes plus a 100 MB margin are free in `dir`.
pub fn ensure_space(dir: &Path, needed: u64) -> Result<()> {
    match fs4::available_space(dir) {
        Ok(free) if free < needed.saturating_add(MARGIN) => Err(BuddyError::DiskFull),
        _ => Ok(()), // if we can't tell, let the write itself decide
    }
}

/// Bytes free on the drive that holds `dir`, which needn't exist yet.
pub fn free_space(dir: &Path) -> Option<u64> {
    let there = dir.ancestors().find(|p| p.is_dir())?;
    fs4::available_space(there).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn free_space_is_read_even_for_a_folder_not_made_yet() {
        let d = tempfile::tempdir().unwrap();
        assert!(free_space(d.path()).is_some_and(|n| n > 0));
        assert!(free_space(&d.path().join("not/yet")).is_some());
        assert_eq!(free_space(Path::new("")), None);
    }

    #[test]
    fn detects_lack_of_space() {
        let d = tempfile::tempdir().unwrap();
        assert!(ensure_space(d.path(), 1024).is_ok());
        assert_eq!(
            ensure_space(d.path(), u64::MAX / 2),
            Err(BuddyError::DiskFull)
        );
    }
}
