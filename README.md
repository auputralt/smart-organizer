# Smart Organizer

A desktop app that automatically organizes your files and finds duplicates.

It watches any folder (like your Downloads) and sorts new files into categories — Images, Documents, Videos, Audio, and more. It also scans folders for duplicate files and lets you delete them.

Built with Rust. Works on macOS, Windows, and Linux.

---

## Features

- **File Watcher** — Monitors a folder and auto-moves new files into categorized subfolders
- **Duplicate Finder** — Scans folders recursively and finds exact duplicate files using xxHash3
- **GUI Mode** — Click and use. No terminal needed
- **CLI Mode** — Full control from the command line
- **Dry Run** — Preview what duplicates would be deleted before actually deleting anything
- **Safe Moves** — If a file can't be renamed (cross-drive), it copies + verifies integrity
- **Collision Handling** — If a file with the same name exists, it uses `file (1).txt`, `file (2).txt` naming
- **Temp File Detection** — Ignores `.crdownload`, `.part`, `.tmp`, and other download-in-progress files

---

## Screenshots

### GUI Mode
```
┌─────────────────────────────────────┐
│         Smart Organizer             │
├─────────────────────────────────────┤
│  [Watch]  [Find Duplicates]        │
├─────────────────────────────────────┤
│                                     │
│  Folder: [/Users/you/Downloads] [Browse...] │
│  Wait: [===2===] sec               │
│                                     │
│  [ Start Watching ]                 │
│                                     │
│  Activity:                          │
│    photo.jpg   ->  Images/          │
│    report.pdf  ->  Documents/       │
│    song.mp3    ->  Audio/           │
│                                     │
└─────────────────────────────────────┘
```

---

## How to Use

### Option 1: GUI (easiest)

Just open the app. The window appears.

**Watch a folder:**
1. The folder path defaults to your `~/Downloads`
2. Click **Browse...** to pick a different folder
3. Adjust the **Wait** slider (how long before moving a file that's still downloading)
4. Click **Start Watching**
5. Drop files into that folder — they get sorted automatically
6. Click **Stop** when done

**Find duplicates:**
1. Switch to the **Find Duplicates** tab
2. Click **Browse...** and pick a folder
3. Click **Scan for Duplicates**
4. Wait for the scan to finish
5. You'll see groups like:
   ```
   [KEEP] /Users/you/Downloads/photo.jpg
   [DUP]  /Users/you/Documents/photo.jpg
   ```
6. Click **Delete All Duplicates** to remove the DUP files (keeps the oldest in each group)

### Option 2: Command Line

**Watch mode** — auto-organize files:
```bash
smart_organizer watch                          # watches ~/Downloads
smart_organizer watch --dir ~/Desktop --delay 5  # custom folder, 5-sec delay
```

**Find duplicates:**
```bash
smart_organizer dedupe --dir ~/Downloads --dry-run     # preview only, safe
smart_organizer dedupe --dir ~/Downloads --auto-delete  # actually delete
```

**Verbose logging:**
```bash
smart_organizer -v watch
smart_organizer -v dedupe --dir ~/Downloads --dry-run
```

---

## File Categories

Files are sorted into these folders based on extension:

| Folder      | File Types                                        |
|-------------|---------------------------------------------------|
| Images      | jpg, jpeg, png, gif, bmp, svg, webp, ico, heic, raw |
| Documents   | pdf, doc, docx, txt, rtf, odt, xls, xlsx, ppt, pptx, csv, md |
| Videos      | mp4, mkv, avi, mov, wmv, flv, webm, ts            |
| Audio       | mp3, wav, flac, aac, ogg, wma, m4a                |
| Archives    | zip, tar, gz, rar, 7z, bz2, xz, tgz, zst          |
| Code        | rs, py, js, ts, html, css, json, yaml, toml, c, cpp, go |
| Installers  | exe, msi, dmg, app, deb, rpm, pkg, run            |
| Fonts       | ttf, otf, woff, woff2, eot                        |
| DiskImages  | iso, img, vmdk, vhd, qcow2                        |
| Torrents    | torrent                                           |
| Other       | anything not listed above                          |

---

## Build from Source

### Prerequisites

- [Rust](https://rustup.rs) (install with: `curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh`)

### Build

```bash
cd smart_organizer
cargo build --release
```

The binary is at `target/release/smart_organizer`.

### Run

```bash
# GUI mode (no arguments)
./target/release/smart_organizer

# CLI mode
./target/release/smart_organizer watch
./target/release/smart_organizer dedupe --dir ~/Downloads --dry-run
```

---

## How It Works

### File Watcher
1. Uses the OS-native file watcher (`notify` crate) to detect new/modified files
2. Ignores temporary download files (`.crdownload`, `.part`, `.tmp`, etc.)
3. Waits for the file to stop growing (configurable delay, default 2 seconds)
4. Determines the category from the file extension
5. Moves the file into a subfolder (e.g., `Downloads/photo.jpg` -> `Downloads/Images/photo.jpg`)
6. If the file name already exists, uses `photo (1).jpg`, `photo (2).jpg` naming
7. If the file can't be moved (cross-filesystem), copies + verifies size, then deletes original

### Duplicate Finder
1. Scans the folder recursively
2. Groups files by size (files with unique sizes are skipped)
3. Hashes remaining candidates with **xxHash3** (very fast, non-cryptographic)
4. Uses parallel hashing via **Rayon** (multi-core)
5. Groups identical files together, sorts by oldest modification date
6. The oldest file in each group is marked **[KEEP]**, others are **[DUP]**

---

## Architecture

```
src/
├── main.rs       Entry point, CLI argument parsing
├── gui.rs        GUI mode (eframe/egui desktop window)
├── config.rs     File extension mappings (built once with LazyLock)
├── organizer.rs  File classification + safe move logic
├── watch.rs      File watcher (CLI mode, blocks until Ctrl+C)
└── dedupe.rs     Duplicate finder (CLI mode, with progress bar)
```

### Key Technical Details

- **`LazyLock`** — Extension map is allocated once at runtime, never rebuilt
- **xxHash3** — Fastest non-crypto hash, ~30 GB/s on modern hardware
- **Rayon** — Parallel file hashing across all CPU cores
- **eframe/egui** — Native desktop GUI, renders via OpenGL/Glow
- **notify** — OS-native file system events (FSEvents on macOS, ReadDirectoryChangesW on Windows, inotify on Linux)

---

## Can I Deploy This Online?

No — this is a **native desktop app**, not a web app. It runs on your computer as a `.exe` (Windows), binary (macOS/Linux).

However, you can **distribute it for free**:

| Method                  | How                                                   | Cost  |
|-------------------------|-------------------------------------------------------|-------|
| GitHub Releases         | Upload the binary to a GitHub repo release page       | Free  |
| Share the binary        | Send the file directly, or put it on Google Drive etc | Free  |
| Homebrew (macOS)        | Create a Homebrew formula/tap                         | Free  |
| Scoop (Windows)         | Create a Scoop manifest                               | Free  |

To create a GitHub Release:

```bash
# Build for your platform
cargo build --release

# Create a git repo and push
git init && git add . && git commit -m "v0.1.0"
gh repo create smart-organizer --public --push

# Create a release with the binary attached
gh release create v0.1.0 target/release/smart_organizer --title "v0.1.0" --notes "First release"
```

Anyone can then download the binary from your GitHub Releases page.

### Cross-Platform Builds

To build for other operating systems:

```bash
# Windows (from macOS, needs cargo-cross or a Windows machine)
cargo install cross
cross build --release --target x86_64-pc-windows-gnu

# Linux (from macOS)
cross build --release --target x86_64-unknown-linux-gnu

# macOS universal binary (Intel + Apple Silicon)
cargo build --release --target aarch64-apple-darwin
cargo build --release --target x86_64-apple-darwin
lipo -create -output smart_organizer target/aarch64-apple-darwin/release/smart_organizer target/x86_64-apple-darwin/release/smart_organizer
```

---

## License

MIT — use it however you want.
