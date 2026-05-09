use std::collections::HashMap;
use std::sync::LazyLock;

pub const TEMP_EXTENSIONS: &[&str] = &[
    "crdownload", "part", "tmp", "download", "partial",
    "opdownload", "aria2", "temp", "downloading", "unconfirmed",
];

/// LazyLock ensures this HashMap is built exactly once at runtime,
/// saving CPU cycles compared to rebuilding it on every file move.
pub static EXTENSION_MAP: LazyLock<HashMap<&'static str, &'static str>> = LazyLock::new(|| {
    let mut m = HashMap::new();

    let mappings = [
        (vec!["jpg", "jpeg", "png", "gif", "bmp", "svg", "webp", "ico", "heic", "raw"], "Images"),
        (vec!["pdf", "doc", "docx", "txt", "rtf", "odt", "xls", "xlsx", "ppt", "pptx", "csv", "md"], "Documents"),
        (vec!["mp4", "mkv", "avi", "mov", "wmv", "flv", "webm", "ts"], "Videos"),
        (vec!["mp3", "wav", "flac", "aac", "ogg", "wma", "m4a"], "Audio"),
        (vec!["zip", "tar", "gz", "rar", "7z", "bz2", "xz", "tgz", "zst"], "Archives"),
        (vec!["rs", "py", "js", "ts", "html", "css", "json", "yaml", "toml", "c", "cpp", "go"], "Code"),
        (vec!["exe", "msi", "dmg", "app", "deb", "rpm", "pkg", "run"], "Installers"),
        (vec!["ttf", "otf", "woff", "woff2", "eot"], "Fonts"),
        (vec!["iso", "img", "vmdk", "vhd", "qcow2"], "DiskImages"),
        (vec!["torrent"], "Torrents"),
    ];

    for (exts, folder) in mappings {
        for ext in exts {
            m.insert(ext, folder);
        }
    }
    m
});
