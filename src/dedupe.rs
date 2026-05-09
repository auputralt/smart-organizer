use anyhow::Result;
use indicatif::{ProgressBar, ProgressStyle};
use rayon::prelude::*;
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use tracing::warn;
use xxhash_rust::xxh3::Xxh3;

struct DuplicateGroup {
    hash: u64,
    size: u64,
    files: Vec<PathBuf>,
}

pub fn run(dir: PathBuf, auto_delete: bool, dry_run: bool) -> Result<()> {
    let dir = dir.canonicalize()?;
    if !dir.is_dir() { anyhow::bail!("Not a directory: {}", dir.display()); }

    println!("smart_organizer — Duplicate Finder");
    println!("Scanning: {}\n", dir.display());

    let size_groups = collect_and_group_by_size(&dir)?;
    let candidate_groups: Vec<_> = size_groups.into_iter().filter(|(_, f)| f.len() > 1).collect();
    let candidate_count: usize = candidate_groups.iter().map(|(_, f)| f.len()).sum();

    if candidate_groups.is_empty() {
        println!("No potential duplicates found.");
        return Ok(());
    }

    println!("Hashing {} candidates...", candidate_count);
    let pb = ProgressBar::new(candidate_count as u64);
    pb.set_style(ProgressStyle::default_bar().template("{spinner:.cyan} [{bar:40.cyan/dim}] {pos}/{len}")?);

    let duplicates = hash_and_find_duplicates(candidate_groups, &pb)?;
    pb.finish_and_clear();

    if duplicates.is_empty() {
        println!("No exact duplicates found.");
        return Ok(());
    }

    let reclaimable: u64 = duplicates.iter().map(|g| g.size * (g.files.len() as u64 - 1)).sum();
    println!("Found {} duplicate groups. Reclaimable space: {}\n", duplicates.len(), human_readable_size(reclaimable));

    for (i, group) in duplicates.iter().enumerate() {
        println!("Group {} — {}x {} (xxh3: {:016x})", i + 1, group.files.len(), human_readable_size(group.size), group.hash);
        for (j, path) in group.files.iter().enumerate() {
            println!("  [{}] {}", if j == 0 { "KEEP" } else { "DUP " }, path.display());
        }
        println!();
    }

    if auto_delete || dry_run {
        println!("{}", if dry_run { "[DRY RUN] Would delete:" } else { "Deleting duplicates:" });
        let mut freed = 0;

        for group in &duplicates {
            for path in &group.files[1..] {
                if dry_run {
                    println!("  Would delete: {}", path.display());
                    freed += group.size;
                } else {
                    match std::fs::remove_file(path) {
                        Ok(()) => { println!("  Deleted: {}", path.display()); freed += group.size; }
                        Err(e) => warn!("Failed to delete {}: {}", path.display(), e),
                    }
                }
            }
        }
        println!("\n{} {}", if dry_run { "Would free:" } else { "Freed:" }, human_readable_size(freed));
    }

    Ok(())
}

fn collect_and_group_by_size(dir: &Path) -> Result<HashMap<u64, Vec<PathBuf>>> {
    let mut size_map: HashMap<u64, Vec<PathBuf>> = HashMap::new();
    let mut stack = vec![dir.to_path_buf()];

    while let Some(current) = stack.pop() {
        if let Ok(entries) = std::fs::read_dir(&current) {
            for entry in entries.flatten() {
                let path = entry.path();
                if let Ok(meta) = std::fs::symlink_metadata(&path) {
                    if meta.is_dir() { stack.push(path); }
                    else if meta.is_file() && meta.len() > 0 { size_map.entry(meta.len()).or_default().push(path); }
                }
            }
        }
    }
    Ok(size_map)
}

fn hash_and_find_duplicates(size_groups: Vec<(u64, Vec<PathBuf>)>, pb: &ProgressBar) -> Result<Vec<DuplicateGroup>> {
    let entries: Vec<_> = size_groups.iter().enumerate().flat_map(|(i, (_, files))| files.iter().map(move |f| (i, f.clone()))).collect();

    let results: Vec<_> = entries.par_iter().map(|(idx, path)| {
        let hash = std::fs::File::open(path).ok().and_then(|f| {
            let mut hasher = Xxh3::new();
            let mut reader = std::io::BufReader::with_capacity(64 * 1024, f);
            let mut buf = [0u8; 64 * 1024];
            while let Ok(n) = reader.read(&mut buf) {
                if n == 0 { break; }
                hasher.update(&buf[..n]);
            }
            Some(hasher.digest())
        });
        pb.inc(1);
        (*idx, path.clone(), hash)
    }).collect();

    let mut grouped: HashMap<(usize, u64), Vec<PathBuf>> = HashMap::new();
    for (idx, path, maybe_hash) in results {
        if let Some(h) = maybe_hash { grouped.entry((idx, h)).or_default().push(path); }
    }

    let mut duplicates: Vec<_> = grouped.into_iter().filter(|(_, f)| f.len() > 1).map(|((idx, hash), mut files)| {
        files.sort_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok());
        DuplicateGroup { hash, size: size_groups[idx].0, files }
    }).collect();

    duplicates.sort_by_key(|g| -(g.size as i64 * (g.files.len() as i64 - 1)));
    Ok(duplicates)
}

fn human_readable_size(bytes: u64) -> String {
    const UNITS: &[&str] = &["B", "KiB", "MiB", "GiB"];
    let mut v = bytes as f64;
    for (i, unit) in UNITS.iter().enumerate() {
        if v < 1024.0 || i == UNITS.len() - 1 { return format!("{v:.1} {unit}"); }
        v /= 1024.0;
    }
    format!("{bytes} B")
}
