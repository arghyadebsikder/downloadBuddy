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

#[cfg(test)]
mod tests {
    use super::*;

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
