//! File kind from name and type, for display, filtering, and grouping.

use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileKind {
    Folder,
    Application,
    Document,
    Image,
    Video,
    Audio,
    Code,
    Archive,
    Installer,
    Other,
}

/// Folders macOS shows as a single item (bundles).
const PACKAGE_EXTENSIONS: &[&str] = &[
    "app",
    "bundle",
    "framework",
    "plugin",
    "kext",
    "photoslibrary",
    "musiclibrary",
    "tvlibrary",
    "xcodeproj",
    "xcworkspace",
    "playground",
    "rtfd",
    "pages",
    "numbers",
    "key",
    "pkg",
    "mpkg",
];

pub fn extension_lower(path: &Path) -> Option<String> {
    path.extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
}

/// True for folders that macOS presents as one item (apps, libraries, bundles).
pub fn is_package(path: &Path, is_dir: bool) -> bool {
    is_dir && extension_lower(path).is_some_and(|ext| PACKAGE_EXTENSIONS.contains(&ext.as_str()))
}

pub fn classify(path: &Path, is_dir: bool) -> FileKind {
    let ext = extension_lower(path);
    let ext = ext.as_deref();
    if is_dir {
        return match ext {
            Some("app") => FileKind::Application,
            Some("pages" | "numbers" | "key" | "rtfd") => FileKind::Document,
            Some("pkg" | "mpkg") => FileKind::Installer,
            Some(e) if PACKAGE_EXTENSIONS.contains(&e) => FileKind::Other,
            _ => FileKind::Folder,
        };
    }
    match ext {
        Some(
            "pdf" | "doc" | "docx" | "pages" | "txt" | "md" | "rtf" | "odt" | "xls" | "xlsx"
            | "numbers" | "csv" | "ppt" | "pptx" | "key" | "epub",
        ) => FileKind::Document,
        Some(
            "jpg" | "jpeg" | "png" | "gif" | "heic" | "heif" | "webp" | "tiff" | "tif" | "bmp"
            | "svg" | "raw" | "dng" | "psd" | "ai" | "sketch" | "fig",
        ) => FileKind::Image,
        Some("mp4" | "mov" | "m4v" | "avi" | "mkv" | "webm" | "wmv" | "flv" | "mpg" | "mpeg") => {
            FileKind::Video
        }
        Some("mp3" | "m4a" | "wav" | "aac" | "flac" | "aiff" | "ogg" | "opus") => FileKind::Audio,
        Some(
            "rs" | "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "py" | "swift" | "kt" | "java"
            | "go" | "rb" | "php" | "c" | "h" | "cpp" | "hpp" | "cs" | "css" | "scss" | "html"
            | "json" | "yaml" | "yml" | "toml" | "sh" | "zsh" | "sql" | "vue" | "dart",
        ) => FileKind::Code,
        Some("zip" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "7z" | "rar" | "zst") => {
            FileKind::Archive
        }
        Some("dmg" | "pkg" | "mpkg" | "iso") => FileKind::Installer,
        _ => FileKind::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_common_files() {
        let cases = [
            ("a/report.PDF", FileKind::Document),
            ("photo.heic", FileKind::Image),
            ("clip.mov", FileKind::Video),
            ("song.m4a", FileKind::Audio),
            ("main.rs", FileKind::Code),
            ("backup.tar.gz", FileKind::Archive),
            ("Setup.dmg", FileKind::Installer),
            ("README", FileKind::Other),
        ];
        for (name, kind) in cases {
            assert_eq!(classify(Path::new(name), false), kind, "{name}");
        }
    }

    #[test]
    fn classifies_folders_and_packages() {
        assert_eq!(classify(Path::new("Projects"), true), FileKind::Folder);
        assert_eq!(
            classify(Path::new("Safari.app"), true),
            FileKind::Application
        );
        assert_eq!(
            classify(Path::new("Budget.numbers"), true),
            FileKind::Document
        );
        assert!(is_package(Path::new("Safari.app"), true));
        assert!(is_package(Path::new("Photos Library.photoslibrary"), true));
        assert!(!is_package(Path::new("Safari.app"), false));
        assert!(!is_package(Path::new("my.folder"), true));
    }
}
