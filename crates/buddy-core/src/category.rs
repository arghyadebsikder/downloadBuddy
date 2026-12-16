use crate::types::Category;
use std::path::{Path, PathBuf};

pub fn category_for(file_name: &str, mime: Option<&str>) -> Category {
    let ext = Path::new(file_name)
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "mp4" | "mkv" | "avi" | "mov" | "webm" | "wmv" | "flv" | "m4v" | "ts" | "mpg" | "mpeg" => {
            Category::Video
        }
        "mp3" | "flac" | "wav" | "m4a" | "aac" | "ogg" | "opus" | "wma" => Category::Music,
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "epub" | "odt"
        | "csv" => Category::Documents,
        "zip" | "rar" | "7z" | "gz" | "tar" | "bz2" | "xz" | "tgz" | "iso" => Category::Compressed,
        "exe" | "msi" | "dmg" | "pkg" | "deb" | "rpm" | "apk" | "appimage" => Category::Programs,
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "ico" | "tiff" | "avif" => {
            Category::Images
        }
        _ => match mime.unwrap_or("").split('/').next() {
            Some("video") => Category::Video,
            Some("audio") => Category::Music,
            Some("image") => Category::Images,
            _ => Category::Other,
        },
    }
}

pub fn folder_name(c: Category) -> &'static str {
    match c {
        Category::Video => "Video",
        Category::Music => "Music",
        Category::Documents => "Documents",
        Category::Compressed => "Compressed",
        Category::Programs => "Programs",
        Category::Images => "Images",
        Category::Other => "Other",
    }
}

/// The same folder, however it was typed: Windows ignores case and a trailing slash.
pub fn same_dir(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    if cfg!(windows) {
        let norm = |p: &Path| {
            p.to_string_lossy()
                .replace('/', "\\")
                .trim_end_matches('\\')
                .to_lowercase()
        };
        return norm(a) == norm(b);
    }
    false
}

/// `base/Video`, `base/Compressed`... for a file name, like IDM's folders.
pub fn sorted_dir(base: &Path, file_name: &str, mime: Option<&str>) -> PathBuf {
    base.join(folder_name(category_for(file_name, mime)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorts_into_type_folders() {
        let base = Path::new("dl");
        assert_eq!(sorted_dir(base, "setup.exe", None), base.join("Programs"));
        assert_eq!(sorted_dir(base, "a.zip", None), base.join("Compressed"));
        assert_eq!(sorted_dir(base, "a.pdf", None), base.join("Documents"));
        assert_eq!(sorted_dir(base, "a.mp4", None), base.join("Video"));
        assert!(same_dir(Path::new("dl"), Path::new("dl")));
        assert!(!same_dir(Path::new("dl"), Path::new("dl/Video")));
    }

    #[test]
    fn categories() {
        assert_eq!(category_for("a.MP4", None), Category::Video);
        assert_eq!(category_for("a.iso", None), Category::Compressed);
        assert_eq!(category_for("noext", Some("audio/mpeg")), Category::Music);
        assert_eq!(category_for("noext", None), Category::Other);
    }
}
