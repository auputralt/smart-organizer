use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use tracing::info;
use crate::config;

pub fn destination_folder(path: &Path) -> &'static str {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);

    match ext {
        Some(ref e) => config::EXTENSION_MAP.get(e.as_str()).copied().unwrap_or("Other"),
        None => "Other",
    }
}

pub fn is_temp_file(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);

    match ext {
        Some(ref e) => config::TEMP_EXTENSIONS.contains(&e.as_str()),
        None => false,
    }
}

pub fn safe_move(src: &Path, dest_dir: &Path) -> Result<PathBuf> {
    std::fs::create_dir_all(dest_dir)
        .with_context(|| format!("Failed to create directory: {}", dest_dir.display()))?;

    let file_name = src.file_name().context("Source path has no file-name component")?;
    let mut dest = dest_dir.join(file_name);

    // Human-friendly collision avoidance: file.txt -> file (1).txt
    if dest.exists() {
        let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("file");
        let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("");

        let mut counter = 1;
        while dest.exists() {
            let new_name = if ext.is_empty() {
                format!("{} ({})", stem, counter)
            } else {
                format!("{} ({}).{}", stem, counter, ext)
            };
            dest = dest_dir.join(&new_name);
            counter += 1;
        }
    }

    if std::fs::rename(src, &dest).is_err() {
        std::fs::copy(src, &dest).with_context(|| format!("Failed to copy {} → {}", src.display(), dest.display()))?;

        let src_len = std::fs::metadata(src)?.len();
        let dst_len = std::fs::metadata(&dest)?.len();

        if src_len != dst_len {
            let _ = std::fs::remove_file(&dest);
            anyhow::bail!("Copy integrity check failed for {}", src.display());
        }
        std::fs::remove_file(src)?;
    }

    info!(src = %src.display(), dest = %dest.display(), "File moved");
    Ok(dest)
}
