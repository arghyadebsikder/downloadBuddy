use crate::error::Result;
use std::{
    fs::{File, OpenOptions},
    path::{Path, PathBuf},
};

/// A file written at arbitrary offsets by many workers at once.
pub struct PartFile {
    file: File,
    pub path: PathBuf,
}

impl PartFile {
    /// Creates the part file; with a known size the space is reserved up front.
    pub fn create(path: &Path, size: Option<u64>) -> Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(path)?;
        if let Some(s) = size {
            file.set_len(s)?;
        }
        Ok(Self {
            file,
            path: path.into(),
        })
    }

    pub fn open_existing(path: &Path) -> Result<Self> {
        Ok(Self {
            file: OpenOptions::new().read(true).write(true).open(path)?,
            path: path.into(),
        })
    }

    pub fn len(&self) -> u64 {
        self.file.metadata().map(|m| m.len()).unwrap_or(0)
    }

    pub fn set_len(&self, n: u64) -> Result<()> {
        Ok(self.file.set_len(n)?)
    }

    pub fn write_at(&self, mut offset: u64, mut buf: &[u8]) -> Result<()> {
        while !buf.is_empty() {
            #[cfg(unix)]
            let n = std::os::unix::fs::FileExt::write_at(&self.file, buf, offset)?;
            #[cfg(windows)]
            let n = std::os::windows::fs::FileExt::seek_write(&self.file, buf, offset)?;
            if n == 0 {
                return Err(std::io::Error::from(std::io::ErrorKind::WriteZero).into());
            }
            offset += n as u64;
            buf = &buf[n..];
        }
        Ok(())
    }

    pub fn sync(&self) -> Result<()> {
        Ok(self.file.sync_data()?)
    }

    /// Moves the part file to its final name (copy + delete across devices).
    pub fn finalize(&self, dest: &Path) -> Result<()> {
        self.sync()?;
        if std::fs::rename(&self.path, dest).is_err() {
            std::fs::copy(&self.path, dest)?;
            std::fs::remove_file(&self.path)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concurrent_writes_at_offsets() {
        let d = tempfile::tempdir().unwrap();
        let f = std::sync::Arc::new(
            PartFile::create(&d.path().join("x.buddypart"), Some(8000)).unwrap(),
        );
        let hs: Vec<_> = (0..8u8)
            .map(|i| {
                let f = f.clone();
                std::thread::spawn(move || f.write_at(i as u64 * 1000, &vec![i; 1000]).unwrap())
            })
            .collect();
        hs.into_iter().for_each(|h| h.join().unwrap());
        let dest = d.path().join("x.bin");
        f.finalize(&dest).unwrap();
        let data = std::fs::read(dest).unwrap();
        assert_eq!(data.len(), 8000);
        assert!((0..8000).all(|i| data[i] == (i / 1000) as u8));
    }
}
