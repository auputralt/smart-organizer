use eframe::egui;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};

use crate::organizer;

// --- Messages from background threads ---

enum WatchMsg {
    Moved { name: String, folder: String },
    Error(String),
}

enum DedupeMsg {
    Progress(usize, usize),
    Done(Vec<DupeGroup>),
}

struct DupeGroup {
    size: u64,
    files: Vec<PathBuf>,
}

// --- Tab state ---

#[derive(Default, PartialEq)]
enum Tab {
    #[default]
    Watch,
    Dedupe,
}

// --- App state ---

pub struct App {
    tab: Tab,

    // Watch
    watch_dir: String,
    delay: f32,
    watching: bool,
    watch_log: Vec<String>,
    watch_rx: Option<mpsc::Receiver<WatchMsg>>,
    watch_stop: Arc<AtomicBool>,

    // Dedupe
    dedupe_dir: String,
    scanning: bool,
    dedupe_results: Vec<DupeGroup>,
    dedupe_rx: Option<mpsc::Receiver<DedupeMsg>>,
    dedupe_stop: Arc<AtomicBool>,
    dedupe_progress: (usize, usize),

    // UI
    error_msg: Option<String>,
}

impl Default for App {
    fn default() -> Self {
        let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
        let downloads = format!("{home}/Downloads");
        let watch_dir = if PathBuf::from(&downloads).is_dir() { downloads } else { home };

        Self {
            tab: Tab::Watch,
            watch_dir,
            delay: 2.0,
            watching: false,
            watch_log: Vec::new(),
            watch_rx: None,
            watch_stop: Arc::new(AtomicBool::new(false)),
            dedupe_dir: String::new(),
            scanning: false,
            dedupe_results: Vec::new(),
            dedupe_rx: None,
            dedupe_stop: Arc::new(AtomicBool::new(false)),
            dedupe_progress: (0, 0),
            error_msg: None,
        }
    }
}

// --- Public entry point ---

pub fn run() -> anyhow::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([580.0, 520.0])
            .with_min_inner_size([420.0, 320.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Smart Organizer",
        options,
        Box::new(|_cc| Ok(Box::new(App::default()))),
    )
    .map_err(|e| anyhow::anyhow!("{e:?}"))
}

// --- Background thread starters ---

impl App {
    fn start_watcher(&mut self) {
        let dir = PathBuf::from(&self.watch_dir);
        if !dir.is_dir() {
            self.error_msg = Some("Folder does not exist.".into());
            return;
        }

        let delay = self.delay as u64;
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        self.watch_stop = stop.clone();
        self.watch_rx = Some(rx);
        self.watching = true;
        self.watch_log.clear();
        self.error_msg = None;

        std::thread::spawn(move || {
            if let Err(e) = bg_watcher(dir, delay, tx, stop) {
                tracing::error!("Watcher: {e}");
            }
        });
    }

    fn stop_watcher(&mut self) {
        self.watch_stop.store(true, Ordering::Relaxed);
        self.watching = false;
        self.watch_rx = None;
    }

    fn start_dedupe(&mut self) {
        let dir = PathBuf::from(&self.dedupe_dir);
        if !dir.is_dir() {
            self.error_msg = Some("Folder does not exist.".into());
            return;
        }

        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        self.dedupe_stop = stop.clone();
        self.dedupe_rx = Some(rx);
        self.scanning = true;
        self.dedupe_results.clear();
        self.dedupe_progress = (0, 0);
        self.error_msg = None;

        std::thread::spawn(move || {
            if let Err(e) = bg_dedupe(dir, tx, stop) {
                tracing::error!("Dedupe: {e}");
            }
        });
    }
}

// --- Background: Watcher ---

fn bg_watcher(
    dir: PathBuf,
    delay_secs: u64,
    tx: mpsc::Sender<WatchMsg>,
    stop: Arc<AtomicBool>,
) -> anyhow::Result<()> {
    use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};

    let dir = dir.canonicalize()?;
    anyhow::ensure!(dir.is_dir());

    let (ntx, nrx) = mpsc::channel::<Result<Event, notify::Error>>();
    let mut watcher =
        RecommendedWatcher::new(move |res| { let _ = ntx.send(res); }, notify::Config::default())?;
    watcher.watch(&dir, RecursiveMode::NonRecursive)?;

    let mut pending: HashMap<PathBuf, (u64, std::time::Instant)> = HashMap::new();

    while !stop.load(Ordering::Relaxed) {
        match nrx.recv_timeout(std::time::Duration::from_millis(500)) {
            Ok(Ok(event)) => {
                let relevant = matches!(
                    event.kind,
                    EventKind::Create(notify::event::CreateKind::File)
                        | EventKind::Modify(notify::event::ModifyKind::Data(_))
                        | EventKind::Modify(notify::event::ModifyKind::Name(_))
                );
                if !relevant { continue; }
                for path in event.paths {
                    if !path.is_file() || organizer::is_temp_file(&path) { continue; }
                    let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                    pending
                        .entry(path)
                        .and_modify(|(_, t)| *t = std::time::Instant::now())
                        .or_insert((size, std::time::Instant::now()));
                }
            }
            Ok(Err(e)) => { let _ = tx.send(WatchMsg::Error(e.to_string())); }
            Err(_) => {}
        }

        let now = std::time::Instant::now();
        let threshold = std::time::Duration::from_secs(delay_secs);
        let mut ready = Vec::new();
        let mut stale = Vec::new();

        for (path, (ref mut last_size, ref mut last_changed)) in pending.iter_mut() {
            match std::fs::metadata(path) {
                Ok(meta) => {
                    let cur = meta.len();
                    if cur != *last_size {
                        *last_size = cur;
                        *last_changed = now;
                    } else if now.duration_since(*last_changed) >= threshold {
                        ready.push(path.clone());
                    }
                }
                Err(_) => stale.push(path.clone()),
            }
        }

        for p in stale { pending.remove(&p); }
        for path in ready {
            pending.remove(&path);
            let folder = organizer::destination_folder(&path);
            match organizer::safe_move(&path, &dir.join(folder)) {
                Ok(_) => {
                    let name = path.file_name().unwrap().to_string_lossy().to_string();
                    let _ = tx.send(WatchMsg::Moved { name, folder: folder.to_string() });
                }
                Err(e) => { let _ = tx.send(WatchMsg::Error(e.to_string())); }
            }
        }
    }
    Ok(())
}

// --- Background: Dedupe ---

fn bg_dedupe(
    dir: PathBuf,
    tx: mpsc::Sender<DedupeMsg>,
    _stop: Arc<AtomicBool>,
) -> anyhow::Result<()> {
    use rayon::prelude::*;
    use std::io::Read;
    use xxhash_rust::xxh3::Xxh3;

    let dir = dir.canonicalize()?;
    anyhow::ensure!(dir.is_dir());

    let mut size_map: HashMap<u64, Vec<PathBuf>> = HashMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        if let Ok(entries) = std::fs::read_dir(&current) {
            for entry in entries.flatten() {
                let path = entry.path();
                if let Ok(meta) = std::fs::symlink_metadata(&path) {
                    if meta.is_dir() { stack.push(path); }
                    else if meta.is_file() && meta.len() > 0 {
                        size_map.entry(meta.len()).or_default().push(path);
                    }
                }
            }
        }
    }

    let candidates: Vec<_> = size_map.into_iter().filter(|(_, f)| f.len() > 1).collect();
    let total: usize = candidates.iter().map(|(_, f)| f.len()).sum();

    if total == 0 {
        let _ = tx.send(DedupeMsg::Done(Vec::new()));
        return Ok(());
    }

    let entries: Vec<_> = candidates
        .iter()
        .enumerate()
        .flat_map(|(i, (_, files))| files.iter().map(move |f| (i, f.clone())))
        .collect();

    let tx2 = tx.clone();
    let counter = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter2 = counter.clone();

    let results: Vec<_> = entries
        .par_iter()
        .map(|(idx, path)| {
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
            let done = counter2.fetch_add(1, Ordering::Relaxed) + 1;
            if done % 50 == 0 || done == total {
                let _ = tx2.send(DedupeMsg::Progress(done, total));
            }
            (*idx, path.clone(), hash)
        })
        .collect();

    let mut grouped: HashMap<(usize, u64), Vec<PathBuf>> = HashMap::new();
    for (idx, path, h) in results {
        if let Some(h) = h { grouped.entry((idx, h)).or_default().push(path); }
    }

    let dupes: Vec<DupeGroup> = grouped
        .into_iter()
        .filter(|(_, f)| f.len() > 1)
        .map(|((idx, _), mut files)| {
            files.sort_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok());
            DupeGroup { size: candidates[idx].0, files }
        })
        .collect();

    let _ = tx.send(DedupeMsg::Done(dupes));
    Ok(())
}

// --- eframe::App ---

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.process_messages();

        if self.watching || self.scanning {
            ctx.request_repaint();
        }

        egui::CentralPanel::default().show(ctx, |ui| {
            // Header
            ui.vertical_centered(|ui| {
                ui.add_space(6.0);
                ui.heading("Smart Organizer");
            });
            ui.add_space(4.0);

            // Tabs
            ui.horizontal(|ui| {
                if ui.selectable_label(self.tab == Tab::Watch, "Watch").clicked() {
                    self.tab = Tab::Watch;
                }
                if ui.selectable_label(self.tab == Tab::Dedupe, "Find Duplicates").clicked() {
                    self.tab = Tab::Dedupe;
                }
            });
            ui.separator();
            ui.add_space(8.0);

            match self.tab {
                Tab::Watch => self.show_watch(ui),
                Tab::Dedupe => self.show_dedupe(ui),
            }

            // Error bar
            if let Some(msg) = &self.error_msg {
                ui.add_space(4.0);
                ui.colored_label(egui::Color32::from_rgb(220, 60, 60), msg);
            }
        });
    }
}

// --- UI panels ---

impl App {
    fn show_watch(&mut self, ui: &mut egui::Ui) {
        ui.label("Folder to watch:");
        ui.horizontal(|ui| {
            let width = ui.available_width() - 90.0;
            ui.add_sized([width, 22.0], egui::TextEdit::singleline(&mut self.watch_dir));
            if ui.button("Browse...").clicked() {
                let start = PathBuf::from(&self.watch_dir);
                let dir = if start.is_dir() { start } else { PathBuf::from(".") };
                if let Some(path) = rfd::FileDialog::new().set_directory(dir).pick_folder() {
                    self.watch_dir = path.display().to_string();
                }
            }
        });

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label("Wait:");
            ui.add(egui::Slider::new(&mut self.delay, 1.0..=10.0).text("sec"));
        });

        ui.add_space(10.0);

        let (label, color) = if self.watching {
            ("Stop", egui::Color32::from_rgb(180, 50, 50))
        } else {
            ("Start Watching", egui::Color32::from_rgb(50, 140, 50))
        };

        ui.horizontal(|ui| {
            if ui.add_sized([180.0, 34.0], egui::Button::new(label).fill(color)).clicked() {
                if self.watching { self.stop_watcher(); } else { self.start_watcher(); }
            }
            if self.watching {
                ui.add(egui::Spinner::new());
                ui.label("Listening for new files...");
            }
        });

        ui.add_space(8.0);
        ui.label("Activity:");
        egui::ScrollArea::vertical()
            .max_height(ui.available_height() - 10.0)
            .show(ui, |ui| {
                if self.watch_log.is_empty() {
                    ui.label(egui::RichText::new("No files moved yet.").color(egui::Color32::GRAY));
                }
                for entry in &self.watch_log {
                    ui.colored_label(egui::Color32::from_rgb(80, 160, 80), entry);
                }
            });
    }

    fn show_dedupe(&mut self, ui: &mut egui::Ui) {
        ui.label("Folder to scan:");
        ui.horizontal(|ui| {
            let width = ui.available_width() - 90.0;
            ui.add_sized([width, 22.0], egui::TextEdit::singleline(&mut self.dedupe_dir));
            if ui.button("Browse...").clicked() {
                if let Some(path) = rfd::FileDialog::new().pick_folder() {
                    self.dedupe_dir = path.display().to_string();
                }
            }
        });

        ui.add_space(10.0);

        if self.scanning {
            let (cur, tot) = self.dedupe_progress;
            let frac = if tot > 0 { cur as f32 / tot as f32 } else { 0.0 };
            ui.add(egui::ProgressBar::new(frac).text(format!("Hashing {cur}/{tot}")));
        } else {
            if ui.add_sized([200.0, 34.0], egui::Button::new("Scan for Duplicates")).clicked() {
                self.start_dedupe();
            }
        }

        ui.add_space(8.0);

        if !self.dedupe_results.is_empty() {
            let reclaimable: u64 = self.dedupe_results.iter()
                .map(|g| g.size * (g.files.len() as u64 - 1))
                .sum();

            ui.colored_label(
                egui::Color32::from_rgb(200, 150, 30),
                format!("Found {} groups  |  {} reclaimable", self.dedupe_results.len(), human_size(reclaimable)),
            );

            ui.add_space(4.0);

            egui::ScrollArea::vertical()
                .max_height(ui.available_height() - 80.0)
                .show(ui, |ui| {
                    for group in &self.dedupe_results {
                        ui.group(|ui| {
                            ui.label(format!("{} copies | {}", group.files.len(), human_size(group.size)));
                            for (i, path) in group.files.iter().enumerate() {
                                let (tag, color) = if i == 0 {
                                    ("KEEP", egui::Color32::from_rgb(60, 160, 60))
                                } else {
                                    ("DUP", egui::Color32::from_rgb(200, 70, 70))
                                };
                                ui.horizontal(|ui| {
                                    ui.colored_label(color, format!("[{tag}]"));
                                    ui.label(path.display().to_string());
                                });
                            }
                        });
                    }
                });

            ui.add_space(4.0);
            if ui.add_sized(
                [200.0, 34.0],
                egui::Button::new("Delete All Duplicates").fill(egui::Color32::from_rgb(180, 50, 50)),
            ).clicked() {
                let mut freed = 0u64;
                for group in &self.dedupe_results {
                    for path in &group.files[1..] {
                        if std::fs::remove_file(path).is_ok() {
                            freed += group.size;
                        }
                    }
                }
                self.watch_log.push(format!("Freed {}", human_size(freed)));
                self.dedupe_results.clear();
            }
        } else if !self.scanning && self.dedupe_rx.is_none() {
            ui.label(egui::RichText::new("Pick a folder and scan.").color(egui::Color32::GRAY));
        }
    }

    fn process_messages(&mut self) {
        if let Some(rx) = &self.watch_rx {
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    WatchMsg::Moved { name, folder } => {
                        self.watch_log.push(format!("{name}  ->  {folder}/"));
                    }
                    WatchMsg::Error(e) => {
                        self.watch_log.push(format!("Error: {e}"));
                    }
                }
            }
        }

        let dedupe_rx = self.dedupe_rx.take();
        if let Some(rx) = dedupe_rx {
            let mut keep = true;
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    DedupeMsg::Progress(cur, tot) => self.dedupe_progress = (cur, tot),
                    DedupeMsg::Done(groups) => {
                        self.scanning = false;
                        self.dedupe_results = groups;
                        keep = false;
                    }
                }
            }
            if keep { self.dedupe_rx = Some(rx); }
        }
    }
}

fn human_size(bytes: u64) -> String {
    const UNITS: &[&str] = &["B", "KB", "MB", "GB"];
    let mut v = bytes as f64;
    for (i, unit) in UNITS.iter().enumerate() {
        if v < 1024.0 || i == UNITS.len() - 1 { return format!("{v:.1} {unit}"); }
        v /= 1024.0;
    }
    format!("{bytes} B")
}
