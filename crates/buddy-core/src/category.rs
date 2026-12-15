use crate::types::Category;
use std::path::Path;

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categories() {
        assert_eq!(category_for("a.MP4", None), Category::Video);
        assert_eq!(category_for("a.iso", None), Category::Compressed);
        assert_eq!(category_for("noext", Some("audio/mpeg")), Category::Music);
        assert_eq!(category_for("noext", None), Category::Other);
    }
}
