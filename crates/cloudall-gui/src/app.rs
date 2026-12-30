use std::collections::VecDeque;
use std::time::{Duration, Instant};

use cloudall_core::{ProviderKind, SyncMode};
use eframe::egui::{self, Color32, RichText, Ui};

const BG: Color32 = Color32::from_rgb(15, 17, 23);
const PANEL_BG: Color32 = Color32::from_rgb(22, 25, 33);
const CARD_BG: Color32 = Color32::from_rgb(28, 32, 42);
const BORDER: Color32 = Color32::from_rgb(48, 54, 68);
const ACCENT: Color32 = Color32::from_rgb(96, 165, 250);
const GREEN: Color32 = Color32::from_rgb(74, 222, 128);
const AMBER: Color32 = Color32::from_rgb(251, 191, 36);
const RED: Color32 = Color32::from_rgb(248, 113, 113);
const MUTED: Color32 = Color32::from_rgb(148, 163, 184);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Overview,
    Pairs,
    Conflicts,
    Activity,
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PairState {
    Synced,
    Syncing,
    Paused,
}

impl PairState {
    fn label(self) -> &'static str {
        match self {
            PairState::Synced => "Synced",
            PairState::Syncing => "Syncing",
            PairState::Paused => "Paused",
        }
    }

    fn color(self) -> Color32 {
        match self {
            PairState::Synced => GREEN,
            PairState::Syncing => ACCENT,
            PairState::Paused => AMBER,
        }
    }
}

#[derive(Clone, Copy)]
enum EventKind {
    Info,
    Synced,
    Conflict,
}

impl EventKind {
    fn label(self) -> &'static str {
        match self {
            EventKind::Info => "info",
            EventKind::Synced => "synced",
            EventKind::Conflict => "conflict",
        }
    }

    fn color(self) -> Color32 {
        match self {
            EventKind::Info => MUTED,
            EventKind::Synced => GREEN,
            EventKind::Conflict => AMBER,
        }
    }
}

struct Pair {
    name: &'static str,
    provider: ProviderKind,
    local: &'static str,
    remote: &'static str,
    mode: SyncMode,
    state: PairState,
    progress: f32,
    pending: u32,
    conflicts: u32,
    up_bps: u64,
    down_bps: u64,
}

struct Conflict {
    pair: &'static str,
    path: &'static str,
    kind: &'static str,
    local: &'static str,
    remote: &'static str,
}

struct ActivityEvent {
    time: String,
    kind: EventKind,
    text: String,
}

pub struct CloudAllApp {
    tab: Tab,
    pairs: Vec<Pair>,
    conflicts: Vec<Conflict>,
    events: VecDeque<ActivityEvent>,
    simulate: bool,
    started: Instant,
    last_tick: Instant,
    tick_count: u64,
    upload_limit: u32,
    download_limit: u32,
    pause_on_metered: bool,
}

impl CloudAllApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        configure_style(&cc.egui_ctx);
        let now = Instant::now();
        let mut app = Self {
            tab: Tab::Overview,
            pairs: vec![
                Pair {
                    name: "Documents",
                    provider: ProviderKind::Gdrive,
                    local: "~/Documents",
                    remote: "/CloudAll/Documents",
                    mode: SyncMode::Bidirectional,
                    state: PairState::Synced,
                    progress: 0.0,
                    pending: 0,
                    conflicts: 1,
                    up_bps: 0,
                    down_bps: 0,
                },
                Pair {
                    name: "Projects",
                    provider: ProviderKind::Onedrive,
                    local: "~/Projects",
                    remote: "/CloudAll/Projects",
                    mode: SyncMode::Bidirectional,
                    state: PairState::Syncing,
                    progress: 0.62,
                    pending: 5,
                    conflicts: 0,
                    up_bps: 640_000,
                    down_bps: 140_000,
                },
                Pair {
                    name: "Media Backup",
                    provider: ProviderKind::S3,
                    local: "~/Pictures",
                    remote: "s3://cloudall/media",
                    mode: SyncMode::MirrorUpload,
                    state: PairState::Syncing,
                    progress: 0.24,
                    pending: 1,
                    conflicts: 0,
                    up_bps: 420_000,
                    down_bps: 0,
                },
                Pair {
                    name: "Team Share",
                    provider: ProviderKind::Webdav,
                    local: "~/Team",
                    remote: "https://cloud.example/dav",
                    mode: SyncMode::MirrorDownload,
                    state: PairState::Paused,
                    progress: 0.0,
                    pending: 0,
                    conflicts: 1,
                    up_bps: 0,
                    down_bps: 0,
                },
                Pair {
                    name: "NAS Archive",
                    provider: ProviderKind::Sftp,
                    local: "~/Archive",
                    remote: "nas.lan:/srv/cloudall",
                    mode: SyncMode::OneWayArchive,
                    state: PairState::Synced,
                    progress: 0.0,
                    pending: 0,
                    conflicts: 0,
                    up_bps: 0,
                    down_bps: 0,
                },
            ],
            conflicts: vec![
                Conflict {
                    pair: "Documents",
                    path: "Documents/notes.md",
                    kind: "content change",
                    local: "Local: edited 2 minutes ago",
                    remote: "Remote: edited 5 minutes ago",
                },
                Conflict {
                    pair: "Team Share",
                    path: "Team Share/budget.xlsx",
                    kind: "delete / modify",
                    local: "Local: modified yesterday",
                    remote: "Remote: deleted 3 hours ago",
                },
            ],
            events: VecDeque::new(),
            simulate: true,
            started: now,
            last_tick: now,
            tick_count: 0,
            upload_limit: 0,
            download_limit: 0,
            pause_on_metered: true,
        };

        app.push_event(EventKind::Info, "Connected to cloudalld (protocol 1.0)");
        app.push_event(EventKind::Synced, "Documents: 12 files synced");
        app.push_event(EventKind::Info, "Projects: uploading 5 files");
        app.push_event(EventKind::Conflict, "Conflict detected: Documents/notes.md");
        app.push_event(EventKind::Info, "Media Backup: 1 file pending");
        app
    }

    fn clock(&self) -> String {
        let secs = self.started.elapsed().as_secs();
        format!("{:02}:{:02}", secs / 60, secs % 60)
    }

    fn push_event(&mut self, kind: EventKind, text: impl Into<String>) {
        let time = self.clock();
        self.events.push_front(ActivityEvent {
            time,
            kind,
            text: text.into(),
        });
        while self.events.len() > 200 {
            self.events.pop_back();
        }
    }

    fn tick(&mut self, ctx: &egui::Context) {
        if !self.simulate {
            self.last_tick = Instant::now();
            return;
        }
        let now = Instant::now();
        let dt = now.duration_since(self.last_tick).as_secs_f32().min(0.2);
        self.last_tick = now;
        self.tick_count = self.tick_count.wrapping_add(1);
        let phase = self.tick_count as f32 * 0.06;

        let mut completed: Vec<usize> = Vec::new();
        for (i, pair) in self.pairs.iter_mut().enumerate() {
            if pair.state == PairState::Syncing {
                let wave = (phase + i as f32).sin() * 0.5 + 0.5;
                pair.progress += dt * (0.10 + 0.16 * wave);
                pair.up_bps =
                    (pair.up_bps as f32 * 0.7 + (420_000.0 + 260_000.0 * wave) * 0.3) as u64;
                pair.down_bps = (pair.down_bps as f32 * 0.7
                    + (80_000.0 + 60_000.0 * (1.0 - wave)) * 0.3)
                    as u64;
                if pair.progress >= 1.0 {
                    completed.push(i);
                }
            }
        }

        for i in completed {
            let name = self.pairs[i].name;
            let pair = &mut self.pairs[i];
            pair.progress = 0.0;
            pair.state = PairState::Synced;
            pair.pending = 0;
            pair.up_bps = 0;
            pair.down_bps = 0;
            self.push_event(EventKind::Synced, format!("{name}: sync completed"));
        }

        if self.tick_count % 45 == 0 && !self.pairs.is_empty() {
            let idx = (self.tick_count / 45) as usize % self.pairs.len();
            if self.pairs[idx].state == PairState::Synced {
                let name = self.pairs[idx].name;
                let pair = &mut self.pairs[idx];
                pair.state = PairState::Syncing;
                pair.progress = 0.05;
                pair.pending = 2 + (self.tick_count as u32 % 6);
                self.push_event(EventKind::Info, format!("{name}: started sync"));
            }
        }

        ctx.request_repaint_after(Duration::from_millis(100));
    }

    fn top_bar(&mut self, ui: &mut Ui) {
        egui::Panel::top("cloudall_top").show(ui, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("CloudAll")
                        .size(23.0)
                        .strong()
                        .color(Color32::WHITE),
                );
                ui.label(RichText::new("local sync dashboard").color(MUTED));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if self.simulate {
                        if ui.button("Pause demo").clicked() {
                            self.simulate = false;
                        }
                    } else if ui.button("Resume demo").clicked() {
                        self.simulate = true;
                    }
                    ui.label(RichText::new("Connected").color(GREEN).strong());
                    ui.label(RichText::new("●").color(GREEN).size(18.0));
                });
            });
            ui.label(
                RichText::new("Demo mode - simulated daemon data; IPC wiring is next.")
                    .small()
                    .color(MUTED),
            );
            ui.add_space(4.0);
        });
    }

    fn nav_panel(&mut self, ui: &mut Ui) {
        egui::Panel::left("cloudall_nav")
            .resizable(false)
            .exact_size(200.0)
            .show(ui, |ui| {
                ui.add_space(12.0);
                ui.label(RichText::new("WORKSPACE").small().strong().color(MUTED));
                ui.add_space(6.0);

                let open_conflicts = self.conflicts.len();
                let tabs = [
                    (Tab::Overview, "Overview".to_string()),
                    (Tab::Pairs, format!("Folder pairs ({})", self.pairs.len())),
                    (Tab::Conflicts, format!("Conflicts ({open_conflicts})")),
                    (Tab::Activity, "Activity".to_string()),
                    (Tab::Settings, "Settings".to_string()),
                ];
                for (tab, label) in tabs {
                    if ui.selectable_label(self.tab == tab, label).clicked() {
                        self.tab = tab;
                    }
                    ui.add_space(2.0);
                }

                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.add_space(10.0);
                    ui.label(RichText::new("cloudall-gui 0.1.0").small().color(MUTED));
                    ui.label(RichText::new("egui / eframe demo").small().color(MUTED));
                });
            });
    }

    fn overview_ui(&mut self, ui: &mut Ui) {
        ui.add_space(6.0);
        ui.label(RichText::new("Overview").size(20.0).strong());
        ui.label(RichText::new("Live snapshot of your sync pairs.").color(MUTED));
        ui.add_space(10.0);

        let active = self
            .pairs
            .iter()
            .filter(|p| p.state == PairState::Syncing)
            .count();
        let pending: u32 = self.pairs.iter().map(|p| p.pending).sum();
        let up: u64 = self.pairs.iter().map(|p| p.up_bps).sum();
        let down: u64 = self.pairs.iter().map(|p| p.down_bps).sum();
        let conflicts = self.conflicts.len();

        ui.horizontal_wrapped(|ui| {
            stat_card(
                ui,
                "Folder pairs",
                format!("{active} syncing / {}", self.pairs.len()),
                ACCENT,
            );
            stat_card(ui, "Pending operations", pending.to_string(), AMBER);
            stat_card(
                ui,
                "Open conflicts",
                conflicts.to_string(),
                if conflicts == 0 { GREEN } else { RED },
            );
            stat_card(
                ui,
                "Throughput",
                format!("up {} / down {}", fmt_rate(up), fmt_rate(down)),
                GREEN,
            );
        });

        ui.add_space(12.0);
        ui.label(RichText::new("Folder pairs").size(16.0).strong());
        ui.add_space(4.0);
        egui::ScrollArea::vertical()
            .id_salt("overview_pairs")
            .max_height(280.0)
            .show(ui, |ui| {
                for idx in 0..self.pairs.len() {
                    self.pair_card(ui, idx);
                    ui.add_space(6.0);
                }
            });

        ui.add_space(10.0);
        ui.label(RichText::new("Recent activity").size(16.0).strong());
        ui.add_space(2.0);
        for ev in self.events.iter().take(5) {
            activity_row(ui, ev);
        }
    }

    fn pairs_ui(&mut self, ui: &mut Ui) {
        ui.add_space(6.0);
        ui.label(RichText::new("Folder pairs").size(20.0).strong());
        ui.label(
            RichText::new("Each pair maps a local folder to a remote root with its own sync mode.")
                .color(MUTED),
        );
        ui.add_space(10.0);
        egui::ScrollArea::vertical()
            .id_salt("pairs_scroll")
            .show(ui, |ui| {
                for idx in 0..self.pairs.len() {
                    self.pair_card(ui, idx);
                    ui.add_space(6.0);
                }
            });
    }

    fn pair_card(&mut self, ui: &mut Ui, idx: usize) {
        let mut toggle = false;
        let mut review = false;
        {
            let pair = &self.pairs[idx];
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new("●").color(pair.state.color()).size(16.0));
                    ui.label(RichText::new(pair.name).strong().size(16.0));
                    ui.label(
                        RichText::new(provider_label(pair.provider))
                            .small()
                            .color(MUTED),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(pair.state.label())
                                .color(pair.state.color())
                                .strong(),
                        );
                    });
                });
                ui.label(
                    RichText::new(format!("{}  ->  {}", pair.local, pair.remote))
                        .monospace()
                        .small()
                        .color(MUTED),
                );
                if pair.state == PairState::Syncing {
                    ui.add(
                        egui::ProgressBar::new(pair.progress)
                            .fill(ACCENT)
                            .show_percentage(),
                    );
                }
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(mode_label(pair.mode)).small());
                    ui.separator();
                    ui.label(RichText::new(format!("pending: {}", pair.pending)).small());
                    if pair.conflicts > 0 {
                        ui.separator();
                        ui.label(
                            RichText::new(format!("conflicts: {}", pair.conflicts))
                                .small()
                                .strong()
                                .color(AMBER),
                        );
                    }
                    if pair.up_bps > 0 {
                        ui.separator();
                        ui.label(RichText::new(format!("up {}", fmt_rate(pair.up_bps))).small());
                    }
                    if pair.down_bps > 0 {
                        ui.separator();
                        ui.label(
                            RichText::new(format!("down {}", fmt_rate(pair.down_bps))).small(),
                        );
                    }
                });
                ui.horizontal(|ui| {
                    let pause_label = if pair.state == PairState::Paused {
                        "Resume"
                    } else {
                        "Pause"
                    };
                    if ui.button(pause_label).clicked() {
                        toggle = true;
                    }
                    if pair.conflicts > 0 && ui.button("Review conflicts").clicked() {
                        review = true;
                    }
                });
            });
        }
        if toggle {
            self.toggle_pair(idx);
        }
        if review {
            self.tab = Tab::Conflicts;
        }
    }

    fn toggle_pair(&mut self, idx: usize) {
        let text = {
            let pair = &mut self.pairs[idx];
            if pair.state == PairState::Paused {
                pair.state = if pair.pending > 0 {
                    PairState::Syncing
                } else {
                    PairState::Synced
                };
                format!("{}: resumed", pair.name)
            } else {
                pair.state = PairState::Paused;
                pair.up_bps = 0;
                pair.down_bps = 0;
                format!("{}: paused", pair.name)
            }
        };
        self.push_event(EventKind::Info, text);
    }

    fn conflicts_ui(&mut self, ui: &mut Ui) {
        ui.add_space(6.0);
        ui.label(RichText::new("Conflict Center").size(20.0).strong());
        ui.label(
            RichText::new(
                "Both sides changed since the last sync. Nothing is deleted until you choose.",
            )
            .color(MUTED),
        );
        ui.add_space(10.0);

        if self.conflicts.is_empty() {
            ui.label(RichText::new("No open conflicts.").color(GREEN).strong());
            return;
        }

        let mut action: Option<(usize, &'static str)> = None;
        egui::ScrollArea::vertical()
            .id_salt("conflicts_scroll")
            .show(ui, |ui| {
                for (i, c) in self.conflicts.iter().enumerate() {
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("!").color(AMBER).size(18.0).strong());
                            ui.label(RichText::new(c.path).strong());
                            ui.label(RichText::new(format!("({})", c.kind)).small().color(MUTED));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(RichText::new(c.pair).small().color(MUTED));
                                },
                            );
                        });
                        ui.label(RichText::new(c.local).small());
                        ui.label(RichText::new(c.remote).small());
                        ui.add_space(2.0);
                        ui.horizontal(|ui| {
                            if ui.button("Keep local").clicked() {
                                action = Some((i, "keep local"));
                            }
                            if ui.button("Keep remote").clicked() {
                                action = Some((i, "keep remote"));
                            }
                            if ui.button("Keep both").clicked() {
                                action = Some((i, "keep both"));
                            }
                            if ui.button("Dismiss").clicked() {
                                action = Some((i, "dismissed"));
                            }
                        });
                    });
                    ui.add_space(6.0);
                }
            });

        if let Some((i, label)) = action {
            self.resolve_conflict(i, label);
        }
    }

    fn resolve_conflict(&mut self, idx: usize, action: &'static str) {
        let conflict = self.conflicts.remove(idx);
        if let Some(pair) = self.pairs.iter_mut().find(|p| p.name == conflict.pair) {
            pair.conflicts = pair.conflicts.saturating_sub(1);
        }
        self.push_event(
            EventKind::Info,
            format!("{}: conflict resolved ({})", conflict.path, action),
        );
    }

    fn activity_ui(&mut self, ui: &mut Ui) {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Activity").size(20.0).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Clear").clicked() {
                    self.events.clear();
                }
            });
        });
        ui.label(RichText::new("Push events from cloudalld (demo data).").color(MUTED));
        ui.add_space(10.0);
        egui::ScrollArea::vertical()
            .id_salt("activity_scroll")
            .show(ui, |ui| {
                for ev in &self.events {
                    activity_row(ui, ev);
                }
            });
    }

    fn settings_ui(&mut self, ui: &mut Ui) {
        ui.add_space(6.0);
        ui.label(RichText::new("Settings").size(20.0).strong());
        ui.label(RichText::new("Demo controls - values are not persisted yet.").color(MUTED));
        ui.add_space(10.0);

        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.checkbox(&mut self.simulate, "Simulate daemon activity");
            ui.checkbox(
                &mut self.pause_on_metered,
                "Pause background sync on metered networks",
            );
        });

        ui.add_space(8.0);
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(
                egui::Slider::new(&mut self.upload_limit, 0..=4096)
                    .text("Upload limit (KiB/s, 0 = unlimited)"),
            );
            ui.add(
                egui::Slider::new(&mut self.download_limit, 0..=4096)
                    .text("Download limit (KiB/s, 0 = unlimited)"),
            );
        });

        ui.add_space(8.0);
        ui.label(
            RichText::new(
                "Next: wire the IPC client (initialize, status.get, push events) and the tray icon.",
            )
            .small()
            .color(MUTED),
        );
    }
}

impl eframe::App for CloudAllApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.tick(&ctx);
        self.top_bar(ui);
        self.nav_panel(ui);
        egui::CentralPanel::default().show(ui, |ui| match self.tab {
            Tab::Overview => self.overview_ui(ui),
            Tab::Pairs => self.pairs_ui(ui),
            Tab::Conflicts => self.conflicts_ui(ui),
            Tab::Activity => self.activity_ui(ui),
            Tab::Settings => self.settings_ui(ui),
        });
    }
}

fn configure_style(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG;
    visuals.window_fill = PANEL_BG;
    visuals.extreme_bg_color = Color32::from_rgb(12, 14, 19);
    visuals.faint_bg_color = CARD_BG;
    visuals.widgets.noninteractive.bg_fill = CARD_BG;
    visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, BORDER);
    visuals.selection.bg_fill = Color32::from_rgb(37, 99, 235);
    ctx.set_theme(egui::ThemePreference::Dark);
    ctx.set_visuals(visuals);

    ctx.style_mut_of(egui::Theme::Dark, |style| {
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(10.0, 5.0);
        style.text_styles.insert(
            egui::TextStyle::Body,
            egui::FontId::new(15.0, egui::FontFamily::Proportional),
        );
        style.text_styles.insert(
            egui::TextStyle::Button,
            egui::FontId::new(14.0, egui::FontFamily::Proportional),
        );
        style.text_styles.insert(
            egui::TextStyle::Small,
            egui::FontId::new(12.0, egui::FontFamily::Proportional),
        );
        style.text_styles.insert(
            egui::TextStyle::Heading,
            egui::FontId::new(22.0, egui::FontFamily::Proportional),
        );
    });
}

fn stat_card(ui: &mut Ui, label: &str, value: String, color: Color32) {
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_min_width(170.0);
        ui.label(RichText::new(label).small().color(MUTED));
        ui.label(RichText::new(value).size(18.0).strong().color(color));
    });
}

fn activity_row(ui: &mut Ui, ev: &ActivityEvent) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(&ev.time).monospace().small().color(MUTED));
        ui.label(
            RichText::new(ev.kind.label())
                .small()
                .strong()
                .color(ev.kind.color()),
        );
        ui.label(RichText::new(&ev.text).small());
    });
}

fn provider_label(kind: ProviderKind) -> &'static str {
    match kind {
        ProviderKind::Gdrive => "Google Drive",
        ProviderKind::Onedrive => "OneDrive / M365",
        ProviderKind::S3 => "S3-compatible",
        ProviderKind::Sftp => "SFTP",
        ProviderKind::Smb => "SMB / Samba",
        ProviderKind::Webdav => "WebDAV",
        ProviderKind::Ftp => "FTP / FTPS",
    }
}

fn mode_label(mode: SyncMode) -> &'static str {
    match mode {
        SyncMode::Bidirectional => "Bidirectional",
        SyncMode::MirrorUpload => "Mirror upload",
        SyncMode::MirrorDownload => "Mirror download",
        SyncMode::OneWayArchive => "One-way archive",
    }
}

fn fmt_rate(bps: u64) -> String {
    if bps >= 1_048_576 {
        format!("{:.1} MiB/s", bps as f64 / 1_048_576.0)
    } else if bps >= 1024 {
        format!("{:.1} KiB/s", bps as f64 / 1024.0)
    } else {
        format!("{bps} B/s")
    }
}
