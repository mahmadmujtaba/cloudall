use eframe::egui::{self, Align2, Color32, FontId, RichText, Sense, Stroke, Ui};

use crate::fonts;
use crate::settings;
use crate::theme::{self, palette, THEMES, ZOOM_LEVELS};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Nav {
    Overview,
    FileManager,
    SyncJobs,
    Transfers,
    Activity,
    SharedLinks,
    Snapshots,
    Settings,
}

#[derive(Clone, Copy)]
enum Service {
    GoogleDrive,
    OneDrive,
    ICloud,
}

impl Service {
    fn label(self) -> &'static str {
        match self {
            Service::GoogleDrive => "Google Drive",
            Service::OneDrive => "OneDrive",
            Service::ICloud => "iCloud Drive",
        }
    }

    fn email(self) -> &'static str {
        match self {
            Service::GoogleDrive => "user@gmail.com",
            Service::OneDrive => "user@outlook.com",
            Service::ICloud => "user@icloud.com",
        }
    }

    fn letter(self) -> &'static str {
        match self {
            Service::GoogleDrive => "G",
            Service::OneDrive => "O",
            Service::ICloud => "i",
        }
    }

    fn color(self) -> Color32 {
        match self {
            Service::GoogleDrive => palette().amber,
            Service::OneDrive => palette().accent,
            Service::ICloud => palette().muted,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FileType {
    Xlsx,
    Txt,
    Md,
    Jpg,
    Pptx,
    Pdf,
    Psd,
}

impl FileType {
    fn letter(self) -> &'static str {
        match self {
            FileType::Xlsx => "X",
            FileType::Txt => "T",
            FileType::Md => "M",
            FileType::Jpg => "J",
            FileType::Pptx => "P",
            FileType::Pdf => "P",
            FileType::Psd => "D",
        }
    }

    fn color(self) -> Color32 {
        match self {
            FileType::Xlsx => palette().green,
            FileType::Txt | FileType::Md => palette().muted,
            FileType::Jpg => palette().accent,
            FileType::Pptx => palette().amber,
            FileType::Pdf => palette().red,
            FileType::Psd => palette().purple,
        }
    }
}

struct FileEntry {
    name: &'static str,
    size: &'static str,
    kind: &'static str,
    modified: &'static str,
    file_type: FileType,
    is_dir: bool,
    selected: bool,
}

#[derive(Clone, Copy)]
enum Endpoint {
    Local,
    Service(Service),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TransferStatus {
    Transferring,
    Queued,
}

#[derive(Clone, Copy)]
enum ThemeColor {
    Accent,
    Green,
    Purple,
}

impl ThemeColor {
    fn resolve(self) -> Color32 {
        match self {
            ThemeColor::Accent => palette().accent,
            ThemeColor::Green => palette().green,
            ThemeColor::Purple => palette().purple,
        }
    }
}

struct Transfer {
    name: &'static str,
    from: Endpoint,
    to: Endpoint,
    progress: f32,
    speed: &'static str,
    eta: &'static str,
    color: ThemeColor,
    file_type: FileType,
    status: TransferStatus,
}

struct SyncJob {
    name: &'static str,
    source: &'static str,
    service: Service,
    schedule: &'static str,
    last_run: &'static str,
    active: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ActivityKind {
    Success,
    Info,
    Warning,
}

impl ActivityKind {
    fn icon(self) -> &'static str {
        match self {
            ActivityKind::Success => "v",
            ActivityKind::Info => "i",
            ActivityKind::Warning => "!",
        }
    }

    fn color(self) -> Color32 {
        match self {
            ActivityKind::Success => palette().green,
            ActivityKind::Info => palette().accent,
            ActivityKind::Warning => palette().amber,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ActivityFilter {
    All,
    Success,
    Info,
    Warning,
}

impl ActivityFilter {
    fn matches(self, kind: ActivityKind) -> bool {
        match self {
            ActivityFilter::All => true,
            ActivityFilter::Success => kind == ActivityKind::Success,
            ActivityFilter::Info => kind == ActivityKind::Info,
            ActivityFilter::Warning => kind == ActivityKind::Warning,
        }
    }
}

struct Activity {
    kind: ActivityKind,
    text: &'static str,
    time: &'static str,
}

struct SharedLink {
    file: &'static str,
    file_type: FileType,
    url: &'static str,
    shared_with: &'static str,
    permission: &'static str,
    expires: &'static str,
    active: bool,
}

struct SnapshotEntry {
    name: &'static str,
    created: &'static str,
    size: &'static str,
    files: &'static str,
    kind: &'static str,
}

pub struct CloudAllApp {
    nav: Nav,
    theme_idx: usize,
    dark_mode: bool,
    zoom_percent: u32,
    system_fonts: Vec<String>,
    selected_font: String,
    font_filter: String,
    search_query: String,
    preview_tab: usize,
    left_files: Vec<FileEntry>,
    right_files: Vec<FileEntry>,
    transfers: Vec<Transfer>,
    sync_jobs: Vec<SyncJob>,
    activities: Vec<Activity>,
    shared_links: Vec<SharedLink>,
    snapshots: Vec<SnapshotEntry>,
    activity_filter: ActivityFilter,
    activity_query: String,
    upload_limit: u32,
    download_limit: u32,
    pause_on_metered: bool,
}

impl CloudAllApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let ctx = &cc.egui_ctx;
        let saved = settings::load().unwrap_or_default();

        let dark_mode = match std::env::var("CLOUDALL_GUI_LIGHT").ok().as_deref() {
            Some("1") => false,
            Some("0") => true,
            _ => saved.dark_mode,
        };
        let theme_idx = std::env::var("CLOUDALL_GUI_THEME")
            .ok()
            .and_then(|name| {
                THEMES
                    .iter()
                    .position(|theme_def| theme_def.name.eq_ignore_ascii_case(&name))
            })
            .unwrap_or(saved.theme_idx)
            .min(THEMES.len() - 1);
        let zoom_percent = if ZOOM_LEVELS.contains(&saved.zoom_percent) {
            saved.zoom_percent
        } else {
            100
        };
        let upload_limit = saved.upload_limit;
        let download_limit = saved.download_limit;
        let pause_on_metered = saved.pause_on_metered;

        fonts::install_system_font_provider(ctx);
        theme::configure_base_style(ctx);
        theme::apply_palette(ctx, theme::theme_palette(theme_idx, dark_mode));

        let system_fonts = fonts::list_system_fonts();
        let saved_font_valid = !saved.selected_font.is_empty()
            && system_fonts
                .iter()
                .any(|name| name.eq_ignore_ascii_case(&saved.selected_font));
        let selected_font = if saved_font_valid {
            saved.selected_font.clone()
        } else {
            fonts::detect_system_ui_font(&system_fonts).unwrap_or_default()
        };
        if !selected_font.is_empty() {
            fonts::apply_font(ctx, &selected_font);
        }
        ctx.set_zoom_factor(zoom_percent as f32 / 100.0);

        let nav = match std::env::var("CLOUDALL_GUI_START").ok().as_deref() {
            Some("settings") => Nav::Settings,
            Some("overview") => Nav::Overview,
            Some("syncjobs") | Some("sync-jobs") => Nav::SyncJobs,
            Some("transfers") => Nav::Transfers,
            Some("activity") => Nav::Activity,
            Some("sharedlinks") | Some("shared-links") => Nav::SharedLinks,
            Some("snapshots") => Nav::Snapshots,
            _ => Nav::FileManager,
        };

        Self {
            nav,
            theme_idx,
            dark_mode,
            zoom_percent,
            system_fonts,
            selected_font,
            font_filter: String::new(),
            search_query: String::new(),
            preview_tab: 0,
            left_files: vec![
                file(
                    "Projects",
                    "-",
                    "File folder",
                    "12/12/2026 10:24 AM",
                    FileType::Xlsx,
                    true,
                    false,
                ),
                file(
                    "Photos",
                    "-",
                    "File folder",
                    "12/10/2026 08:15 PM",
                    FileType::Xlsx,
                    true,
                    false,
                ),
                file(
                    "Work",
                    "-",
                    "File folder",
                    "12/09/2026 11:20 AM",
                    FileType::Xlsx,
                    true,
                    false,
                ),
                file(
                    "Downloads",
                    "-",
                    "File folder",
                    "12/08/2026 07:45 PM",
                    FileType::Xlsx,
                    true,
                    false,
                ),
                file(
                    "Project Plan.xlsx",
                    "412 KB",
                    "XLSX File",
                    "12/12/2026 09:40 AM",
                    FileType::Xlsx,
                    false,
                    true,
                ),
                file(
                    "Budget.xlsx",
                    "256 KB",
                    "XLSX File",
                    "12/11/2026 06:12 PM",
                    FileType::Xlsx,
                    false,
                    false,
                ),
                file(
                    "Notes.txt",
                    "12 KB",
                    "Text Document",
                    "12/10/2026 01:37 PM",
                    FileType::Txt,
                    false,
                    false,
                ),
                file(
                    "Readme.md",
                    "8 KB",
                    "MD File",
                    "12/09/2026 05:20 PM",
                    FileType::Md,
                    false,
                    false,
                ),
                file(
                    "Presentation.pptx",
                    "3.1 MB",
                    "PPTX File",
                    "12/08/2026 04:18 PM",
                    FileType::Pptx,
                    false,
                    false,
                ),
            ],
            right_files: vec![
                file(
                    "Projects",
                    "-",
                    "Folder",
                    "Today, 09:55 AM",
                    FileType::Xlsx,
                    true,
                    false,
                ),
                file(
                    "Photos",
                    "-",
                    "Folder",
                    "Yesterday, 05:20 PM",
                    FileType::Xlsx,
                    true,
                    false,
                ),
                file(
                    "Work",
                    "-",
                    "Folder",
                    "Dec 10, 2026",
                    FileType::Xlsx,
                    true,
                    false,
                ),
                file(
                    "Project Plan.xlsx",
                    "412 KB",
                    "XLSX File",
                    "Today, 09:40 AM",
                    FileType::Xlsx,
                    false,
                    true,
                ),
                file(
                    "Family Photo.jpg",
                    "2.8 MB",
                    "JPG File",
                    "Yesterday, 06:10 PM",
                    FileType::Jpg,
                    false,
                    false,
                ),
                file(
                    "Design Mockup.psd",
                    "12.5 MB",
                    "PSD File",
                    "Dec 09, 2026",
                    FileType::Psd,
                    false,
                    false,
                ),
                file(
                    "Notes.txt",
                    "12 KB",
                    "Text Document",
                    "Dec 09, 2026",
                    FileType::Txt,
                    false,
                    false,
                ),
                file(
                    "Invoice_2026.pdf",
                    "245 KB",
                    "PDF File",
                    "Dec 08, 2026",
                    FileType::Pdf,
                    false,
                    false,
                ),
            ],
            transfers: vec![
                Transfer {
                    name: "Landscape Wallpaper.jpg",
                    from: Endpoint::Service(Service::GoogleDrive),
                    to: Endpoint::Service(Service::OneDrive),
                    progress: 0.78,
                    speed: "16.4 MB/s",
                    eta: "00:00:08",
                    color: ThemeColor::Accent,
                    file_type: FileType::Jpg,
                    status: TransferStatus::Transferring,
                },
                Transfer {
                    name: "Family Video.mp4",
                    from: Endpoint::Service(Service::OneDrive),
                    to: Endpoint::Service(Service::ICloud),
                    progress: 0.65,
                    speed: "12.1 MB/s",
                    eta: "00:00:14",
                    color: ThemeColor::Green,
                    file_type: FileType::Pptx,
                    status: TransferStatus::Transferring,
                },
                Transfer {
                    name: "Invoice_2026.pdf",
                    from: Endpoint::Local,
                    to: Endpoint::Service(Service::GoogleDrive),
                    progress: 0.0,
                    speed: "-",
                    eta: "-",
                    color: ThemeColor::Purple,
                    file_type: FileType::Pdf,
                    status: TransferStatus::Queued,
                },
            ],
            sync_jobs: vec![
                SyncJob {
                    name: "Projects Backup",
                    source: "D:\\Work\\Projects",
                    service: Service::GoogleDrive,
                    schedule: "Hourly",
                    last_run: "Today, 10:24 AM",
                    active: true,
                },
                SyncJob {
                    name: "Photos Sync",
                    source: "D:\\Pictures",
                    service: Service::OneDrive,
                    schedule: "6 Hours",
                    last_run: "Today, 08:15 AM",
                    active: true,
                },
                SyncJob {
                    name: "Documents to iCloud",
                    source: "D:\\Docs",
                    service: Service::ICloud,
                    schedule: "Daily",
                    last_run: "Today, 03:00 AM",
                    active: true,
                },
                SyncJob {
                    name: "Desktop Sync",
                    source: "C:\\Users\\User\\Desktop",
                    service: Service::OneDrive,
                    schedule: "On Change",
                    last_run: "Today, 09:52 AM",
                    active: true,
                },
                SyncJob {
                    name: "Website Assets",
                    source: "D:\\Web",
                    service: Service::GoogleDrive,
                    schedule: "Daily",
                    last_run: "Yesterday, 11:00 PM",
                    active: false,
                },
            ],
            activities: vec![
                Activity {
                    kind: ActivityKind::Success,
                    text: "Project Plan.xlsx uploaded to Google Drive",
                    time: "Today, 10:24 AM",
                },
                Activity {
                    kind: ActivityKind::Info,
                    text: "Design Mockup.psd downloaded from OneDrive",
                    time: "Today, 09:50 AM",
                },
                Activity {
                    kind: ActivityKind::Success,
                    text: "Family Photo.jpg synced with iCloud Drive",
                    time: "Yesterday, 08:20 PM",
                },
                Activity {
                    kind: ActivityKind::Warning,
                    text: "Some files skipped (unsupported type)",
                    time: "Yesterday, 07:12 PM",
                },
                Activity {
                    kind: ActivityKind::Info,
                    text: "Sync job 'Projects Backup' started",
                    time: "Today, 10:00 AM",
                },
                Activity {
                    kind: ActivityKind::Success,
                    text: "3 files moved from Local to Google Drive",
                    time: "Today, 09:41 AM",
                },
                Activity {
                    kind: ActivityKind::Info,
                    text: "Snapshot 'Daily snapshot' created",
                    time: "Today, 03:00 AM",
                },
                Activity {
                    kind: ActivityKind::Warning,
                    text: "iCloud Drive quota at 82%",
                    time: "Yesterday, 06:00 PM",
                },
                Activity {
                    kind: ActivityKind::Success,
                    text: "Transfer queue drained",
                    time: "Yesterday, 04:30 PM",
                },
                Activity {
                    kind: ActivityKind::Info,
                    text: "OAuth token refreshed for OneDrive",
                    time: "Yesterday, 02:15 PM",
                },
                Activity {
                    kind: ActivityKind::Info,
                    text: "Shared link created: Design Mockup.psd",
                    time: "Dec 11, 2026 06:42 PM",
                },
            ],
            shared_links: vec![
                SharedLink {
                    file: "Project Plan.xlsx",
                    file_type: FileType::Xlsx,
                    url: "https://cloudall.link/s/8f3a2c",
                    shared_with: "Team (3 people)",
                    permission: "View",
                    expires: "Never",
                    active: true,
                },
                SharedLink {
                    file: "Family Photo.jpg",
                    file_type: FileType::Jpg,
                    url: "https://cloudall.link/s/1b7d9e",
                    shared_with: "Family",
                    permission: "View",
                    expires: "Dec 31, 2026",
                    active: true,
                },
                SharedLink {
                    file: "Design Mockup.psd",
                    file_type: FileType::Psd,
                    url: "https://cloudall.link/s/c42a10",
                    shared_with: "Client (1 person)",
                    permission: "Edit",
                    expires: "Jan 15, 2027",
                    active: true,
                },
                SharedLink {
                    file: "Budget.xlsx",
                    file_type: FileType::Xlsx,
                    url: "https://cloudall.link/s/77ab21",
                    shared_with: "Finance team",
                    permission: "View",
                    expires: "Never",
                    active: true,
                },
                SharedLink {
                    file: "Invoice_2026.pdf",
                    file_type: FileType::Pdf,
                    url: "https://cloudall.link/s/9e0f55",
                    shared_with: "Link expired",
                    permission: "View",
                    expires: "Expired",
                    active: false,
                },
            ],
            snapshots: vec![
                SnapshotEntry {
                    name: "Before cleanup",
                    created: "Dec 12, 2026 10:15 AM",
                    size: "2.4 GB",
                    files: "18,204 files",
                    kind: "Manual",
                },
                SnapshotEntry {
                    name: "Daily snapshot",
                    created: "Dec 12, 2026 03:00 AM",
                    size: "2.3 GB",
                    files: "18,190 files",
                    kind: "Automatic",
                },
                SnapshotEntry {
                    name: "After project sync",
                    created: "Dec 11, 2026 06:40 PM",
                    size: "2.3 GB",
                    files: "18,150 files",
                    kind: "Manual",
                },
                SnapshotEntry {
                    name: "Daily snapshot",
                    created: "Dec 11, 2026 03:00 AM",
                    size: "2.2 GB",
                    files: "18,002 files",
                    kind: "Automatic",
                },
                SnapshotEntry {
                    name: "Weekly snapshot",
                    created: "Dec 08, 2026 03:00 AM",
                    size: "2.1 GB",
                    files: "17,800 files",
                    kind: "Automatic",
                },
                SnapshotEntry {
                    name: "Initial backup",
                    created: "Dec 01, 2026 12:00 AM",
                    size: "1.9 GB",
                    files: "16,940 files",
                    kind: "Manual",
                },
            ],
            activity_filter: ActivityFilter::All,
            activity_query: String::new(),
            upload_limit,
            download_limit,
            pause_on_metered,
        }
    }

    fn top_bar(&mut self, ui: &mut Ui) {
        egui::Panel::top("top_bar")
            .exact_size(52.0)
            .frame(
                egui::Frame::new()
                    .fill(palette().top_bg)
                    .stroke(Stroke::new(1.0, palette().border))
                    .inner_margin(egui::Margin::symmetric(14, 8)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    badge(ui, "C", palette().accent, palette().white, 26.0);
                    ui.label(
                        RichText::new("CloudAll")
                            .size(17.0)
                            .strong()
                            .color(palette().text),
                    );
                    ui.add_space(18.0);
                    let search_w = (ui.available_width() - 16.0).max(260.0);
                    ui.add_sized(
                        egui::vec2(search_w, 30.0),
                        egui::TextEdit::singleline(&mut self.search_query)
                            .hint_text("Search files, folders, or use commands... (Ctrl+K)"),
                    );
                });
            });
    }

    fn sidebar(&mut self, ui: &mut Ui) {
        egui::Panel::left("sidebar")
            .resizable(false)
            .exact_size(200.0)
            .frame(
                egui::Frame::new()
                    .fill(palette().sidebar_bg)
                    .stroke(Stroke::new(1.0, palette().border))
                    .inner_margin(egui::Margin::symmetric(10, 8)),
            )
            .show(ui, |ui| {
                ui.add_space(2.0);
                let items = [
                    (Nav::Overview, "OV", "Overview"),
                    (Nav::FileManager, "FM", "File Manager"),
                    (Nav::SyncJobs, "SJ", "Sync Jobs"),
                    (Nav::Transfers, "TR", "Transfers"),
                    (Nav::Activity, "AC", "Activity"),
                    (Nav::SharedLinks, "SL", "Shared Links"),
                    (Nav::Snapshots, "SN", "Snapshots"),
                    (Nav::Settings, "ST", "Settings"),
                ];
                for (nav, icon, label) in items {
                    if nav_item(ui, self.nav == nav, icon, label) {
                        self.nav = nav;
                    }
                    ui.add_space(1.0);
                }

                ui.add_space(10.0);
                ui.separator();
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Accounts")
                            .size(10.5)
                            .strong()
                            .color(palette().muted),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("+").clicked() {}
                    });
                });
                ui.add_space(2.0);
                for service in [Service::GoogleDrive, Service::OneDrive, Service::ICloud] {
                    account_row(ui, service);
                    ui.add_space(4.0);
                }

                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        badge(ui, "i", palette().card_bg, palette().muted, 16.0);
                        ui.label(RichText::new("About").size(11.5).color(palette().text));
                    });
                });
            });
    }

    fn status_bar(&mut self, ui: &mut Ui) {
        egui::Panel::bottom("status_bar")
            .exact_size(26.0)
            .frame(
                egui::Frame::new()
                    .fill(palette().top_bg)
                    .stroke(Stroke::new(1.0, palette().border))
                    .inner_margin(egui::Margin::symmetric(12, 4)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("●").size(9.0).color(palette().green));
                    ui.label(RichText::new("Ready").size(10.5).color(palette().text));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new("cloudall-gui 0.1.0")
                                .size(9.5)
                                .color(palette().muted),
                        );
                    });
                });
            });
    }

    fn file_manager_ui(&mut self, ui: &mut Ui) {
        self.toolbar(ui);
        ui.add_space(6.0);

        let queue_h = 164.0;
        let top_h = (ui.available_height() - queue_h - 8.0).max(260.0);
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), top_h),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                let gap = 8.0;
                let preview_w = 232.0;
                let arrows_w = 40.0;
                let total = ui.available_width();
                let pane_w = ((total - preview_w - arrows_w - gap * 3.0) / 2.0).max(200.0);
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    self.file_pane(ui, pane_w, true);
                    self.transfer_arrows(ui, arrows_w);
                    self.file_pane(ui, pane_w, false);
                    self.preview_pane(ui, preview_w);
                });
            },
        );

        ui.add_space(8.0);
        self.transfer_queue_panel(ui, queue_h);
    }

    fn toolbar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            for sym in ["←", "→", "↑"] {
                if tool_button(ui, sym).clicked() {}
            }
            ui.add_space(4.0);
            tool_button(ui, "List").clicked();
            tool_button(ui, "Grid").clicked();
            ui.add_space(4.0);
            for label in [
                "New", "Upload", "Download", "Share", "Copy", "Move", "Delete", "...",
            ] {
                if tool_button(ui, label).clicked() {}
            }
        });
    }

    fn file_pane(&mut self, ui: &mut Ui, width: f32, is_left: bool) {
        let files = if is_left {
            &mut self.left_files
        } else {
            &mut self.right_files
        };
        let height = ui.available_height();
        let title = if is_left { "This PC" } else { "Google Drive" };
        let path = if is_left {
            "C:\\Users\\User\\Documents"
        } else {
            "My Drive"
        };
        let service = if is_left {
            None
        } else {
            Some(Service::GoogleDrive)
        };
        let name_w = ((width - 20.0) - 305.0).max(90.0);

        egui::Frame::new()
            .fill(palette().panel_bg)
            .stroke(Stroke::new(1.0, palette().border))
            .corner_radius(12)
            .inner_margin(egui::Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.set_width((width - 20.0).max(120.0));
                    ui.set_min_height((height - 16.0).max(160.0));

                    ui.horizontal(|ui| {
                        if let Some(s) = service {
                            service_badge(ui, s, 22.0);
                        } else {
                            badge(ui, "PC", palette().accent, palette().white, 22.0);
                        }
                        ui.label(
                            RichText::new(title)
                                .size(13.5)
                                .strong()
                                .color(palette().text),
                        );
                        ui.label(RichText::new("v").size(10.0).color(palette().muted));
                    });
                    ui.add_space(4.0);

                    egui::Frame::new()
                        .fill(palette().input_bg)
                        .stroke(Stroke::new(1.0, palette().border))
                        .corner_radius(6)
                        .inner_margin(egui::Margin::symmetric(8, 4))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("<").size(11.0).color(palette().muted));
                                ui.label(RichText::new(path).size(10.5).color(palette().text));
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(
                                            RichText::new("R").size(10.0).color(palette().muted),
                                        );
                                    },
                                );
                            });
                        });
                    ui.add_space(4.0);

                    ui.horizontal(|ui| {
                        ui.add_space(24.0);
                        cell(
                            ui,
                            name_w,
                            RichText::new("Name").size(10.5).color(palette().muted),
                        );
                        cell(
                            ui,
                            120.0,
                            RichText::new("Date modified")
                                .size(10.5)
                                .color(palette().muted),
                        );
                        cell(
                            ui,
                            88.0,
                            RichText::new("Type").size(10.5).color(palette().muted),
                        );
                        cell(
                            ui,
                            55.0,
                            RichText::new("Size").size(10.5).color(palette().muted),
                        );
                    });
                    ui.separator();

                    let mut clicked_row: Option<usize> = None;
                    for (idx, file) in files.iter_mut().enumerate() {
                        let selected = file.selected;
                        let bg = if selected {
                            palette().select_bg
                        } else {
                            Color32::TRANSPARENT
                        };
                        let row = egui::Frame::new()
                            .fill(bg)
                            .corner_radius(4)
                            .inner_margin(egui::Margin::symmetric(3, 3))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    file_icon(ui, file);
                                    cell(
                                        ui,
                                        name_w,
                                        RichText::new(file.name).size(11.0).color(palette().text),
                                    );
                                    cell(
                                        ui,
                                        120.0,
                                        RichText::new(file.modified)
                                            .size(10.0)
                                            .color(palette().muted),
                                    );
                                    cell(
                                        ui,
                                        88.0,
                                        RichText::new(file.kind).size(10.0).color(palette().muted),
                                    );
                                    cell(
                                        ui,
                                        55.0,
                                        RichText::new(file.size).size(10.0).color(palette().muted),
                                    );
                                });
                            });
                        let resp = row.response.interact(Sense::click());
                        if resp.clicked() {
                            clicked_row = Some(idx);
                        }
                    }
                    if let Some(idx) = clicked_row {
                        for (i, file) in files.iter_mut().enumerate() {
                            file.selected = i == idx;
                        }
                    }
                });
            });
    }

    fn transfer_arrows(&mut self, ui: &mut Ui, width: f32) {
        let height = ui.available_height();
        ui.allocate_ui_with_layout(
            egui::vec2(width, height),
            egui::Layout::top_down(egui::Align::Center),
            |ui| {
                ui.add_space(height * 0.36);
                let send = egui::Button::new(RichText::new("→").size(16.0).color(palette().white))
                    .fill(palette().accent)
                    .stroke(Stroke::NONE)
                    .corner_radius(8);
                ui.add_sized(egui::vec2(30.0, 30.0), send).clicked();
                ui.add_space(6.0);
                let receive =
                    egui::Button::new(RichText::new("←").size(16.0).color(palette().text))
                        .fill(palette().card_bg)
                        .stroke(Stroke::new(1.0, palette().border))
                        .corner_radius(8);
                if ui.add_sized(egui::vec2(30.0, 30.0), receive).clicked() {}
            },
        );
    }

    fn preview_pane(&mut self, ui: &mut Ui, width: f32) {
        let height = ui.available_height();
        egui::Frame::new()
            .fill(palette().panel_bg)
            .stroke(Stroke::new(1.0, palette().border))
            .corner_radius(12)
            .inner_margin(egui::Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.set_width((width - 20.0).max(150.0));
                    ui.set_min_height((height - 16.0).max(200.0));

                    paint_landscape(ui);
                    ui.add_space(6.0);

                    ui.horizontal(|ui| {
                        badge(ui, "X", FileType::Xlsx.color(), palette().white, 22.0);
                        ui.label(
                            RichText::new("Project Plan.xlsx")
                                .size(12.0)
                                .strong()
                                .color(palette().text),
                        );
                    });
                    ui.add_space(4.0);

                    ui.horizontal(|ui| {
                        for (i, name) in ["Details", "General", "History"].iter().enumerate() {
                            let selected = self.preview_tab == i;
                            let btn = egui::Button::new(
                                RichText::new(*name)
                                    .size(10.5)
                                    .color(if selected {
                                        palette().text
                                    } else {
                                        palette().muted
                                    })
                                    .strong(),
                            )
                            .fill(if selected {
                                palette().card_bg
                            } else {
                                Color32::TRANSPARENT
                            })
                            .stroke(Stroke::NONE)
                            .corner_radius(5);
                            if ui.add(btn).clicked() {
                                self.preview_tab = i;
                            }
                        }
                    });
                    ui.separator();
                    ui.add_space(2.0);

                    match self.preview_tab {
                        0 => {
                            detail_row(ui, "Type:", "XLSX File");
                            detail_row(ui, "Size:", "412 KB");
                            detail_row(ui, "Location:", "Google Drive > My Drive");
                            detail_row(ui, "Modified:", "Today, 09:40 AM");
                        }
                        1 => {
                            detail_row(ui, "Format:", "Office Open XML");
                            detail_row(ui, "Created:", "Dec 01, 2026");
                            detail_row(ui, "Versions:", "3");
                        }
                        _ => {
                            detail_row(ui, "Uploaded:", "Today, 09:40 AM");
                            detail_row(ui, "Synced:", "Today, 10:24 AM");
                            detail_row(ui, "Devices:", "2");
                        }
                    }
                    ui.add_space(6.0);
                    for label in [
                        "Open",
                        "Share",
                        "Copy Link",
                        "Download",
                        "Move To...",
                        "More Actions >",
                    ] {
                        let btn = egui::Button::new(
                            RichText::new(label).size(10.5).color(palette().text),
                        )
                        .fill(palette().card_bg)
                        .stroke(Stroke::new(1.0, palette().border))
                        .corner_radius(6);
                        if ui
                            .add_sized(egui::vec2(ui.available_width(), 25.0), btn)
                            .clicked()
                        {}
                    }
                });
            });
    }

    fn transfer_queue_panel(&mut self, ui: &mut Ui, height: f32) {
        egui::Frame::new()
            .fill(palette().panel_bg)
            .stroke(Stroke::new(1.0, palette().border))
            .corner_radius(12)
            .inner_margin(egui::Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_min_height((height - 16.0).max(80.0));
                let w = ui.available_width();
                let name_w = (w * 0.20).max(150.0);
                let from_w = (w * 0.13).max(100.0);
                let to_w = (w * 0.14).max(110.0);
                let progress_w = (w * 0.15).max(120.0);
                let speed_w = (w * 0.08).max(60.0);
                let eta_w = (w * 0.07).max(55.0);

                ui.horizontal(|ui| {
                    badge(ui, "T", palette().accent, palette().white, 18.0);
                    ui.label(
                        RichText::new("Transfer Queue (3)")
                            .size(12.5)
                            .strong()
                            .color(palette().text),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.small_button("...").clicked();
                        ui.small_button("Cancel All").clicked();
                        if ui.small_button("Pause All").clicked() {}
                    });
                });
                ui.add_space(2.0);

                ui.horizontal(|ui| {
                    ui.add_space(26.0);
                    cell(
                        ui,
                        name_w,
                        RichText::new("Name").size(10.0).color(palette().muted),
                    );
                    cell(
                        ui,
                        from_w,
                        RichText::new("From").size(10.0).color(palette().muted),
                    );
                    cell(
                        ui,
                        to_w,
                        RichText::new("To").size(10.0).color(palette().muted),
                    );
                    cell(
                        ui,
                        progress_w,
                        RichText::new("Progress").size(10.0).color(palette().muted),
                    );
                    cell(
                        ui,
                        speed_w,
                        RichText::new("Speed").size(10.0).color(palette().muted),
                    );
                    cell(
                        ui,
                        eta_w,
                        RichText::new("ETA").size(10.0).color(palette().muted),
                    );
                    ui.label(RichText::new("Status").size(10.0).color(palette().muted));
                });
                ui.separator();

                for transfer in &self.transfers {
                    ui.horizontal(|ui| {
                        badge(
                            ui,
                            transfer.file_type.letter(),
                            transfer.file_type.color(),
                            palette().white,
                            20.0,
                        );
                        cell(
                            ui,
                            name_w,
                            RichText::new(transfer.name)
                                .size(10.5)
                                .color(palette().text),
                        );
                        endpoint_cell(ui, transfer.from, from_w);
                        endpoint_cell(ui, transfer.to, to_w);

                        ui.allocate_ui_with_layout(
                            egui::vec2(progress_w, 18.0),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.set_min_width(progress_w);
                                thin_progress(
                                    ui,
                                    transfer.progress,
                                    transfer.color.resolve(),
                                    (progress_w - 36.0).max(60.0),
                                );
                                ui.label(
                                    RichText::new(format!(
                                        "{}%",
                                        (transfer.progress * 100.0).round() as u32
                                    ))
                                    .size(9.5)
                                    .color(palette().muted),
                                );
                            },
                        );
                        cell(
                            ui,
                            speed_w,
                            RichText::new(transfer.speed)
                                .size(10.0)
                                .color(palette().muted),
                        );
                        cell(
                            ui,
                            eta_w,
                            RichText::new(transfer.eta)
                                .size(10.0)
                                .color(palette().muted),
                        );
                        match transfer.status {
                            TransferStatus::Transferring => {
                                ui.label(RichText::new("●").size(9.0).color(palette().accent));
                                ui.label(
                                    RichText::new("Transferring")
                                        .size(10.0)
                                        .color(palette().accent),
                                );
                            }
                            TransferStatus::Queued => {
                                ui.label(RichText::new("●").size(9.0).color(palette().amber));
                                ui.label(RichText::new("Queued").size(10.0).color(palette().amber));
                            }
                        }
                        if ui.small_button("x").clicked() {}
                    });
                    ui.add_space(2.0);
                }
            });
    }

    fn overview_ui(&mut self, ui: &mut Ui) {
        page_header(
            ui,
            "Overview",
            "Sync health and recent actions across all accounts.",
        );
        let active_jobs = self.sync_jobs.iter().filter(|job| job.active).count();
        let active_transfers = self
            .transfers
            .iter()
            .filter(|transfer| transfer.status == TransferStatus::Transferring)
            .count();
        let active_links = self.shared_links.iter().filter(|link| link.active).count();
        let job_total = self.sync_jobs.len();
        let link_total = self.shared_links.len();
        let snapshot_total = self.snapshots.len();
        ui.columns(4, |cols| {
            stat_card(
                &mut cols[0],
                "Active sync jobs",
                &format!("{active_jobs} / {job_total}"),
                "across all accounts",
                palette().accent,
            );
            stat_card(
                &mut cols[1],
                "Transfers",
                &format!("{active_transfers} running"),
                "in the transfer queue",
                palette().green,
            );
            stat_card(
                &mut cols[2],
                "Shared links",
                &format!("{active_links} active"),
                &format!("{link_total} total"),
                palette().purple,
            );
            stat_card(
                &mut cols[3],
                "Snapshots",
                &format!("{snapshot_total}"),
                "restore points available",
                palette().amber,
            );
        });
        ui.add_space(8.0);
        ui.columns(2, |cols| {
            section_card(&mut cols[0], "Active transfers", |ui| {
                for transfer in &self.transfers {
                    ui.horizontal(|ui| {
                        badge(
                            ui,
                            transfer.file_type.letter(),
                            transfer.file_type.color(),
                            palette().white,
                            20.0,
                        );
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(transfer.name)
                                        .size(11.0)
                                        .strong()
                                        .color(palette().text),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(
                                            RichText::new(format!(
                                                "{}%",
                                                (transfer.progress * 100.0).round() as u32
                                            ))
                                            .size(9.5)
                                            .color(palette().muted),
                                        );
                                    },
                                );
                            });
                            thin_progress(
                                ui,
                                transfer.progress,
                                transfer.color.resolve(),
                                (ui.available_width() - 4.0).max(120.0),
                            );
                        });
                    });
                    ui.add_space(6.0);
                }
            });
            section_card(&mut cols[1], "Recent activity", |ui| {
                for activity in self.activities.iter().take(5) {
                    activity_row(ui, activity);
                }
            });
        });
        ui.add_space(8.0);
        section_card(ui, "Sync jobs", |ui| {
            egui::Grid::new("overview_jobs_grid")
                .num_columns(4)
                .spacing([14.0, 6.0])
                .show(ui, |ui| {
                    for job in &self.sync_jobs {
                        ui.horizontal(|ui| {
                            folder_icon(ui);
                            ui.label(
                                RichText::new(job.name)
                                    .size(11.0)
                                    .strong()
                                    .color(palette().text),
                            );
                        });
                        ui.horizontal(|ui| {
                            service_badge(ui, job.service, 16.0);
                            ui.label(
                                RichText::new(job.service.label())
                                    .size(10.0)
                                    .color(palette().muted),
                            );
                        });
                        ui.label(
                            RichText::new(job.schedule)
                                .size(10.0)
                                .color(palette().muted),
                        );
                        ui.horizontal(|ui| {
                            if job.active {
                                ui.label(
                                    RichText::new("● Active").size(10.0).color(palette().green),
                                );
                            } else {
                                ui.label(
                                    RichText::new("● Paused").size(10.0).color(palette().amber),
                                );
                            }
                            ui.label(RichText::new(job.last_run).size(9.5).color(palette().muted));
                        });
                        ui.end_row();
                    }
                });
        });
    }

    fn sync_jobs_ui(&mut self, ui: &mut Ui) {
        page_header(
            ui,
            "Sync Jobs",
            "Scheduled and event-driven folder synchronization.",
        );
        let active = self.sync_jobs.iter().filter(|job| job.active).count();
        let total = self.sync_jobs.len();
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("{active} of {total} jobs active"))
                    .size(11.0)
                    .color(palette().muted),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                primary_button(ui, "+ New Job").clicked();
            });
        });
        ui.add_space(8.0);
        section_card(ui, "All sync jobs", |ui| {
            egui::Grid::new("sync_jobs_grid")
                .num_columns(6)
                .spacing([14.0, 9.0])
                .show(ui, |ui| {
                    for header in [
                        "Name",
                        "Source",
                        "Destination",
                        "Schedule",
                        "Last run",
                        "Status",
                    ] {
                        ui.label(
                            RichText::new(header)
                                .size(10.5)
                                .strong()
                                .color(palette().muted),
                        );
                    }
                    ui.end_row();
                    for job in &mut self.sync_jobs {
                        ui.horizontal(|ui| {
                            folder_icon(ui);
                            ui.label(
                                RichText::new(job.name)
                                    .size(11.5)
                                    .strong()
                                    .color(palette().text),
                            );
                        });
                        ui.label(RichText::new(job.source).size(10.5).color(palette().muted));
                        ui.horizontal(|ui| {
                            service_badge(ui, job.service, 18.0);
                            ui.label(
                                RichText::new(job.service.label())
                                    .size(10.5)
                                    .color(palette().text),
                            );
                        });
                        ui.label(RichText::new(job.schedule).size(10.5).color(palette().text));
                        ui.label(
                            RichText::new(job.last_run)
                                .size(10.0)
                                .color(palette().muted),
                        );
                        ui.horizontal(|ui| {
                            if job.active {
                                ui.label(
                                    RichText::new("● Active").size(10.0).color(palette().green),
                                );
                            } else {
                                ui.label(
                                    RichText::new("● Paused").size(10.0).color(palette().amber),
                                );
                            }
                            ui.checkbox(&mut job.active, "");
                        });
                        ui.end_row();
                    }
                });
        });
    }

    fn transfers_ui(&mut self, ui: &mut Ui) {
        page_header(
            ui,
            "Transfers",
            "Active and queued file transfers across accounts.",
        );
        let running = self
            .transfers
            .iter()
            .filter(|transfer| transfer.status == TransferStatus::Transferring)
            .count();
        let queued = self.transfers.len().saturating_sub(running);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("{running} running - {queued} queued"))
                    .size(11.0)
                    .color(palette().muted),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.small_button("Cancel All").clicked();
                ui.small_button("Pause All").clicked();
            });
        });
        ui.add_space(8.0);
        section_card(ui, "Transfer queue", |ui| {
            let cols = transfer_columns(ui);
            transfer_header(ui, cols);
            ui.separator();
            for transfer in &self.transfers {
                transfer_row(ui, transfer, cols);
                ui.add_space(3.0);
            }
        });
    }

    fn activity_ui(&mut self, ui: &mut Ui) {
        page_header(ui, "Activity", "Everything cloudalld has done recently.");
        ui.horizontal_wrapped(|ui| {
            for (filter, label) in [
                (ActivityFilter::All, "All"),
                (ActivityFilter::Success, "Success"),
                (ActivityFilter::Info, "Info"),
                (ActivityFilter::Warning, "Warning"),
            ] {
                if ui
                    .selectable_label(self.activity_filter == filter, label)
                    .clicked()
                {
                    self.activity_filter = filter;
                }
            }
            ui.add_space(10.0);
            ui.add_sized(
                [230.0, 24.0],
                egui::TextEdit::singleline(&mut self.activity_query)
                    .hint_text("Search activity..."),
            );
        });
        ui.add_space(8.0);
        let query = self.activity_query.to_lowercase();
        let filter = self.activity_filter;
        let visible: Vec<&Activity> = self
            .activities
            .iter()
            .filter(|activity| {
                filter.matches(activity.kind)
                    && (query.is_empty() || activity.text.to_lowercase().contains(&query))
            })
            .collect();
        section_card(
            ui,
            &format!("Activity log ({} events)", visible.len()),
            |ui| {
                if visible.is_empty() {
                    ui.label(
                        RichText::new("No matching events.")
                            .size(11.0)
                            .color(palette().muted),
                    );
                    return;
                }
                for activity in visible {
                    activity_row(ui, activity);
                    ui.add_space(2.0);
                }
            },
        );
    }

    fn shared_links_ui(&mut self, ui: &mut Ui) {
        page_header(
            ui,
            "Shared Links",
            "Public and private links created from synced files.",
        );
        let active = self.shared_links.iter().filter(|link| link.active).count();
        let total = self.shared_links.len();
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("{active} active of {total} links"))
                    .size(11.0)
                    .color(palette().muted),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                primary_button(ui, "+ New Link").clicked();
            });
        });
        ui.add_space(8.0);

        let mut toggle: Option<usize> = None;
        section_card(ui, "Shared links", |ui| {
            egui::Grid::new("shared_links_grid")
                .num_columns(7)
                .spacing([14.0, 9.0])
                .show(ui, |ui| {
                    for header in [
                        "File",
                        "Link",
                        "Shared with",
                        "Access",
                        "Expires",
                        "Status",
                        "Actions",
                    ] {
                        ui.label(
                            RichText::new(header)
                                .size(10.5)
                                .strong()
                                .color(palette().muted),
                        );
                    }
                    ui.end_row();
                    for (idx, link) in self.shared_links.iter().enumerate() {
                        ui.horizontal(|ui| {
                            badge(
                                ui,
                                link.file_type.letter(),
                                link.file_type.color(),
                                palette().white,
                                18.0,
                            );
                            ui.label(
                                RichText::new(link.file)
                                    .size(11.0)
                                    .strong()
                                    .color(palette().text),
                            );
                        });
                        ui.label(
                            RichText::new(link.url)
                                .monospace()
                                .size(10.0)
                                .color(palette().accent),
                        );
                        ui.label(
                            RichText::new(link.shared_with)
                                .size(10.5)
                                .color(palette().text),
                        );
                        ui.label(
                            RichText::new(link.permission)
                                .size(10.5)
                                .color(palette().muted),
                        );
                        ui.label(
                            RichText::new(link.expires)
                                .size(10.5)
                                .color(palette().muted),
                        );
                        if link.active {
                            ui.label(RichText::new("● Active").size(10.0).color(palette().green));
                        } else {
                            ui.label(RichText::new("● Expired").size(10.0).color(palette().amber));
                        }
                        if ui
                            .small_button(if link.active { "Revoke" } else { "Restore" })
                            .clicked()
                        {
                            toggle = Some(idx);
                        }
                        ui.end_row();
                    }
                });
        });
        if let Some(idx) = toggle {
            let active = self.shared_links[idx].active;
            self.shared_links[idx].active = !active;
        }
    }

    fn snapshots_ui(&mut self, ui: &mut Ui) {
        page_header(
            ui,
            "Snapshots",
            "Point-in-time restore points for synced folders.",
        );
        let total = self.snapshots.len();
        let mut create = false;
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("{total} restore points available"))
                    .size(11.0)
                    .color(palette().muted),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primary_button(ui, "+ Create snapshot").clicked() {
                    create = true;
                }
            });
        });
        if create {
            self.snapshots.insert(
                0,
                SnapshotEntry {
                    name: "Manual snapshot",
                    created: "Just now",
                    size: "2.4 GB",
                    files: "18,204 files",
                    kind: "Manual",
                },
            );
        }
        ui.add_space(8.0);

        let mut delete_idx: Option<usize> = None;
        section_card(ui, "Restore points", |ui| {
            egui::Grid::new("snapshots_grid")
                .num_columns(6)
                .spacing([14.0, 9.0])
                .show(ui, |ui| {
                    for header in ["Name", "Created", "Type", "Files", "Size", "Actions"] {
                        ui.label(
                            RichText::new(header)
                                .size(10.5)
                                .strong()
                                .color(palette().muted),
                        );
                    }
                    ui.end_row();
                    for (idx, snap) in self.snapshots.iter().enumerate() {
                        ui.horizontal(|ui| {
                            badge(ui, "S", palette().purple, palette().white, 18.0);
                            ui.label(
                                RichText::new(snap.name)
                                    .size(11.0)
                                    .strong()
                                    .color(palette().text),
                            );
                        });
                        ui.label(
                            RichText::new(snap.created)
                                .size(10.5)
                                .color(palette().muted),
                        );
                        ui.horizontal(|ui| {
                            let manual = snap.kind == "Manual";
                            badge(
                                ui,
                                if manual { "M" } else { "A" },
                                if manual {
                                    palette().accent
                                } else {
                                    palette().green
                                },
                                palette().white,
                                16.0,
                            );
                            ui.label(RichText::new(snap.kind).size(10.5).color(palette().text));
                        });
                        ui.label(RichText::new(snap.files).size(10.5).color(palette().text));
                        ui.label(RichText::new(snap.size).size(10.5).color(palette().text));
                        ui.horizontal(|ui| {
                            ui.small_button("Restore").clicked();
                            if ui.small_button("Delete").clicked() {
                                delete_idx = Some(idx);
                            }
                        });
                        ui.end_row();
                    }
                });
        });
        if let Some(idx) = delete_idx {
            self.snapshots.remove(idx);
        }
    }

    fn apply_theme_now(&mut self, ctx: &egui::Context) {
        theme::apply_palette(ctx, theme::theme_palette(self.theme_idx, self.dark_mode));
    }

    fn save_settings(&self) {
        settings::save(&settings::PersistedSettings {
            theme_idx: self.theme_idx,
            dark_mode: self.dark_mode,
            zoom_percent: self.zoom_percent,
            selected_font: self.selected_font.clone(),
            pause_on_metered: self.pause_on_metered,
            upload_limit: self.upload_limit,
            download_limit: self.download_limit,
        });
    }

    fn settings_ui(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        ui.add_space(6.0);
        ui.label(
            RichText::new("Settings")
                .size(20.0)
                .strong()
                .color(palette().text),
        );
        ui.add_space(8.0);

        egui::ScrollArea::vertical()
            .id_salt("settings_scroll")
            .show(ui, |ui| {
                section_card(ui, "Appearance", |ui| {
                    egui::Grid::new("appearance_grid")
                        .num_columns(4)
                        .spacing([10.0, 6.0])
                        .show(ui, |ui| {
                            ui.label(RichText::new("Theme").size(11.0).color(palette().muted));
                            let theme_label = format!(
                                "{} ({})",
                                THEMES[self.theme_idx].name,
                                if self.dark_mode { "Dark" } else { "Light" }
                            );
                            egui::ComboBox::from_id_salt("theme_combo")
                                .width(250.0)
                                .selected_text(RichText::new(theme_label).size(11.0))
                                .show_ui(ui, |ui| {
                                    for (idx, theme_def) in THEMES.iter().enumerate() {
                                        for (dark, mode) in [(true, "Dark"), (false, "Light")] {
                                            let selected =
                                                self.theme_idx == idx && self.dark_mode == dark;
                                            let label = format!("{} - {mode}", theme_def.name);
                                            if ui
                                                .selectable_label(
                                                    selected,
                                                    RichText::new(label).size(11.0),
                                                )
                                                .clicked()
                                            {
                                                self.theme_idx = idx;
                                                self.dark_mode = dark;
                                                self.apply_theme_now(&ctx);
                                                self.save_settings();
                                                ui.close();
                                            }
                                        }
                                    }
                                });
                            ui.label(RichText::new("UI scale").size(11.0).color(palette().muted));
                            egui::ComboBox::from_id_salt("zoom_combo")
                                .width(90.0)
                                .selected_text(
                                    RichText::new(format!("{}%", self.zoom_percent)).size(11.0),
                                )
                                .show_ui(ui, |ui| {
                                    for level in ZOOM_LEVELS {
                                        let selected = self.zoom_percent == level;
                                        if ui
                                            .selectable_label(
                                                selected,
                                                RichText::new(format!("{level}%")).size(11.0),
                                            )
                                            .clicked()
                                        {
                                            self.zoom_percent = level;
                                            ctx.set_zoom_factor(level as f32 / 100.0);
                                            self.save_settings();
                                            ui.close();
                                        }
                                    }
                                });
                            ui.end_row();

                            ui.label(RichText::new("Font").size(11.0).color(palette().muted));
                            let font_label = if self.selected_font.is_empty() {
                                "egui default".to_owned()
                            } else {
                                self.selected_font.clone()
                            };
                            egui::ComboBox::from_id_salt("font_combo")
                                .width(250.0)
                                .selected_text(RichText::new(font_label).size(11.0))
                                .show_ui(ui, |ui| {
                                    ui.add_sized(
                                        [240.0, 24.0],
                                        egui::TextEdit::singleline(&mut self.font_filter)
                                            .hint_text("Filter fonts..."),
                                    );
                                    ui.add_space(2.0);
                                    let filter = self.font_filter.to_lowercase();
                                    let mut chosen: Option<String> = None;
                                    egui::ScrollArea::vertical()
                                        .id_salt("font_combo_scroll")
                                        .max_height(220.0)
                                        .show(ui, |ui| {
                                            for name in &self.system_fonts {
                                                if !filter.is_empty()
                                                    && !name.to_lowercase().contains(&filter)
                                                {
                                                    continue;
                                                }
                                                let selected = self.selected_font == *name;
                                                if ui
                                                    .selectable_label(
                                                        selected,
                                                        RichText::new(name).size(10.5),
                                                    )
                                                    .clicked()
                                                {
                                                    chosen = Some(name.clone());
                                                }
                                            }
                                        });
                                    if let Some(font) = chosen {
                                        if fonts::apply_font(&ctx, &font) {
                                            self.selected_font = font;
                                            self.save_settings();
                                        }
                                        ui.close();
                                    }
                                });
                            ui.end_row();
                        });
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(
                            "Light and dark variants are themes in the list; changes apply immediately.",
                        )
                        .size(10.0)
                        .color(palette().muted),
                    );
                });
                ui.add_space(8.0);

                section_card(ui, "Sync preferences", |ui| {
                    if ui
                        .checkbox(
                            &mut self.pause_on_metered,
                            "Pause background sync on metered networks",
                        )
                        .changed()
                    {
                        self.save_settings();
                    }
                    if ui
                        .add(
                            egui::Slider::new(&mut self.upload_limit, 0..=4096)
                                .text("Upload limit (KiB/s, 0 = unlimited)"),
                        )
                        .changed()
                    {
                        self.save_settings();
                    }
                    if ui
                        .add(
                            egui::Slider::new(&mut self.download_limit, 0..=4096)
                                .text("Download limit (KiB/s, 0 = unlimited)"),
                        )
                        .changed()
                    {
                        self.save_settings();
                    }
                });
            });
    }
}

impl eframe::App for CloudAllApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.top_bar(ui);
        self.status_bar(ui);
        self.sidebar(ui);
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(palette().bg)
                    .inner_margin(egui::Margin::symmetric(10, 6)),
            )
            .show(ui, |ui| match self.nav {
                Nav::FileManager => self.file_manager_ui(ui),
                Nav::Settings => self.settings_ui(ui),
                Nav::Overview => self.overview_ui(ui),
                Nav::SyncJobs => self.sync_jobs_ui(ui),
                Nav::Transfers => self.transfers_ui(ui),
                Nav::Activity => self.activity_ui(ui),
                Nav::SharedLinks => self.shared_links_ui(ui),
                Nav::Snapshots => self.snapshots_ui(ui),
            });
    }
}

fn file(
    name: &'static str,
    size: &'static str,
    kind: &'static str,
    modified: &'static str,
    file_type: FileType,
    is_dir: bool,
    selected: bool,
) -> FileEntry {
    FileEntry {
        name,
        size,
        kind,
        modified,
        file_type,
        is_dir,
        selected,
    }
}

fn section_card(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .fill(palette().panel_bg)
        .stroke(Stroke::new(1.0, palette().border))
        .corner_radius(12)
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(title)
                    .size(13.0)
                    .strong()
                    .color(palette().text),
            );
            ui.add_space(4.0);
            add(ui);
        });
}

fn page_header(ui: &mut Ui, title: &str, subtitle: &str) {
    ui.add_space(2.0);
    ui.label(
        RichText::new(title)
            .size(18.0)
            .strong()
            .color(palette().text),
    );
    ui.label(RichText::new(subtitle).size(10.5).color(palette().muted));
    ui.add_space(8.0);
}

fn stat_card(ui: &mut Ui, label: &str, value: &str, detail: &str, color: Color32) {
    egui::Frame::new()
        .fill(palette().panel_bg)
        .stroke(Stroke::new(1.0, palette().border))
        .corner_radius(12)
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(label).size(10.0).color(palette().muted));
            ui.label(RichText::new(value).size(18.0).strong().color(color));
            ui.label(RichText::new(detail).size(9.5).color(palette().muted));
        });
}

fn primary_button(ui: &mut Ui, label: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(label).size(11.0).color(palette().white))
            .fill(palette().accent)
            .stroke(Stroke::new(1.0, palette().accent_dark))
            .corner_radius(6),
    )
}

fn activity_row(ui: &mut Ui, activity: &Activity) {
    ui.horizontal(|ui| {
        badge(
            ui,
            activity.kind.icon(),
            activity.kind.color(),
            palette().white,
            18.0,
        );
        ui.label(
            RichText::new(activity.text)
                .size(10.5)
                .color(palette().text),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(activity.time)
                    .size(9.5)
                    .color(palette().muted),
            );
        });
    });
}

#[derive(Clone, Copy)]
struct TransferCols {
    name_w: f32,
    from_w: f32,
    to_w: f32,
    progress_w: f32,
    speed_w: f32,
    eta_w: f32,
}

fn transfer_columns(ui: &mut Ui) -> TransferCols {
    let w = ui.available_width();
    TransferCols {
        name_w: (w * 0.20).max(150.0),
        from_w: (w * 0.13).max(100.0),
        to_w: (w * 0.14).max(110.0),
        progress_w: (w * 0.15).max(120.0),
        speed_w: (w * 0.08).max(60.0),
        eta_w: (w * 0.07).max(55.0),
    }
}

fn transfer_header(ui: &mut Ui, cols: TransferCols) {
    ui.horizontal(|ui| {
        ui.add_space(24.0);
        for (width, title) in [
            (cols.name_w, "Name"),
            (cols.from_w, "From"),
            (cols.to_w, "To"),
            (cols.progress_w, "Progress"),
            (cols.speed_w, "Speed"),
            (cols.eta_w, "ETA"),
        ] {
            cell(
                ui,
                width,
                RichText::new(title).size(10.0).color(palette().muted),
            );
        }
        ui.label(RichText::new("Status").size(10.0).color(palette().muted));
    });
}

fn transfer_row(ui: &mut Ui, transfer: &Transfer, cols: TransferCols) {
    ui.horizontal(|ui| {
        badge(
            ui,
            transfer.file_type.letter(),
            transfer.file_type.color(),
            palette().white,
            20.0,
        );
        cell(
            ui,
            cols.name_w,
            RichText::new(transfer.name)
                .size(10.5)
                .color(palette().text),
        );
        endpoint_cell(ui, transfer.from, cols.from_w);
        endpoint_cell(ui, transfer.to, cols.to_w);
        ui.allocate_ui_with_layout(
            egui::vec2(cols.progress_w, 18.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_min_width(cols.progress_w);
                thin_progress(
                    ui,
                    transfer.progress,
                    transfer.color.resolve(),
                    (cols.progress_w - 36.0).max(60.0),
                );
                ui.label(
                    RichText::new(format!("{}%", (transfer.progress * 100.0).round() as u32))
                        .size(9.5)
                        .color(palette().muted),
                );
            },
        );
        cell(
            ui,
            cols.speed_w,
            RichText::new(transfer.speed)
                .size(10.0)
                .color(palette().muted),
        );
        cell(
            ui,
            cols.eta_w,
            RichText::new(transfer.eta)
                .size(10.0)
                .color(palette().muted),
        );
        match transfer.status {
            TransferStatus::Transferring => {
                ui.label(RichText::new("●").size(9.0).color(palette().accent));
                ui.label(
                    RichText::new("Transferring")
                        .size(10.0)
                        .color(palette().accent),
                );
            }
            TransferStatus::Queued => {
                ui.label(RichText::new("●").size(9.0).color(palette().amber));
                ui.label(RichText::new("Queued").size(10.0).color(palette().amber));
            }
        }
        ui.small_button("x").clicked();
    });
}

fn tool_button(ui: &mut Ui, label: &str) -> egui::Response {
    let btn = egui::Button::new(RichText::new(label).size(11.0).color(palette().text))
        .fill(palette().card_bg)
        .stroke(Stroke::new(1.0, palette().border))
        .corner_radius(6);
    ui.add_sized(
        egui::vec2(
            if label.len() > 1 {
                30.0 + label.len() as f32 * 5.5
            } else {
                28.0
            },
            26.0,
        ),
        btn,
    )
}

fn badge(ui: &mut Ui, text: &str, fill: Color32, fg: Color32, size: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, egui::CornerRadius::same((size * 0.28) as u8), fill);
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional((size * 0.46).max(8.0)),
        fg,
    );
}

fn folder_icon(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(
        egui::Rect::from_min_size(rect.min + egui::vec2(2.0, 5.0), egui::vec2(14.0, 10.0)),
        egui::CornerRadius::same(2),
        palette().amber,
    );
    painter.rect_filled(
        egui::Rect::from_min_size(rect.min + egui::vec2(2.0, 3.0), egui::vec2(7.0, 5.0)),
        egui::CornerRadius::same(1),
        palette().amber,
    );
}

fn file_icon(ui: &mut Ui, file: &FileEntry) {
    if file.is_dir {
        folder_icon(ui);
    } else {
        badge(
            ui,
            file.file_type.letter(),
            file.file_type.color(),
            palette().white,
            16.0,
        );
    }
}

fn service_badge(ui: &mut Ui, service: Service, size: f32) {
    badge(ui, service.letter(), service.color(), palette().white, size);
}

fn nav_item(ui: &mut Ui, selected: bool, icon: &str, label: &str) -> bool {
    let fill = if selected {
        palette().accent_dark
    } else {
        Color32::TRANSPARENT
    };
    let inner = egui::Frame::new()
        .fill(fill)
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            let w = ui.available_width();
            ui.set_width(w);
            ui.horizontal(|ui| {
                badge(
                    ui,
                    icon,
                    if selected {
                        palette().accent
                    } else {
                        palette().card_bg
                    },
                    if selected {
                        palette().white
                    } else {
                        palette().muted
                    },
                    18.0,
                );
                ui.label(RichText::new(label).size(12.0).strong().color(if selected {
                    palette().white
                } else {
                    palette().text
                }));
            });
        });
    let resp = inner.response.interact(Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.clicked()
}

fn account_row(ui: &mut Ui, service: Service) {
    ui.horizontal(|ui| {
        service_badge(ui, service, 22.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.label(
                RichText::new(service.label())
                    .size(11.0)
                    .color(palette().text),
            );
            ui.label(
                RichText::new(service.email())
                    .size(9.0)
                    .color(palette().muted),
            );
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new("●").size(9.0).color(palette().green));
        });
    });
}

fn cell(ui: &mut Ui, width: f32, text: RichText) {
    ui.allocate_ui_with_layout(
        egui::vec2(width, 18.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_min_width(width);
            ui.add(egui::Label::new(text).truncate());
        },
    );
}

fn detail_row(ui: &mut Ui, label: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.add_sized(
            egui::vec2(58.0, 16.0),
            egui::Label::new(RichText::new(label).size(10.0).color(palette().muted)),
        );
        ui.label(RichText::new(value).size(10.0).color(palette().text));
    });
}

fn endpoint_cell(ui: &mut Ui, endpoint: Endpoint, width: f32) {
    ui.allocate_ui_with_layout(
        egui::vec2(width, 18.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_min_width(width);
            match endpoint {
                Endpoint::Local => {
                    badge(ui, "PC", palette().accent, palette().white, 16.0);
                    ui.label(RichText::new("Local").size(10.0).color(palette().text));
                }
                Endpoint::Service(service) => {
                    service_badge(ui, service, 16.0);
                    ui.label(
                        RichText::new(service.label())
                            .size(10.0)
                            .color(palette().text),
                    );
                }
            }
        },
    );
}

fn thin_progress(ui: &mut Ui, fraction: f32, color: Color32, width: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 6.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, egui::CornerRadius::same(3), palette().border);
    let fill_w =
        (rect.width() * fraction.clamp(0.0, 1.0)).max(if fraction > 0.0 { 2.0 } else { 0.0 });
    if fill_w > 0.0 {
        let fill = egui::Rect::from_min_size(rect.min, egui::vec2(fill_w, rect.height()));
        painter.rect_filled(fill, egui::CornerRadius::same(3), color);
    }
}

fn paint_landscape(ui: &mut Ui) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 122.0), Sense::hover());
    let painter = ui.painter_at(rect);

    let bands = 12;
    for i in 0..bands {
        let t = i as f32 / bands as f32;
        let color = Color32::from_rgb(
            (26.0 + 44.0 * t) as u8,
            (68.0 + 66.0 * t) as u8,
            (128.0 + 64.0 * t) as u8,
        );
        let y0 = rect.top() + rect.height() * t;
        let band = egui::Rect::from_min_size(
            egui::pos2(rect.left(), y0),
            egui::vec2(rect.width(), rect.height() / bands as f32 + 1.0),
        );
        painter.rect_filled(band, egui::CornerRadius::same(0), color);
    }

    painter.add(egui::Shape::convex_polygon(
        vec![
            egui::pos2(rect.left(), rect.bottom() - 40.0),
            egui::pos2(rect.left() + rect.width() * 0.24, rect.top() + 28.0),
            egui::pos2(rect.left() + rect.width() * 0.50, rect.bottom() - 40.0),
        ],
        Color32::from_rgb(37, 68, 105),
        Stroke::NONE,
    ));
    painter.add(egui::Shape::convex_polygon(
        vec![
            egui::pos2(rect.left() + rect.width() * 0.28, rect.bottom() - 40.0),
            egui::pos2(rect.left() + rect.width() * 0.58, rect.top() + 46.0),
            egui::pos2(rect.left() + rect.width() * 0.92, rect.bottom() - 40.0),
        ],
        Color32::from_rgb(27, 84, 88),
        Stroke::NONE,
    ));
    painter.rect_filled(
        egui::Rect::from_min_max(egui::pos2(rect.left(), rect.bottom() - 40.0), rect.max),
        egui::CornerRadius::same(0),
        Color32::from_rgb(22, 101, 121),
    );
    painter.rect_filled(
        egui::Rect::from_min_max(egui::pos2(rect.left(), rect.bottom() - 26.0), rect.max),
        egui::CornerRadius::same(0),
        Color32::from_rgb(18, 78, 98),
    );
}
