use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Service {
    GoogleDrive,
    OneDrive,
    ICloud,
}

impl Service {
    const ALL: [Service; 3] = [Service::GoogleDrive, Service::OneDrive, Service::ICloud];

    fn index(self) -> usize {
        match self {
            Service::GoogleDrive => 0,
            Service::OneDrive => 1,
            Service::ICloud => 2,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Service::GoogleDrive => "Google Drive",
            Service::OneDrive => "OneDrive",
            Service::ICloud => "iCloud Drive",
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
    Mp4,
    Zip,
}

impl FileType {
    fn from_name(name: &str) -> Self {
        let ext = name.rsplit('.').next().unwrap_or_default().to_lowercase();
        match ext.as_str() {
            "xlsx" | "xls" | "csv" => FileType::Xlsx,
            "md" => FileType::Md,
            "jpg" | "jpeg" | "png" | "gif" | "webp" => FileType::Jpg,
            "pptx" | "ppt" => FileType::Pptx,
            "pdf" => FileType::Pdf,
            "psd" => FileType::Psd,
            "mp4" | "mov" | "mkv" => FileType::Mp4,
            "zip" | "rar" | "7z" => FileType::Zip,
            _ => FileType::Txt,
        }
    }

    fn kind_label(self) -> &'static str {
        match self {
            FileType::Xlsx => "XLSX File",
            FileType::Txt => "Text Document",
            FileType::Md => "MD File",
            FileType::Jpg => "JPG File",
            FileType::Pptx => "PPTX File",
            FileType::Pdf => "PDF File",
            FileType::Psd => "PSD File",
            FileType::Mp4 => "MP4 Video",
            FileType::Zip => "Archive",
        }
    }

    fn letter(self) -> &'static str {
        match self {
            FileType::Xlsx => "X",
            FileType::Txt => "T",
            FileType::Md => "M",
            FileType::Jpg => "J",
            FileType::Pptx => "P",
            FileType::Pdf => "P",
            FileType::Psd => "D",
            FileType::Mp4 => "V",
            FileType::Zip => "Z",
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
            FileType::Mp4 => palette().accent,
            FileType::Zip => palette().amber,
        }
    }
}

#[derive(Clone)]
struct FileEntry {
    name: String,
    size: String,
    kind: String,
    modified: String,
    file_type: FileType,
    is_dir: bool,
    children: Vec<FileEntry>,
}

impl FileEntry {
    fn bytes(&self) -> u64 {
        parse_size(&self.size).unwrap_or(1024 * 1024)
    }
}

#[derive(Clone)]
struct FilePaneState {
    root: FileEntry,
    base_path: String,
    path: Vec<usize>,
    back: Vec<Vec<usize>>,
    forward: Vec<Vec<usize>>,
    selected: Option<usize>,
}

impl FilePaneState {
    fn new(root: FileEntry, base_path: &str) -> Self {
        Self {
            root,
            base_path: base_path.to_owned(),
            path: Vec::new(),
            back: Vec::new(),
            forward: Vec::new(),
            selected: None,
        }
    }

    fn current(&self) -> &FileEntry {
        let mut node = &self.root;
        for &idx in &self.path {
            match node.children.get(idx) {
                Some(child) => node = child,
                None => break,
            }
        }
        node
    }

    fn current_mut(&mut self) -> &mut FileEntry {
        let path = self.path.clone();
        let mut node = &mut self.root;
        for idx in path {
            if node.children.get(idx).is_none() {
                break;
            }
            node = &mut node.children[idx];
        }
        node
    }

    fn entries(&self) -> &[FileEntry] {
        &self.current().children
    }

    fn display_path(&self) -> String {
        let mut label = self.base_path.clone();
        let mut node = &self.root;
        for &idx in &self.path {
            let Some(child) = node.children.get(idx) else {
                break;
            };
            label.push_str(" > ");
            label.push_str(&child.name);
            node = child;
        }
        label
    }

    fn enter(&mut self, idx: usize) -> bool {
        let Some(child) = self.entries().get(idx) else {
            return false;
        };
        if !child.is_dir {
            return false;
        }
        self.back.push(self.path.clone());
        self.forward.clear();
        self.path.push(idx);
        self.selected = None;
        true
    }

    fn go_up(&mut self) {
        if self.path.is_empty() {
            return;
        }
        let old = std::mem::take(&mut self.path);
        self.path = old[..old.len() - 1].to_vec();
        self.back.push(old);
        self.forward.clear();
        self.selected = None;
    }

    fn go_back(&mut self) {
        if let Some(prev) = self.back.pop() {
            self.forward.push(self.path.clone());
            self.path = prev;
            self.selected = None;
        }
    }

    fn go_forward(&mut self) {
        if let Some(next) = self.forward.pop() {
            self.back.push(self.path.clone());
            self.path = next;
            self.selected = None;
        }
    }

    fn selected_entry(&self) -> Option<&FileEntry> {
        self.selected.and_then(|idx| self.entries().get(idx))
    }

    fn insert_at_path(&mut self, path: &[usize], entry: FileEntry) {
        let mut node = &mut self.root;
        for &idx in path {
            if node.children.get(idx).is_none() {
                break;
            }
            node = &mut node.children[idx];
        }
        let name = unique_name(&node.children, &entry.name);
        let mut entry = entry;
        entry.name = name;
        node.children.push(entry);
    }

    fn delete_selected(&mut self) -> Option<FileEntry> {
        let idx = self.selected?;
        let current = self.current_mut();
        if idx >= current.children.len() {
            self.selected = None;
            return None;
        }
        let removed = current.children.remove(idx);
        self.selected = None;
        Some(removed)
    }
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
    Paused,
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

struct Delivery {
    endpoint: Endpoint,
    path: Vec<usize>,
    file: FileEntry,
}

struct Transfer {
    id: u64,
    name: String,
    from: Endpoint,
    to: Endpoint,
    progress: f32,
    total_bytes: u64,
    speed_bps: f64,
    color: ThemeColor,
    file_type: FileType,
    status: TransferStatus,
    delivery: Option<Delivery>,
}

impl Transfer {
    fn speed_label(&self) -> String {
        if self.status != TransferStatus::Transferring {
            return "-".to_owned();
        }
        format_speed(self.speed_bps)
    }

    fn eta_label(&self) -> String {
        if self.status != TransferStatus::Transferring {
            return "-".to_owned();
        }
        let remaining = (self.total_bytes as f32 * (1.0 - self.progress)) as f64;
        let secs = (remaining / self.speed_bps.max(1.0)).round() as u64;
        format!(
            "{:02}:{:02}:{:02}",
            secs / 3600,
            (secs / 60) % 60,
            secs % 60
        )
    }
}

struct SyncJob {
    name: String,
    source: String,
    service: Service,
    schedule: String,
    last_run: String,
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
    text: String,
    time: String,
}

struct SharedLink {
    file: String,
    file_type: FileType,
    url: String,
    shared_with: String,
    permission: String,
    expires: String,
    active: bool,
}

struct SnapshotEntry {
    name: String,
    created: String,
    size: String,
    files: String,
    kind: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PaneSide {
    Left,
    Right,
}

struct NewItemForm {
    name: String,
    is_folder: bool,
    side: PaneSide,
}

struct NewJobForm {
    name: String,
    source: String,
    service: Service,
    schedule: usize,
}

struct NewLinkForm {
    file: String,
    shared_with: String,
    permission: usize,
    expires: usize,
}

enum TransferAction {
    None,
    TogglePause,
    Cancel,
}

const SCHEDULES: [&str; 5] = ["On Change", "Hourly", "6 Hours", "Daily", "Weekly"];
const LINK_PERMISSIONS: [&str; 3] = ["View", "Comment", "Edit"];
const LINK_EXPIRIES: [&str; 4] = ["Never", "7 days", "30 days", "90 days"];

#[derive(Clone, Copy)]
enum PreviewAction {
    Open,
    Share,
    CopyLink,
    Download,
    Move,
    Delete,
}

#[derive(Clone)]
struct SearchHit {
    label: String,
    detail: String,
    nav: Nav,
    file: Option<(Endpoint, Vec<usize>, usize)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
struct DaemonRemote {
    id: String,
    kind: String,
    display_name: String,
    account: Option<String>,
    connected: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DaemonSnapshot {
    status: String,
    remotes: Vec<DaemonRemote>,
}

impl Default for DaemonSnapshot {
    fn default() -> Self {
        Self {
            status: "daemon connecting...".to_owned(),
            remotes: Vec::new(),
        }
    }
}

struct GoogleLoginWaiting {
    result: Arc<Mutex<Option<Result<(), String>>>>,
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
    left: FilePaneState,
    clouds: [FilePaneState; 3],
    right_service: Service,
    active_pane: PaneSide,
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
    new_item: Option<NewItemForm>,
    new_job: Option<NewJobForm>,
    new_link: Option<NewLinkForm>,
    status_message: String,
    next_id: u64,
    search_rect: Option<egui::Rect>,
    api_url: String,
    daemon_snapshot: Arc<Mutex<DaemonSnapshot>>,
    google_login: Option<GoogleLoginWaiting>,
    google_login_error: Option<String>,
}

impl CloudAllApp {
    pub fn new(cc: &eframe::CreationContext<'_>, api_url: String) -> Self {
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

        let daemon_snapshot = Arc::new(Mutex::new(DaemonSnapshot::default()));
        let snapshot_for_thread = daemon_snapshot.clone();
        let url_for_thread = api_url.clone();
        let ctx_for_thread = ctx.clone();
        std::thread::Builder::new()
            .name("cloudall-api-poll".to_owned())
            .spawn(move || loop {
                let next = fetch_daemon_snapshot(&url_for_thread);
                let mut changed = false;
                if let Ok(mut guard) = snapshot_for_thread.lock() {
                    if *guard != next {
                        *guard = next;
                        changed = true;
                    }
                }
                if changed {
                    ctx_for_thread.request_repaint();
                }
                std::thread::sleep(Duration::from_secs(2));
            })
            .ok();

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
            left: initial_local(),
            clouds: [
                initial_cloud(Service::GoogleDrive),
                initial_cloud(Service::OneDrive),
                initial_cloud(Service::ICloud),
            ],
            right_service: Service::GoogleDrive,
            active_pane: PaneSide::Right,
            transfers: initial_transfers(),
            sync_jobs: initial_jobs(),
            activities: initial_activities(),
            shared_links: initial_links(),
            snapshots: initial_snapshots(),
            activity_filter: ActivityFilter::All,
            activity_query: String::new(),
            upload_limit,
            download_limit,
            pause_on_metered,
            new_item: None,
            new_job: None,
            new_link: None,
            status_message: "Ready".to_owned(),
            next_id: 100,
            search_rect: None,
            api_url,
            daemon_snapshot,
            google_login: None,
            google_login_error: None,
        }
    }

    fn set_status(&mut self, message: impl Into<String>) {
        self.status_message = message.into();
    }

    fn log_activity(&mut self, kind: ActivityKind, text: impl Into<String>) {
        self.activities.insert(
            0,
            Activity {
                kind,
                text: text.into(),
                time: "Just now".to_owned(),
            },
        );
        if self.activities.len() > 200 {
            self.activities.truncate(200);
        }
    }

    fn pane(&self, side: PaneSide) -> &FilePaneState {
        match side {
            PaneSide::Left => &self.left,
            PaneSide::Right => &self.clouds[self.right_service.index()],
        }
    }

    fn pane_mut(&mut self, side: PaneSide) -> &mut FilePaneState {
        match side {
            PaneSide::Left => &mut self.left,
            PaneSide::Right => {
                let idx = self.right_service.index();
                &mut self.clouds[idx]
            }
        }
    }

    fn endpoint_for(&self, side: PaneSide) -> Endpoint {
        match side {
            PaneSide::Left => Endpoint::Local,
            PaneSide::Right => Endpoint::Service(self.right_service),
        }
    }

    fn active_pane_mut(&mut self) -> &mut FilePaneState {
        let side = self.active_pane;
        self.pane_mut(side)
    }

    fn tick_transfers(&mut self, ctx: &egui::Context) {
        let dt = ctx.input(|input| input.stable_dt).clamp(0.0, 0.5) as f64;
        if self
            .transfers
            .iter()
            .any(|transfer| transfer.status == TransferStatus::Transferring)
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
        }
        for transfer in &mut self.transfers {
            if transfer.status == TransferStatus::Transferring {
                let fraction = transfer.speed_bps * dt / transfer.total_bytes.max(1) as f64;
                transfer.progress += fraction as f32;
            }
        }

        let mut completed = Vec::new();
        let mut idx = 0;
        while idx < self.transfers.len() {
            let done = self.transfers[idx].status == TransferStatus::Transferring
                && self.transfers[idx].progress >= 1.0;
            if done {
                completed.push(self.transfers.remove(idx));
            } else {
                idx += 1;
            }
        }
        for transfer in completed {
            let dest = transfer.to;
            let name = transfer.name.clone();
            if let Some(delivery) = transfer.delivery {
                match delivery.endpoint {
                    Endpoint::Local => self.left.insert_at_path(&delivery.path, delivery.file),
                    Endpoint::Service(service) => {
                        self.clouds[service.index()].insert_at_path(&delivery.path, delivery.file);
                    }
                }
            }
            self.log_activity(
                ActivityKind::Success,
                format!("{name} transferred to {}", endpoint_label(dest)),
            );
            self.set_status(format!("Completed transfer: {name}"));
        }

        let has_active = self
            .transfers
            .iter()
            .any(|transfer| transfer.status == TransferStatus::Transferring);
        if !has_active {
            if let Some(next) = self
                .transfers
                .iter_mut()
                .find(|transfer| transfer.status == TransferStatus::Queued)
            {
                next.status = TransferStatus::Transferring;
                ctx.request_repaint_after(std::time::Duration::from_millis(120));
            }
        }
    }

    fn enqueue_transfer(
        &mut self,
        from: Endpoint,
        to: Endpoint,
        dest_path: Vec<usize>,
        entry: FileEntry,
        immediate: bool,
    ) {
        let id = self.next_id;
        self.next_id += 1;
        let total_bytes = entry.bytes().max(16 * 1024);
        let speed_bps = (1.2 + (id % 5) as f64 * 0.35) * 1_048_576.0;
        let color = match id % 3 {
            0 => ThemeColor::Accent,
            1 => ThemeColor::Green,
            _ => ThemeColor::Purple,
        };
        let has_active = self
            .transfers
            .iter()
            .any(|transfer| transfer.status == TransferStatus::Transferring);
        let status = if immediate || !has_active {
            TransferStatus::Transferring
        } else {
            TransferStatus::Queued
        };
        self.transfers.push(Transfer {
            id,
            name: entry.name.clone(),
            from,
            to,
            progress: 0.0,
            total_bytes,
            speed_bps,
            color,
            file_type: entry.file_type,
            status,
            delivery: Some(Delivery {
                endpoint: to,
                path: dest_path,
                file: entry,
            }),
        });
    }

    fn queue_transfer(&mut self, from_side: PaneSide) -> bool {
        let to_side = match from_side {
            PaneSide::Left => PaneSide::Right,
            PaneSide::Right => PaneSide::Left,
        };
        let Some(entry) = self.pane(from_side).selected_entry().cloned() else {
            self.set_status("Select a file in the source pane first");
            return false;
        };
        if entry.is_dir {
            self.set_status("Folders cannot be queued as single-file transfers");
            return false;
        }
        let from = self.endpoint_for(from_side);
        let to = self.endpoint_for(to_side);
        let dest_path = self.pane(to_side).path.clone();
        let name = entry.name.clone();
        self.enqueue_transfer(from, to, dest_path, entry, false);
        self.log_activity(
            ActivityKind::Info,
            format!("Transfer queued: {name} -> {}", endpoint_label(to)),
        );
        self.set_status(format!("Queued transfer: {name}"));
        true
    }

    fn apply_transfer_action(&mut self, id: u64, action: TransferAction) {
        match action {
            TransferAction::TogglePause => {
                let mut message = None;
                if let Some(transfer) = self.transfers.iter_mut().find(|transfer| transfer.id == id)
                {
                    match transfer.status {
                        TransferStatus::Transferring => {
                            transfer.status = TransferStatus::Paused;
                            message = Some(format!("Paused transfer: {}", transfer.name));
                        }
                        TransferStatus::Paused => {
                            transfer.status = TransferStatus::Queued;
                            message = Some(format!("Resumed transfer: {}", transfer.name));
                        }
                        TransferStatus::Queued => {
                            transfer.status = TransferStatus::Paused;
                            message = Some(format!("Paused transfer: {}", transfer.name));
                        }
                    }
                }
                if let Some(message) = message {
                    self.set_status(message);
                }
            }
            TransferAction::Cancel => {
                if let Some(idx) = self.transfers.iter().position(|transfer| transfer.id == id) {
                    let transfer = self.transfers.remove(idx);
                    let message = format!("Cancelled transfer: {}", transfer.name);
                    self.log_activity(ActivityKind::Warning, message.clone());
                    self.set_status(message);
                }
            }
            TransferAction::None => {}
        }
    }

    fn toggle_pause_all(&mut self) {
        let any_paused = self
            .transfers
            .iter()
            .any(|transfer| transfer.status == TransferStatus::Paused);
        if any_paused {
            for transfer in &mut self.transfers {
                if transfer.status == TransferStatus::Paused {
                    transfer.status = TransferStatus::Queued;
                }
            }
            self.set_status("Resumed transfer queue");
            self.log_activity(ActivityKind::Info, "Transfer queue resumed");
        } else {
            for transfer in &mut self.transfers {
                if transfer.status != TransferStatus::Paused {
                    transfer.status = TransferStatus::Paused;
                }
            }
            self.set_status("Paused transfer queue");
            self.log_activity(ActivityKind::Info, "Transfer queue paused");
        }
    }

    fn cancel_all_transfers(&mut self) {
        if self.transfers.is_empty() {
            self.set_status("Transfer queue is already empty");
            return;
        }
        let count = self.transfers.len();
        self.transfers.clear();
        let message = format!("Cancelled {count} transfer(s)");
        self.log_activity(ActivityKind::Warning, message.clone());
        self.set_status(message);
    }

    fn copy_selected(&mut self, side: PaneSide, remove_source: bool) {
        let Some(entry) = self.pane(side).selected_entry().cloned() else {
            self.set_status("Select a file or folder first");
            return;
        };
        let other = match side {
            PaneSide::Left => PaneSide::Right,
            PaneSide::Right => PaneSide::Left,
        };
        let dest_path = self.pane(other).path.clone();
        let name = entry.name.clone();
        self.pane_mut(other).insert_at_path(&dest_path, entry);
        if remove_source {
            self.pane_mut(side).delete_selected();
        }
        let action = if remove_source { "Moved" } else { "Copied" };
        let endpoint = self.endpoint_for(other);
        let message = format!("{action} {name} to {}", endpoint_label(endpoint));
        self.log_activity(ActivityKind::Info, message.clone());
        self.set_status(message);
    }

    fn delete_selected(&mut self, side: PaneSide) {
        let endpoint = self.endpoint_for(side);
        match self.pane_mut(side).delete_selected() {
            Some(removed) => {
                let message = format!("Deleted {} from {}", removed.name, endpoint_label(endpoint));
                self.log_activity(ActivityKind::Warning, message.clone());
                self.set_status(message);
            }
            None => self.set_status("Select a file or folder first"),
        }
    }

    fn upload_action(&mut self) {
        if self.left.selected_entry().is_some() {
            self.queue_transfer(PaneSide::Left);
            return;
        }
        let id = self.next_id;
        self.next_id += 1;
        let name = format!("Upload {id}.txt");
        let entry = file(
            &name,
            "24 KB",
            "Text Document",
            "Just now",
            FileType::from_name(&name),
        );
        let path = self.pane(PaneSide::Right).path.clone();
        self.pane_mut(PaneSide::Right).insert_at_path(&path, entry);
        let endpoint = self.endpoint_for(PaneSide::Right);
        let message = format!("Uploaded {name} to {}", endpoint_label(endpoint));
        self.log_activity(ActivityKind::Success, message.clone());
        self.set_status(message);
    }

    fn download_action(&mut self) {
        if self.pane(PaneSide::Right).selected_entry().is_some() {
            self.queue_transfer(PaneSide::Right);
        } else {
            self.set_status("Select a cloud file to download");
        }
    }

    fn share_action(&mut self) {
        let selected = self
            .preview_selection()
            .map(|(_, entry)| entry)
            .or_else(|| self.pane(PaneSide::Right).selected_entry().cloned())
            .or_else(|| self.pane(PaneSide::Left).selected_entry().cloned());
        match selected {
            Some(entry) => {
                self.new_link = Some(NewLinkForm {
                    file: entry.name,
                    shared_with: "Anyone with link".to_owned(),
                    permission: 0,
                    expires: 0,
                });
            }
            None => self.set_status("Select a file to share"),
        }
    }

    fn preview_selection(&self) -> Option<(PaneSide, FileEntry)> {
        if let Some(entry) = self.pane(self.active_pane).selected_entry() {
            return Some((self.active_pane, entry.clone()));
        }
        for side in [PaneSide::Right, PaneSide::Left] {
            if let Some(entry) = self.pane(side).selected_entry() {
                return Some((side, entry.clone()));
            }
        }
        None
    }

    fn create_item(&mut self, form: NewItemForm) {
        let name = form.name.trim().to_owned();
        if name.is_empty() {
            self.set_status("Name cannot be empty");
            return;
        }
        let entry = if form.is_folder {
            dir(&name, "Just now", Vec::new())
        } else {
            let file_type = FileType::from_name(&name);
            file(
                &name,
                "24 KB",
                file_type.kind_label(),
                "Just now",
                file_type,
            )
        };
        let path = self.pane(form.side).path.clone();
        self.pane_mut(form.side).insert_at_path(&path, entry);
        let len = self.pane(form.side).entries().len();
        self.pane_mut(form.side).selected = len.checked_sub(1);
        self.active_pane = form.side;
        let endpoint = self.endpoint_for(form.side);
        let noun = if form.is_folder { "folder" } else { "file" };
        let message = format!("Created {noun} '{name}' in {}", endpoint_label(endpoint));
        self.log_activity(ActivityKind::Success, message.clone());
        self.set_status(message);
    }

    fn create_job(&mut self, form: NewJobForm) -> bool {
        let name = form.name.trim().to_owned();
        let source = form.source.trim().to_owned();
        if name.is_empty() || source.is_empty() {
            self.set_status("Job name and source folder are required");
            return false;
        }
        let schedule = SCHEDULES[form.schedule.min(SCHEDULES.len() - 1)].to_owned();
        self.sync_jobs.push(SyncJob {
            name: name.clone(),
            source,
            service: form.service,
            schedule,
            last_run: "Never".to_owned(),
            active: true,
        });
        let message = format!("Sync job '{name}' created");
        self.log_activity(ActivityKind::Success, message.clone());
        self.set_status(message);
        true
    }

    fn start_job_now(&mut self, idx: usize) {
        let Some((name, service)) = self
            .sync_jobs
            .get(idx)
            .map(|job| (job.name.clone(), job.service))
        else {
            return;
        };
        if let Some(job) = self.sync_jobs.get_mut(idx) {
            job.last_run = "Just now".to_owned();
            job.active = true;
        }
        let entry = first_file(&self.left.root)
            .unwrap_or_else(|| file("Backup.zip", "2.4 MB", "Archive", "Just now", FileType::Zip));
        self.enqueue_transfer(
            Endpoint::Local,
            Endpoint::Service(service),
            Vec::new(),
            entry,
            false,
        );
        let message = format!("Sync job '{name}' started");
        self.log_activity(ActivityKind::Info, message.clone());
        self.set_status(message);
    }

    fn run_all_jobs(&mut self) {
        let indices: Vec<usize> = self
            .sync_jobs
            .iter()
            .enumerate()
            .filter(|(_, job)| job.active)
            .map(|(idx, _)| idx)
            .collect();
        if indices.is_empty() {
            self.set_status("No active sync jobs");
            return;
        }
        for idx in indices {
            self.start_job_now(idx);
        }
    }

    fn create_link(&mut self, form: NewLinkForm) {
        let file_name = form.file.trim().to_owned();
        if file_name.is_empty() {
            self.set_status("Choose a file to share");
            return;
        }
        let token = format!(
            "{:06x}",
            self.next_id.wrapping_mul(2_654_435_761) & 0xff_ffff
        );
        self.next_id += 1;
        let shared_with = if form.shared_with.trim().is_empty() {
            "Anyone with link".to_owned()
        } else {
            form.shared_with.trim().to_owned()
        };
        let permission =
            LINK_PERMISSIONS[form.permission.min(LINK_PERMISSIONS.len() - 1)].to_owned();
        let expires = LINK_EXPIRIES[form.expires.min(LINK_EXPIRIES.len() - 1)].to_owned();
        self.shared_links.insert(
            0,
            SharedLink {
                file: file_name.clone(),
                file_type: FileType::from_name(&file_name),
                url: format!("https://cloudall.link/s/{token}"),
                shared_with,
                permission,
                expires,
                active: true,
            },
        );
        let message = format!("Shared link created: {file_name}");
        self.log_activity(ActivityKind::Success, message.clone());
        self.set_status(message);
    }

    fn create_snapshot(&mut self) {
        let manual_count = self
            .snapshots
            .iter()
            .filter(|snapshot| snapshot.kind == "Manual")
            .count()
            + 1;
        let name = format!("Manual snapshot {manual_count}");
        self.snapshots.insert(
            0,
            SnapshotEntry {
                name: name.clone(),
                created: "Just now".to_owned(),
                size: "2.4 GB".to_owned(),
                files: "18,204 files".to_owned(),
                kind: "Manual".to_owned(),
            },
        );
        let message = format!("Snapshot '{name}' created");
        self.log_activity(ActivityKind::Info, message.clone());
        self.set_status(message);
    }

    fn restore_snapshot(&mut self, idx: usize) {
        let Some(name) = self.snapshots.get(idx).map(|s| s.name.clone()) else {
            return;
        };
        let message = format!("Snapshot '{name}' restored");
        self.log_activity(ActivityKind::Success, message.clone());
        self.set_status(message);
    }

    fn open_entry(&mut self, side: PaneSide, idx: usize) {
        let Some(entry) = self.pane(side).entries().get(idx).cloned() else {
            return;
        };
        self.active_pane = side;
        if entry.is_dir {
            self.pane_mut(side).enter(idx);
            self.pane_mut(side).selected = None;
            let message = format!("Opened folder {}", entry.name);
            self.set_status(message);
        } else {
            self.pane_mut(side).selected = Some(idx);
            self.set_status(format!("Opened {} (mock preview)", entry.name));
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
                    if self.nav == Nav::FileManager {
                        ui.add_space(18.0);
                        let search_w = (ui.available_width() - 16.0).max(260.0);
                        let search = ui.add_sized(
                            egui::vec2(search_w, 30.0),
                            egui::TextEdit::singleline(&mut self.search_query)
                                .hint_text("Search files, folders, or use commands... (Ctrl+K)"),
                        );
                        self.search_rect = if self.search_query.trim().is_empty() {
                            None
                        } else {
                            Some(search.rect)
                        };
                    } else {
                        self.search_query.clear();
                        self.search_rect = None;
                    }
                });
            });
    }

    fn sidebar(&mut self, ui: &mut Ui) {
        let snapshot = self
            .daemon_snapshot
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default();
        let signing_in = self.google_login.is_some();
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
                        if ui.small_button("+").clicked() {
                            self.sign_in_with_google(ui.ctx());
                        }
                    });
                });
                ui.add_space(2.0);
                if snapshot.remotes.is_empty() {
                    ui.label(
                        RichText::new("No accounts connected")
                            .size(10.0)
                            .color(palette().muted),
                    );
                    ui.add_space(4.0);
                }
                for remote in &snapshot.remotes {
                    if daemon_remote_row(ui, remote) {
                        if remote.kind == "gdrive" {
                            if remote.connected {
                                self.right_service = Service::GoogleDrive;
                                self.active_pane = PaneSide::Right;
                                self.nav = Nav::FileManager;
                                self.set_status("Viewing Google Drive");
                            } else {
                                self.sign_in_with_google(ui.ctx());
                            }
                        } else {
                            self.set_status(format!("{} account", remote.display_name));
                        }
                    }
                    ui.add_space(4.0);
                }
                ui.add_space(2.0);
                let google_label = if signing_in {
                    "Waiting for Google sign-in..."
                } else {
                    "Sign in with Google"
                };
                let google_btn = egui::Button::new(
                    RichText::new(google_label)
                        .size(10.5)
                        .color(palette().white),
                )
                .fill(palette().accent)
                .stroke(Stroke::new(1.0, palette().accent_dark))
                .corner_radius(6);
                if !signing_in
                    && ui
                        .add_sized(egui::vec2(ui.available_width(), 24.0), google_btn)
                        .clicked()
                {
                    self.sign_in_with_google(ui.ctx());
                } else if signing_in {
                    ui.add_sized(
                        egui::vec2(ui.available_width(), 24.0),
                        egui::Button::new(
                            RichText::new(google_label)
                                .size(10.5)
                                .color(palette().muted),
                        )
                        .fill(palette().card_bg)
                        .corner_radius(6),
                    );
                }

                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        badge(ui, "i", palette().card_bg, palette().muted, 16.0);
                        if ui
                            .add(
                                egui::Label::new(
                                    RichText::new("About").size(11.5).color(palette().text),
                                )
                                .sense(Sense::click()),
                            )
                            .clicked()
                        {
                            self.nav = Nav::Settings;
                        }
                    });
                });
            });
    }

    fn status_bar(&mut self, ui: &mut Ui) {
        let active = self
            .transfers
            .iter()
            .filter(|transfer| transfer.status == TransferStatus::Transferring)
            .count();
        let paused = self
            .transfers
            .iter()
            .any(|transfer| transfer.status == TransferStatus::Paused);
        let dot = if active > 0 {
            palette().amber
        } else if paused {
            palette().muted
        } else {
            palette().green
        };
        let status = if active > 0 {
            format!("{} - {active} transfer(s) running", self.status_message)
        } else {
            self.status_message.clone()
        };
        let daemon_status = self
            .daemon_snapshot
            .lock()
            .map(|guard| guard.status.clone())
            .unwrap_or_else(|_| "daemon unknown".to_owned());
        let api_host = self.api_url.trim_start_matches("http://");
        let version = format!(
            "cloudall-gui {} | {} ({})",
            env!("CARGO_PKG_VERSION"),
            daemon_status,
            api_host
        );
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
                    ui.label(RichText::new("●").size(9.0).color(dot));
                    ui.label(RichText::new(status).size(10.5).color(palette().text));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(version).size(9.5).color(palette().muted));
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
                let gap = 6.0;
                let total = ui.available_width();
                let preview_w = (total * 0.22).clamp(140.0, 232.0);
                let arrows_w = 32.0;
                let pane_w = ((total - preview_w - arrows_w - gap * 3.0) / 2.0).max(140.0);
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    self.file_pane(ui, pane_w, PaneSide::Left);
                    self.transfer_arrows(ui, arrows_w);
                    self.file_pane(ui, pane_w, PaneSide::Right);
                    self.preview_pane(ui, preview_w);
                });
            },
        );

        ui.add_space(8.0);
        self.transfer_queue_panel(ui, queue_h);
    }

    fn toolbar(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            if tool_button(ui, "←").clicked() {
                self.active_pane_mut().go_back();
            }
            if tool_button(ui, "→").clicked() {
                self.active_pane_mut().go_forward();
            }
            if tool_button(ui, "↑").clicked() {
                self.active_pane_mut().go_up();
            }
            ui.add_space(4.0);
            if tool_button(ui, "New").clicked() {
                self.new_item = Some(NewItemForm {
                    name: String::new(),
                    is_folder: true,
                    side: self.active_pane,
                });
            }
            if tool_button(ui, "Upload").clicked() {
                self.upload_action();
            }
            if tool_button(ui, "Download").clicked() {
                self.download_action();
            }
            if tool_button(ui, "Share").clicked() {
                self.share_action();
            }
            if tool_button(ui, "Copy").clicked() {
                self.copy_selected(self.active_pane, false);
            }
            if tool_button(ui, "Move").clicked() {
                self.copy_selected(self.active_pane, true);
            }
            if tool_button(ui, "Delete").clicked() {
                self.delete_selected(self.active_pane);
            }
        });
    }

    fn file_pane(&mut self, ui: &mut Ui, width: f32, side: PaneSide) {
        let height = ui.available_height();
        let entries = self.pane(side).entries().to_vec();
        let selected = self.pane(side).selected;
        let path = self.pane(side).display_path();
        let is_active = self.active_pane == side;
        let stroke_color = if is_active {
            palette().accent
        } else {
            palette().border
        };
        let title = match side {
            PaneSide::Left => "This PC".to_owned(),
            PaneSide::Right => self.right_service.label().to_owned(),
        };
        let service = match side {
            PaneSide::Left => None,
            PaneSide::Right => Some(self.right_service),
        };
        let content_w = (width - 76.0).max(70.0);
        let name_w = content_w * 0.42;
        let modified_w = content_w * 0.24;
        let kind_w = content_w * 0.20;
        let size_w = content_w * 0.14;
        let mut select_idx: Option<usize> = None;
        let mut open_idx: Option<usize> = None;

        egui::Frame::new()
            .fill(palette().panel_bg)
            .stroke(Stroke::new(if is_active { 1.5 } else { 1.0 }, stroke_color))
            .corner_radius(12)
            .inner_margin(egui::Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.set_width((width - 20.0).max(80.0));
                    ui.set_min_height((height - 16.0).max(120.0));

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
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&path).size(10.5).color(palette().text),
                                    )
                                    .truncate(),
                                );
                            });
                        });
                    ui.add_space(4.0);

                    let scroll_id = match side {
                        PaneSide::Left => "left_files_scroll",
                        PaneSide::Right => "right_files_scroll",
                    };
                    egui::ScrollArea::vertical()
                        .id_salt(scroll_id)
                        .max_height((height - 84.0).max(60.0))
                        .show(ui, |ui| {
                            if entries.is_empty() {
                                ui.add_space(24.0);
                                ui.label(
                                    RichText::new("This folder is empty")
                                        .size(10.5)
                                        .color(palette().muted),
                                );
                                return;
                            }
                            ui.horizontal(|ui| {
                                ui.add_space(24.0);
                                cell(
                                    ui,
                                    name_w,
                                    RichText::new("Name").size(10.5).color(palette().muted),
                                );
                                cell(
                                    ui,
                                    modified_w,
                                    RichText::new("Date modified")
                                        .size(10.5)
                                        .color(palette().muted),
                                );
                                cell(
                                    ui,
                                    kind_w,
                                    RichText::new("Type").size(10.5).color(palette().muted),
                                );
                                cell(
                                    ui,
                                    size_w,
                                    RichText::new("Size").size(10.5).color(palette().muted),
                                );
                            });
                            ui.separator();

                            for (idx, entry) in entries.iter().enumerate() {
                                let bg = if selected == Some(idx) {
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
                                            if entry.is_dir {
                                                folder_icon(ui);
                                            } else {
                                                badge(
                                                    ui,
                                                    entry.file_type.letter(),
                                                    entry.file_type.color(),
                                                    palette().white,
                                                    16.0,
                                                );
                                            }
                                            cell(
                                                ui,
                                                name_w,
                                                RichText::new(&entry.name)
                                                    .size(11.0)
                                                    .color(palette().text),
                                            );
                                            cell(
                                                ui,
                                                modified_w,
                                                RichText::new(&entry.modified)
                                                    .size(10.0)
                                                    .color(palette().muted),
                                            );
                                            cell(
                                                ui,
                                                kind_w,
                                                RichText::new(&entry.kind)
                                                    .size(10.0)
                                                    .color(palette().muted),
                                            );
                                            cell(
                                                ui,
                                                size_w,
                                                RichText::new(&entry.size)
                                                    .size(10.0)
                                                    .color(palette().muted),
                                            );
                                        });
                                    });
                                let resp = row.response.interact(Sense::click());
                                if resp.clicked() {
                                    select_idx = Some(idx);
                                }
                                if resp.double_clicked() {
                                    open_idx = Some(idx);
                                }
                            }
                        });
                });
            });

        if select_idx.is_some() {
            self.active_pane = side;
        }
        if let Some(idx) = open_idx {
            self.open_entry(side, idx);
        } else if let Some(idx) = select_idx {
            self.pane_mut(side).selected = Some(idx);
        }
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
                if ui.add_sized(egui::vec2(30.0, 30.0), send).clicked() {
                    self.queue_transfer(PaneSide::Left);
                }
                ui.add_space(6.0);
                let receive =
                    egui::Button::new(RichText::new("←").size(16.0).color(palette().text))
                        .fill(palette().card_bg)
                        .stroke(Stroke::new(1.0, palette().border))
                        .corner_radius(8);
                if ui.add_sized(egui::vec2(30.0, 30.0), receive).clicked() {
                    self.queue_transfer(PaneSide::Right);
                }
            },
        );
    }

    fn preview_pane(&mut self, ui: &mut Ui, width: f32) {
        let height = ui.available_height();
        let selected = self.preview_selection();
        let location = selected
            .as_ref()
            .map(|(side, _)| {
                format!(
                    "{} - {}",
                    endpoint_label(self.endpoint_for(*side)),
                    self.pane(*side).display_path()
                )
            })
            .unwrap_or_default();
        let mut action: Option<PreviewAction> = None;

        egui::Frame::new()
            .fill(palette().panel_bg)
            .stroke(Stroke::new(1.0, palette().border))
            .corner_radius(12)
            .inner_margin(egui::Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.set_width((width - 20.0).max(80.0));
                    ui.set_min_height((height - 16.0).max(120.0));
                    egui::ScrollArea::vertical()
                        .id_salt("preview_scroll")
                        .max_height((height - 16.0).max(80.0))
                        .show(ui, |ui| {
                            paint_landscape(ui);
                            ui.add_space(6.0);

                            if let Some((_, entry)) = &selected {
                                ui.horizontal(|ui| {
                                    if entry.is_dir {
                                        folder_icon(ui);
                                    } else {
                                        badge(
                                            ui,
                                            entry.file_type.letter(),
                                            entry.file_type.color(),
                                            palette().white,
                                            22.0,
                                        );
                                    }
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&entry.name)
                                                .size(12.0)
                                                .strong()
                                                .color(palette().text),
                                        )
                                        .truncate(),
                                    );
                                });
                            } else {
                                ui.label(
                                    RichText::new("No selection")
                                        .size(12.0)
                                        .strong()
                                        .color(palette().muted),
                                );
                            }
                            ui.add_space(4.0);

                            ui.horizontal_wrapped(|ui| {
                                for (i, name) in
                                    ["Details", "General", "History"].iter().enumerate()
                                {
                                    let selected_tab = self.preview_tab == i;
                                    let btn = egui::Button::new(
                                        RichText::new(*name)
                                            .size(10.5)
                                            .color(if selected_tab {
                                                palette().text
                                            } else {
                                                palette().muted
                                            })
                                            .strong(),
                                    )
                                    .fill(if selected_tab {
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

                            if let Some((_, entry)) = &selected {
                                match self.preview_tab {
                                    0 => {
                                        detail_row(ui, "Type:", &entry.kind);
                                        detail_row(ui, "Size:", &entry.size);
                                        detail_row(ui, "Location:", &location);
                                        detail_row(ui, "Modified:", &entry.modified);
                                    }
                                    1 => {
                                        detail_row(ui, "Format:", entry.file_type.kind_label());
                                        detail_row(ui, "Created:", "Mock provider metadata");
                                        detail_row(ui, "Versions:", "3");
                                    }
                                    _ => {
                                        detail_row(ui, "Uploaded:", &entry.modified);
                                        detail_row(ui, "Synced:", "Just now");
                                        detail_row(ui, "Devices:", "2");
                                    }
                                }
                            } else {
                                ui.label(
                                    RichText::new("Select a file to see its details.")
                                        .size(10.0)
                                        .color(palette().muted),
                                );
                            }
                            ui.add_space(6.0);
                            if selected.is_some() {
                                for (label, preview_action) in [
                                    ("Open", PreviewAction::Open),
                                    ("Share", PreviewAction::Share),
                                    ("Copy Link", PreviewAction::CopyLink),
                                    ("Download", PreviewAction::Download),
                                    ("Move To...", PreviewAction::Move),
                                    ("Delete", PreviewAction::Delete),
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
                                    {
                                        action = Some(preview_action);
                                    }
                                }
                            }
                        });
                });
            });

        if let (Some(action), Some((side, entry))) = (action, selected) {
            match action {
                PreviewAction::Open => {
                    if entry.is_dir {
                        if let Some(idx) = self.pane(side).selected {
                            self.open_entry(side, idx);
                        }
                    } else {
                        self.set_status(format!("Opened {} (mock preview)", entry.name));
                    }
                }
                PreviewAction::Share => {
                    self.new_link = Some(NewLinkForm {
                        file: entry.name,
                        shared_with: "Anyone with link".to_owned(),
                        permission: 0,
                        expires: 0,
                    });
                }
                PreviewAction::CopyLink => {
                    let link = format!("https://cloudall.link/s/{:06x}", self.next_id);
                    self.next_id += 1;
                    ui.ctx().copy_text(link.clone());
                    let message = format!("Link copied for {}", entry.name);
                    self.log_activity(ActivityKind::Info, message.clone());
                    self.set_status(message);
                }
                PreviewAction::Download => match side {
                    PaneSide::Right => {
                        self.queue_transfer(PaneSide::Right);
                    }
                    PaneSide::Left => self.set_status("File is already local"),
                },
                PreviewAction::Move => self.copy_selected(side, true),
                PreviewAction::Delete => self.delete_selected(side),
            }
        }
    }

    fn transfer_queue_panel(&mut self, ui: &mut Ui, height: f32) {
        let count = self.transfers.len();
        let mut cancel_all = false;
        let mut pause_all = false;
        let mut actions: Vec<(u64, TransferAction)> = Vec::new();

        egui::Frame::new()
            .fill(palette().panel_bg)
            .stroke(Stroke::new(1.0, palette().border))
            .corner_radius(12)
            .inner_margin(egui::Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_min_height((height - 16.0).max(80.0));
                let cols = transfer_columns(ui);

                ui.horizontal(|ui| {
                    badge(ui, "T", palette().accent, palette().white, 18.0);
                    ui.label(
                        RichText::new(format!("Transfer Queue ({count})"))
                            .size(12.5)
                            .strong()
                            .color(palette().text),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Cancel All").clicked() {
                            cancel_all = true;
                        }
                        if ui.small_button("Pause All").clicked() {
                            pause_all = true;
                        }
                    });
                });
                ui.add_space(2.0);
                transfer_header(ui, cols);
                ui.separator();

                if self.transfers.is_empty() {
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new("No active transfers")
                            .size(10.5)
                            .color(palette().muted),
                    );
                } else {
                    egui::ScrollArea::vertical()
                        .id_salt("file_transfer_scroll")
                        .max_height((height - 66.0).max(40.0))
                        .show(ui, |ui| {
                            for transfer in &self.transfers {
                                let action = transfer_row(ui, transfer, cols);
                                if !matches!(action, TransferAction::None) {
                                    actions.push((transfer.id, action));
                                }
                                ui.add_space(2.0);
                            }
                        });
                }
            });

        if cancel_all {
            self.cancel_all_transfers();
        }
        if pause_all {
            self.toggle_pause_all();
        }
        for (id, action) in actions {
            self.apply_transfer_action(id, action);
        }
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

        let mut sync_all = false;
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!(
                    "{active_jobs} active jobs, {active_transfers} running transfers"
                ))
                .size(10.5)
                .color(palette().muted),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primary_button(ui, "Sync all").clicked() {
                    sync_all = true;
                }
            });
        });
        if sync_all {
            self.run_all_jobs();
        }
        ui.add_space(6.0);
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
                if self.transfers.is_empty() {
                    ui.label(
                        RichText::new("No active transfers.")
                            .size(10.5)
                            .color(palette().muted),
                    );
                    return;
                }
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
                                    RichText::new(transfer.name.as_str())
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
                                RichText::new(job.name.as_str())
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
                            RichText::new(job.schedule.as_str())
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
                            ui.label(
                                RichText::new(job.last_run.as_str())
                                    .size(9.5)
                                    .color(palette().muted),
                            );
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
        let mut new_job = false;
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("{active} of {total} jobs active"))
                    .size(11.0)
                    .color(palette().muted),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primary_button(ui, "+ New Job").clicked() {
                    new_job = true;
                }
            });
        });
        if new_job {
            self.new_job = Some(NewJobForm {
                name: String::new(),
                source: "C:\\Users\\User\\Documents".to_owned(),
                service: Service::GoogleDrive,
                schedule: 1,
            });
        }
        ui.add_space(8.0);

        let mut run_idx: Option<usize> = None;
        let mut delete_idx: Option<usize> = None;
        let mut toggle: Option<(bool, String)> = None;
        section_card(ui, "All sync jobs", |ui| {
            if self.sync_jobs.is_empty() {
                ui.label(
                    RichText::new("No sync jobs yet. Create one to get started.")
                        .size(10.5)
                        .color(palette().muted),
                );
                return;
            }
            let avail = ui.available_width();
            let actions_w = 88.0;
            let status_w = 86.0;
            let dest_w = 100.0;
            let schedule_w = 68.0;
            let last_w = 86.0;
            let name_w = (avail * 0.17).max(96.0);
            let spacing_total = 6.0 * 8.0;
            let source_w = (avail
                - actions_w
                - status_w
                - dest_w
                - schedule_w
                - last_w
                - name_w
                - spacing_total)
                .max(80.0);
            egui::ScrollArea::horizontal()
                .id_salt("sync_jobs_scroll")
                .show(ui, |ui| {
                    egui::Grid::new("sync_jobs_grid")
                        .num_columns(7)
                        .spacing([8.0, 9.0])
                        .show(ui, |ui| {
                            for header in [
                                "Name",
                                "Source",
                                "Destination",
                                "Schedule",
                                "Last run",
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
                            for (idx, job) in self.sync_jobs.iter_mut().enumerate() {
                                file_cell(ui, job.name.as_str(), None, name_w);
                                cell(
                                    ui,
                                    source_w,
                                    RichText::new(job.source.as_str())
                                        .size(10.5)
                                        .color(palette().muted),
                                );
                                service_cell(ui, job.service, dest_w);
                                cell(
                                    ui,
                                    schedule_w,
                                    RichText::new(job.schedule.as_str())
                                        .size(10.5)
                                        .color(palette().text),
                                );
                                cell(
                                    ui,
                                    last_w,
                                    RichText::new(job.last_run.as_str())
                                        .size(10.0)
                                        .color(palette().muted),
                                );
                                ui.allocate_ui_with_layout(
                                    egui::vec2(status_w, 18.0),
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        ui.set_min_width(status_w);
                                        if job.active {
                                            ui.label(
                                                RichText::new("●").size(9.0).color(palette().green),
                                            );
                                        } else {
                                            ui.label(
                                                RichText::new("●").size(9.0).color(palette().amber),
                                            );
                                        }
                                        if ui
                                            .add(egui::Checkbox::new(&mut job.active, ""))
                                            .changed()
                                        {
                                            toggle = Some((job.active, job.name.clone()));
                                        }
                                    },
                                );
                                ui.allocate_ui_with_layout(
                                    egui::vec2(actions_w, 18.0),
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        ui.set_min_width(actions_w);
                                        if ui.small_button("Run").clicked() {
                                            run_idx = Some(idx);
                                        }
                                        if ui.small_button("Delete").clicked() {
                                            delete_idx = Some(idx);
                                        }
                                    },
                                );
                                ui.end_row();
                            }
                        });
                });
        });
        if let Some((active, name)) = toggle {
            let message = if active {
                format!("Sync job '{name}' enabled")
            } else {
                format!("Sync job '{name}' paused")
            };
            self.log_activity(ActivityKind::Info, message.clone());
            self.set_status(message);
        }
        if let Some(idx) = run_idx {
            self.start_job_now(idx);
        }
        if let Some(idx) = delete_idx {
            if idx < self.sync_jobs.len() {
                let job = self.sync_jobs.remove(idx);
                let message = format!("Sync job '{}' deleted", job.name);
                self.log_activity(ActivityKind::Warning, message.clone());
                self.set_status(message);
            }
        }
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
        let queued = self
            .transfers
            .iter()
            .filter(|transfer| transfer.status == TransferStatus::Queued)
            .count();
        let paused = self
            .transfers
            .iter()
            .filter(|transfer| transfer.status == TransferStatus::Paused)
            .count();
        let mut cancel_all = false;
        let mut pause_all = false;
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!(
                    "{running} running - {queued} queued - {paused} paused"
                ))
                .size(11.0)
                .color(palette().muted),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Cancel All").clicked() {
                    cancel_all = true;
                }
                let label = if paused > 0 {
                    "Resume All"
                } else {
                    "Pause All"
                };
                if ui.small_button(label).clicked() {
                    pause_all = true;
                }
            });
        });
        ui.add_space(8.0);

        let mut actions: Vec<(u64, TransferAction)> = Vec::new();
        section_card(ui, "Transfer queue", |ui| {
            let cols = transfer_columns(ui);
            transfer_header(ui, cols);
            ui.separator();
            if self.transfers.is_empty() {
                ui.add_space(8.0);
                ui.label(
                    RichText::new("No transfers in the queue.")
                        .size(10.5)
                        .color(palette().muted),
                );
                return;
            }
            for transfer in &self.transfers {
                let action = transfer_row(ui, transfer, cols);
                if !matches!(action, TransferAction::None) {
                    actions.push((transfer.id, action));
                }
                ui.add_space(3.0);
            }
        });
        if cancel_all {
            self.cancel_all_transfers();
        }
        if pause_all {
            self.toggle_pause_all();
        }
        for (id, action) in actions {
            self.apply_transfer_action(id, action);
        }
    }

    fn activity_ui(&mut self, ui: &mut Ui) {
        page_header(ui, "Activity", "Everything CloudAll has done recently.");
        let mut clear = false;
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
            ui.add_space(6.0);
            if ui.small_button("Clear log").clicked() {
                clear = true;
            }
        });
        if clear {
            self.activities.clear();
            self.set_status("Activity log cleared");
        }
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
        let mut new_link = false;
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("{active} active of {total} links"))
                    .size(11.0)
                    .color(palette().muted),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primary_button(ui, "+ New Link").clicked() {
                    new_link = true;
                }
            });
        });
        if new_link {
            self.share_action();
            if self.new_link.is_none() {
                self.new_link = Some(NewLinkForm {
                    file: String::new(),
                    shared_with: "Anyone with link".to_owned(),
                    permission: 0,
                    expires: 0,
                });
            }
        }
        ui.add_space(8.0);

        let mut toggle: Option<usize> = None;
        let mut delete_idx: Option<usize> = None;
        let mut copy_link: Option<(String, String)> = None;
        section_card(ui, "Shared links", |ui| {
            if self.shared_links.is_empty() {
                ui.label(
                    RichText::new("No shared links yet.")
                        .size(10.5)
                        .color(palette().muted),
                );
                return;
            }
            let avail = ui.available_width();
            let actions_w = 142.0;
            let status_w = 62.0;
            let expires_w = 62.0;
            let access_w = 52.0;
            let shared_w = (avail * 0.14).max(70.0);
            let file_w = (avail * 0.18).max(92.0);
            let link_w = (avail
                - actions_w
                - status_w
                - expires_w
                - access_w
                - shared_w
                - file_w
                - 6.0 * 8.0)
                .max(70.0);
            egui::ScrollArea::horizontal()
                .id_salt("shared_links_scroll")
                .show(ui, |ui| {
                    egui::Grid::new("shared_links_grid")
                        .num_columns(7)
                        .spacing([8.0, 9.0])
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
                                file_cell(ui, link.file.as_str(), Some(link.file_type), file_w);
                                cell(
                                    ui,
                                    link_w,
                                    RichText::new(link.url.as_str())
                                        .monospace()
                                        .size(10.0)
                                        .color(palette().accent),
                                );
                                cell(
                                    ui,
                                    shared_w,
                                    RichText::new(link.shared_with.as_str())
                                        .size(10.5)
                                        .color(palette().text),
                                );
                                cell(
                                    ui,
                                    access_w,
                                    RichText::new(link.permission.as_str())
                                        .size(10.5)
                                        .color(palette().muted),
                                );
                                cell(
                                    ui,
                                    expires_w,
                                    RichText::new(link.expires.as_str())
                                        .size(10.5)
                                        .color(palette().muted),
                                );
                                if link.active {
                                    ui.label(
                                        RichText::new("● Active").size(10.0).color(palette().green),
                                    );
                                } else {
                                    ui.label(
                                        RichText::new("● Expired")
                                            .size(10.0)
                                            .color(palette().amber),
                                    );
                                }
                                ui.allocate_ui_with_layout(
                                    egui::vec2(actions_w, 18.0),
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        ui.set_min_width(actions_w);
                                        if ui.small_button("Copy").clicked() {
                                            copy_link = Some((link.url.clone(), link.file.clone()));
                                        }
                                        let toggle_label =
                                            if link.active { "Revoke" } else { "Restore" };
                                        if ui.small_button(toggle_label).clicked() {
                                            toggle = Some(idx);
                                        }
                                        if ui.small_button("Del").clicked() {
                                            delete_idx = Some(idx);
                                        }
                                    },
                                );
                                ui.end_row();
                            }
                        });
                });
        });
        if let Some((url, file)) = copy_link {
            ui.ctx().copy_text(url);
            let message = format!("Copied link for {file}");
            self.log_activity(ActivityKind::Info, message.clone());
            self.set_status(message);
        }
        if let Some(idx) = toggle {
            if let Some(link) = self.shared_links.get_mut(idx) {
                link.active = !link.active;
                let message = if link.active {
                    format!("Link restored: {}", link.file)
                } else {
                    format!("Link revoked: {}", link.file)
                };
                self.log_activity(ActivityKind::Info, message.clone());
                self.set_status(message);
            }
        }
        if let Some(idx) = delete_idx {
            if idx < self.shared_links.len() {
                let link = self.shared_links.remove(idx);
                let message = format!("Link deleted: {}", link.file);
                self.log_activity(ActivityKind::Warning, message.clone());
                self.set_status(message);
            }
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
            self.create_snapshot();
        }
        ui.add_space(8.0);

        let mut restore_idx: Option<usize> = None;
        let mut delete_idx: Option<usize> = None;
        section_card(ui, "Restore points", |ui| {
            if self.snapshots.is_empty() {
                ui.label(
                    RichText::new("No snapshots yet.")
                        .size(10.5)
                        .color(palette().muted),
                );
                return;
            }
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
                                RichText::new(snap.name.as_str())
                                    .size(11.0)
                                    .strong()
                                    .color(palette().text),
                            );
                        });
                        ui.label(
                            RichText::new(snap.created.as_str())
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
                            ui.label(
                                RichText::new(snap.kind.as_str())
                                    .size(10.5)
                                    .color(palette().text),
                            );
                        });
                        ui.label(
                            RichText::new(snap.files.as_str())
                                .size(10.5)
                                .color(palette().text),
                        );
                        ui.label(
                            RichText::new(snap.size.as_str())
                                .size(10.5)
                                .color(palette().text),
                        );
                        ui.horizontal(|ui| {
                            if ui.small_button("Restore").clicked() {
                                restore_idx = Some(idx);
                            }
                            if ui.small_button("Delete").clicked() {
                                delete_idx = Some(idx);
                            }
                        });
                        ui.end_row();
                    }
                });
        });
        if let Some(idx) = restore_idx {
            self.restore_snapshot(idx);
        }
        if let Some(idx) = delete_idx {
            if idx < self.snapshots.len() {
                let snapshot = self.snapshots.remove(idx);
                let message = format!("Snapshot '{}' deleted", snapshot.name);
                self.log_activity(ActivityKind::Warning, message.clone());
                self.set_status(message);
            }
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

    fn sign_in_with_google(&mut self, ctx: &egui::Context) {
        if self.google_login.is_some() {
            self.set_status("Google sign-in is already in progress");
            return;
        }
        match self.start_google_auth(ctx) {
            Ok(waiting) => {
                self.google_login = Some(waiting);
                self.set_status("Waiting for Google sign-in in browser...");
            }
            Err(error) => {
                self.google_login_error = Some(error.clone());
                self.set_status(format!("Google sign-in failed: {error}"));
                self.log_activity(
                    ActivityKind::Warning,
                    format!("Google sign-in failed: {error}"),
                );
            }
        }
    }

    fn start_google_auth(&self, ctx: &egui::Context) -> Result<GoogleLoginWaiting, String> {
        let api = self.api_url.clone();
        let existing_gdrive = self.daemon_snapshot.lock().ok().and_then(|snapshot| {
            snapshot
                .remotes
                .iter()
                .find(|remote| remote.kind == "gdrive")
                .map(|remote| remote.id.clone())
        });
        let (remote_id, created) = match existing_gdrive {
            Some(id) => (id, false),
            None => {
                let response = api_post(
                    &format!("{api}/api/v1/remotes"),
                    &serde_json::json!({
                        "kind": "gdrive",
                        "display_name": "Google Drive"
                    }),
                )?;
                let id = response["remote_id"]
                    .as_str()
                    .ok_or_else(|| "daemon did not return a remote id".to_owned())?
                    .to_owned();
                (id, true)
            }
        };
        let started = match api_post(
            &format!("{api}/api/v1/remotes/{remote_id}/auth/start"),
            &serde_json::json!({}),
        ) {
            Ok(value) => value,
            Err(error) => {
                if created {
                    let _ = api_delete(&format!("{api}/api/v1/remotes/{remote_id}"));
                }
                return Err(error);
            }
        };
        let flow_id = started["flow_id"]
            .as_str()
            .ok_or_else(|| "daemon did not return an auth flow".to_owned())?
            .to_owned();
        let auth_url = started["auth_url"]
            .as_str()
            .ok_or_else(|| "daemon did not return a Google auth URL".to_owned())?
            .to_owned();
        if let Err(error) = webbrowser::open(&auth_url) {
            if created {
                let _ = api_delete(&format!("{api}/api/v1/remotes/{remote_id}"));
            }
            return Err(format!("could not open the default browser: {error}"));
        }

        let result: Arc<Mutex<Option<Result<(), String>>>> = Arc::new(Mutex::new(None));
        let result_thread = result.clone();
        let ctx_thread = ctx.clone();
        let api_thread = api.clone();
        let flow_thread = flow_id.clone();
        std::thread::Builder::new()
            .name("cloudall-gdrive-auth".to_owned())
            .spawn(move || {
                let deadline = Instant::now() + Duration::from_secs(300);
                loop {
                    if Instant::now() > deadline {
                        if let Ok(mut guard) = result_thread.lock() {
                            *guard = Some(Err("Google sign-in timed out".to_owned()));
                        }
                        ctx_thread.request_repaint();
                        break;
                    }
                    if let Ok(value) = api_get(&format!("{api_thread}/api/v1/auth/{flow_thread}")) {
                        match value["status"].as_str() {
                            Some("completed") => {
                                if let Ok(mut guard) = result_thread.lock() {
                                    *guard = Some(Ok(()));
                                }
                                ctx_thread.request_repaint();
                                break;
                            }
                            Some("failed") => {
                                let error = value["error"]
                                    .as_str()
                                    .unwrap_or("Google sign-in failed")
                                    .to_owned();
                                if let Ok(mut guard) = result_thread.lock() {
                                    *guard = Some(Err(error));
                                }
                                ctx_thread.request_repaint();
                                break;
                            }
                            _ => {}
                        }
                    }
                    std::thread::sleep(Duration::from_millis(500));
                }
            })
            .ok();

        Ok(GoogleLoginWaiting { result })
    }

    fn poll_google_login(&mut self, ctx: &egui::Context) {
        let outcome = self.google_login.as_ref().and_then(|waiting| {
            waiting
                .result
                .lock()
                .ok()
                .and_then(|mut guard| guard.take())
        });
        let Some(outcome) = outcome else {
            return;
        };
        self.google_login = None;
        match outcome {
            Ok(()) => {
                self.refresh_daemon_snapshot_now();
                self.set_status("Google Drive connected");
                self.log_activity(ActivityKind::Success, "Google Drive account connected");
            }
            Err(error) => {
                self.google_login_error = Some(error.clone());
                self.set_status(format!("Google Drive sign-in failed: {error}"));
                self.log_activity(
                    ActivityKind::Warning,
                    format!("Google Drive sign-in failed: {error}"),
                );
            }
        }
        ctx.request_repaint();
    }

    fn refresh_daemon_snapshot_now(&mut self) {
        let next = fetch_daemon_snapshot(&self.api_url);
        if let Ok(mut guard) = self.daemon_snapshot.lock() {
            *guard = next;
        }
    }

    fn google_login_error_dialog_ui(&mut self, ctx: &egui::Context) {
        if self.google_login_error.is_none() {
            return;
        }
        let mut open = true;
        let mut close = false;
        if let Some(message) = self.google_login_error.clone() {
            egui::Window::new("Google sign-in")
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.set_max_width(420.0);
                    ui.label(
                        RichText::new("Could not sign in with Google")
                            .size(11.5)
                            .strong()
                            .color(palette().text),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(message.as_str())
                            .size(10.0)
                            .color(palette().text),
                    );
                    ui.add_space(8.0);
                    if ui.button("OK").clicked() {
                        close = true;
                    }
                });
        }
        if close || !open {
            self.google_login_error = None;
        }
    }

    fn dialogs_ui(&mut self, ctx: &egui::Context) {
        self.poll_google_login(ctx);
        self.google_login_error_dialog_ui(ctx);
        self.new_item_dialog_ui(ctx);
        self.new_job_dialog_ui(ctx);
        self.new_link_dialog_ui(ctx);
    }
    fn new_item_dialog_ui(&mut self, ctx: &egui::Context) {
        if self.new_item.is_none() {
            return;
        }
        let target = match self.new_item.as_ref().map(|form| form.side) {
            Some(PaneSide::Left) => "Local".to_owned(),
            _ => self.right_service.label().to_owned(),
        };
        let mut open = true;
        let mut submit = false;
        let mut cancel = false;
        if let Some(form) = self.new_item.as_mut() {
            egui::Window::new("New item")
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.label(
                        RichText::new(format!("Create in {target}"))
                            .size(10.5)
                            .color(palette().muted),
                    );
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut form.is_folder, true, "Folder");
                        ui.selectable_value(&mut form.is_folder, false, "File");
                    });
                    ui.add_space(4.0);
                    let hint = if form.is_folder {
                        "Folder name"
                    } else {
                        "File name (e.g. Report.pdf)"
                    };
                    ui.add_sized(
                        [280.0, 26.0],
                        egui::TextEdit::singleline(&mut form.name).hint_text(hint),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if primary_button(ui, "Create").clicked() {
                            submit = true;
                        }
                        if ui.button("Cancel").clicked() {
                            cancel = true;
                        }
                    });
                });
        }
        if submit {
            let valid = self
                .new_item
                .as_ref()
                .is_some_and(|form| !form.name.trim().is_empty());
            if valid {
                if let Some(form) = self.new_item.take() {
                    self.create_item(form);
                }
            } else {
                self.set_status("Name cannot be empty");
            }
        } else if cancel || !open {
            self.new_item = None;
        }
    }

    fn new_job_dialog_ui(&mut self, ctx: &egui::Context) {
        if self.new_job.is_none() {
            return;
        }
        let mut open = true;
        let mut submit = false;
        let mut cancel = false;
        if let Some(form) = self.new_job.as_mut() {
            egui::Window::new("New sync job")
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
                .open(&mut open)
                .show(ctx, |ui| {
                    egui::Grid::new("new_job_grid")
                        .num_columns(2)
                        .spacing([10.0, 8.0])
                        .show(ui, |ui| {
                            ui.label(RichText::new("Name").size(10.5).color(palette().muted));
                            ui.add_sized(
                                [240.0, 26.0],
                                egui::TextEdit::singleline(&mut form.name)
                                    .hint_text("Projects Backup"),
                            );
                            ui.end_row();
                            ui.label(
                                RichText::new("Source folder")
                                    .size(10.5)
                                    .color(palette().muted),
                            );
                            ui.add_sized(
                                [240.0, 26.0],
                                egui::TextEdit::singleline(&mut form.source),
                            );
                            ui.end_row();
                            ui.label(
                                RichText::new("Destination")
                                    .size(10.5)
                                    .color(palette().muted),
                            );
                            egui::ComboBox::from_id_salt("new_job_service")
                                .width(240.0)
                                .selected_text(form.service.label())
                                .show_ui(ui, |ui| {
                                    for service in Service::ALL {
                                        ui.selectable_value(
                                            &mut form.service,
                                            service,
                                            service.label(),
                                        );
                                    }
                                });
                            ui.end_row();
                            ui.label(RichText::new("Schedule").size(10.5).color(palette().muted));
                            egui::ComboBox::from_id_salt("new_job_schedule")
                                .width(240.0)
                                .selected_text(SCHEDULES[form.schedule.min(SCHEDULES.len() - 1)])
                                .show_ui(ui, |ui| {
                                    for (idx, label) in SCHEDULES.iter().enumerate() {
                                        ui.selectable_value(&mut form.schedule, idx, *label);
                                    }
                                });
                            ui.end_row();
                        });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if primary_button(ui, "Create job").clicked() {
                            submit = true;
                        }
                        if ui.button("Cancel").clicked() {
                            cancel = true;
                        }
                    });
                });
        }
        if submit {
            let valid = self
                .new_job
                .as_ref()
                .is_some_and(|form| !form.name.trim().is_empty() && !form.source.trim().is_empty());
            if valid {
                if let Some(form) = self.new_job.take() {
                    self.create_job(form);
                }
            } else {
                self.set_status("Job name and source folder are required");
            }
        } else if cancel || !open {
            self.new_job = None;
        }
    }

    fn new_link_dialog_ui(&mut self, ctx: &egui::Context) {
        if self.new_link.is_none() {
            return;
        }
        let mut open = true;
        let mut submit = false;
        let mut cancel = false;
        if let Some(form) = self.new_link.as_mut() {
            egui::Window::new("New shared link")
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
                .open(&mut open)
                .show(ctx, |ui| {
                    egui::Grid::new("new_link_grid")
                        .num_columns(2)
                        .spacing([10.0, 8.0])
                        .show(ui, |ui| {
                            ui.label(RichText::new("File").size(10.5).color(palette().muted));
                            ui.add_sized(
                                [240.0, 26.0],
                                egui::TextEdit::singleline(&mut form.file)
                                    .hint_text("Project Plan.xlsx"),
                            );
                            ui.end_row();
                            ui.label(
                                RichText::new("Shared with")
                                    .size(10.5)
                                    .color(palette().muted),
                            );
                            ui.add_sized(
                                [240.0, 26.0],
                                egui::TextEdit::singleline(&mut form.shared_with),
                            );
                            ui.end_row();
                            ui.label(
                                RichText::new("Permission")
                                    .size(10.5)
                                    .color(palette().muted),
                            );
                            egui::ComboBox::from_id_salt("new_link_permission")
                                .width(240.0)
                                .selected_text(
                                    LINK_PERMISSIONS
                                        [form.permission.min(LINK_PERMISSIONS.len() - 1)],
                                )
                                .show_ui(ui, |ui| {
                                    for (idx, label) in LINK_PERMISSIONS.iter().enumerate() {
                                        ui.selectable_value(&mut form.permission, idx, *label);
                                    }
                                });
                            ui.end_row();
                            ui.label(RichText::new("Expires").size(10.5).color(palette().muted));
                            egui::ComboBox::from_id_salt("new_link_expires")
                                .width(240.0)
                                .selected_text(
                                    LINK_EXPIRIES[form.expires.min(LINK_EXPIRIES.len() - 1)],
                                )
                                .show_ui(ui, |ui| {
                                    for (idx, label) in LINK_EXPIRIES.iter().enumerate() {
                                        ui.selectable_value(&mut form.expires, idx, *label);
                                    }
                                });
                            ui.end_row();
                        });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if primary_button(ui, "Create link").clicked() {
                            submit = true;
                        }
                        if ui.button("Cancel").clicked() {
                            cancel = true;
                        }
                    });
                });
        }
        if submit {
            let valid = self
                .new_link
                .as_ref()
                .is_some_and(|form| !form.file.trim().is_empty());
            if valid {
                if let Some(form) = self.new_link.take() {
                    self.create_link(form);
                }
            } else {
                self.set_status("Choose a file to share");
            }
        } else if cancel || !open {
            self.new_link = None;
        }
    }

    fn search_results_ui(&mut self, ctx: &egui::Context) {
        if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            self.search_query.clear();
            self.search_rect = None;
        }
        let query = self.search_query.trim().to_lowercase();
        if query.is_empty() {
            return;
        }
        let Some(rect) = self.search_rect else {
            return;
        };

        let mut hits: Vec<SearchHit> = Vec::new();
        let mut local_hits = Vec::new();
        collect_file_hits(&self.left.root, &mut Vec::new(), &query, &mut local_hits, 6);
        for (name, path, idx) in local_hits {
            hits.push(SearchHit {
                label: name,
                detail: "Local".to_owned(),
                nav: Nav::FileManager,
                file: Some((Endpoint::Local, path, idx)),
            });
        }
        for service in Service::ALL {
            let mut cloud_hits = Vec::new();
            collect_file_hits(
                &self.clouds[service.index()].root,
                &mut Vec::new(),
                &query,
                &mut cloud_hits,
                6,
            );
            for (name, path, idx) in cloud_hits {
                hits.push(SearchHit {
                    label: name,
                    detail: service.label().to_owned(),
                    nav: Nav::FileManager,
                    file: Some((Endpoint::Service(service), path, idx)),
                });
            }
        }
        for job in &self.sync_jobs {
            if job.name.to_lowercase().contains(&query) {
                hits.push(SearchHit {
                    label: job.name.clone(),
                    detail: format!("Sync job - {}", job.service.label()),
                    nav: Nav::SyncJobs,
                    file: None,
                });
            }
        }
        for link in &self.shared_links {
            if link.file.to_lowercase().contains(&query) {
                hits.push(SearchHit {
                    label: link.file.clone(),
                    detail: "Shared link".to_owned(),
                    nav: Nav::SharedLinks,
                    file: None,
                });
            }
        }
        for snapshot in &self.snapshots {
            if snapshot.name.to_lowercase().contains(&query) {
                hits.push(SearchHit {
                    label: snapshot.name.clone(),
                    detail: "Snapshot".to_owned(),
                    nav: Nav::Snapshots,
                    file: None,
                });
            }
        }
        hits.truncate(16);

        let mut picked: Option<SearchHit> = None;
        egui::Area::new(egui::Id::unique("search_results"))
            .order(egui::Order::Foreground)
            .fixed_pos(egui::pos2(rect.left(), rect.bottom() + 4.0))
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(palette().panel_bg)
                    .stroke(Stroke::new(1.0, palette().border))
                    .corner_radius(8)
                    .inner_margin(egui::Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.set_width(rect.width().max(260.0));
                        if hits.is_empty() {
                            ui.label(
                                RichText::new("No matching files, jobs, links, or snapshots")
                                    .size(10.5)
                                    .color(palette().muted),
                            );
                        }
                        for hit in &hits {
                            let text = format!("{}  -  {}", hit.label, hit.detail);
                            let btn = egui::Button::new(
                                RichText::new(text).size(10.5).color(palette().text),
                            )
                            .fill(Color32::TRANSPARENT)
                            .stroke(Stroke::NONE);
                            if ui
                                .add_sized(egui::vec2(ui.available_width(), 24.0), btn)
                                .clicked()
                            {
                                picked = Some(hit.clone());
                            }
                        }
                    });
            });

        if let Some(hit) = picked {
            self.nav = hit.nav;
            if let Some((endpoint, path, idx)) = hit.file {
                match endpoint {
                    Endpoint::Local => {
                        self.left.path = path;
                        self.left.selected = Some(idx);
                        self.active_pane = PaneSide::Left;
                    }
                    Endpoint::Service(service) => {
                        self.right_service = service;
                        self.clouds[service.index()].path = path;
                        self.clouds[service.index()].selected = Some(idx);
                        self.active_pane = PaneSide::Right;
                    }
                }
            }
            self.set_status(format!("Found {}", hit.label));
            self.search_query.clear();
            self.search_rect = None;
        }
    }
}

impl eframe::App for CloudAllApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.tick_transfers(&ctx);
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
        self.dialogs_ui(&ctx);
        self.search_results_ui(&ctx);
    }
}

fn file(name: &str, size: &str, kind: &str, modified: &str, file_type: FileType) -> FileEntry {
    FileEntry {
        name: name.to_owned(),
        size: size.to_owned(),
        kind: kind.to_owned(),
        modified: modified.to_owned(),
        file_type,
        is_dir: false,
        children: Vec::new(),
    }
}

fn dir(name: &str, modified: &str, children: Vec<FileEntry>) -> FileEntry {
    FileEntry {
        name: name.to_owned(),
        size: "-".to_owned(),
        kind: "File folder".to_owned(),
        modified: modified.to_owned(),
        file_type: FileType::Xlsx,
        is_dir: true,
        children,
    }
}

fn initial_local() -> FilePaneState {
    let root = dir(
        "This PC",
        "",
        vec![
            dir(
                "Projects",
                "12/12/2026 10:24 AM",
                vec![
                    file(
                        "Project Plan.xlsx",
                        "412 KB",
                        "XLSX File",
                        "12/12/2026 09:40 AM",
                        FileType::Xlsx,
                    ),
                    file(
                        "Budget.xlsx",
                        "256 KB",
                        "XLSX File",
                        "12/11/2026 06:12 PM",
                        FileType::Xlsx,
                    ),
                    dir(
                        "Designs",
                        "12/10/2026 02:20 PM",
                        vec![
                            file(
                                "Logo.psd",
                                "8.4 MB",
                                "PSD File",
                                "12/10/2026 02:20 PM",
                                FileType::Psd,
                            ),
                            file(
                                "Banner.jpg",
                                "1.6 MB",
                                "JPG File",
                                "12/09/2026 11:05 AM",
                                FileType::Jpg,
                            ),
                        ],
                    ),
                ],
            ),
            dir(
                "Photos",
                "12/10/2026 08:15 PM",
                vec![
                    file(
                        "Family Photo.jpg",
                        "2.8 MB",
                        "JPG File",
                        "12/10/2026 08:15 PM",
                        FileType::Jpg,
                    ),
                    file(
                        "Landscape Wallpaper.jpg",
                        "4.2 MB",
                        "JPG File",
                        "12/09/2026 07:30 PM",
                        FileType::Jpg,
                    ),
                ],
            ),
            dir(
                "Work",
                "12/09/2026 11:20 AM",
                vec![
                    file(
                        "Presentation.pptx",
                        "3.1 MB",
                        "PPTX File",
                        "12/09/2026 11:20 AM",
                        FileType::Pptx,
                    ),
                    file(
                        "Invoice_2026.pdf",
                        "245 KB",
                        "PDF File",
                        "12/08/2026 03:10 PM",
                        FileType::Pdf,
                    ),
                    file(
                        "Notes.txt",
                        "12 KB",
                        "Text Document",
                        "12/07/2026 09:00 AM",
                        FileType::Txt,
                    ),
                ],
            ),
            dir(
                "Downloads",
                "12/08/2026 07:45 PM",
                vec![
                    file(
                        "Readme.md",
                        "8 KB",
                        "MD File",
                        "12/08/2026 07:45 PM",
                        FileType::Md,
                    ),
                    file(
                        "Backup.zip",
                        "46.5 MB",
                        "Archive",
                        "12/06/2026 05:40 PM",
                        FileType::Zip,
                    ),
                ],
            ),
            file(
                "Project Plan.xlsx",
                "412 KB",
                "XLSX File",
                "12/12/2026 09:40 AM",
                FileType::Xlsx,
            ),
            file(
                "Budget.xlsx",
                "256 KB",
                "XLSX File",
                "12/11/2026 06:12 PM",
                FileType::Xlsx,
            ),
            file(
                "Notes.txt",
                "12 KB",
                "Text Document",
                "12/10/2026 01:37 PM",
                FileType::Txt,
            ),
            file(
                "Readme.md",
                "8 KB",
                "MD File",
                "12/09/2026 05:20 PM",
                FileType::Md,
            ),
            file(
                "Presentation.pptx",
                "3.1 MB",
                "PPTX File",
                "12/08/2026 04:18 PM",
                FileType::Pptx,
            ),
        ],
    );
    FilePaneState::new(root, "C:\\Users\\User\\Documents")
}

fn initial_cloud(service: Service) -> FilePaneState {
    let (base_path, root) = match service {
        Service::GoogleDrive => {
            let root = dir(
                "Google Drive",
                "",
                vec![
                    dir(
                        "Projects",
                        "Today, 09:55 AM",
                        vec![
                            file(
                                "Project Plan.xlsx",
                                "412 KB",
                                "XLSX File",
                                "Today, 09:40 AM",
                                FileType::Xlsx,
                            ),
                            file(
                                "Budget.xlsx",
                                "256 KB",
                                "XLSX File",
                                "Today, 09:20 AM",
                                FileType::Xlsx,
                            ),
                        ],
                    ),
                    dir(
                        "Photos",
                        "Yesterday, 05:20 PM",
                        vec![
                            file(
                                "Family Photo.jpg",
                                "2.8 MB",
                                "JPG File",
                                "Yesterday, 06:10 PM",
                                FileType::Jpg,
                            ),
                            file(
                                "Landscape Wallpaper.jpg",
                                "4.2 MB",
                                "JPG File",
                                "Yesterday, 05:20 PM",
                                FileType::Jpg,
                            ),
                        ],
                    ),
                    dir(
                        "Work",
                        "Dec 10, 2026",
                        vec![
                            file(
                                "Presentation.pptx",
                                "3.1 MB",
                                "PPTX File",
                                "Dec 10, 2026",
                                FileType::Pptx,
                            ),
                            file(
                                "Invoice_2026.pdf",
                                "245 KB",
                                "PDF File",
                                "Dec 09, 2026",
                                FileType::Pdf,
                            ),
                        ],
                    ),
                    file(
                        "Project Plan.xlsx",
                        "412 KB",
                        "XLSX File",
                        "Today, 09:40 AM",
                        FileType::Xlsx,
                    ),
                    file(
                        "Family Photo.jpg",
                        "2.8 MB",
                        "JPG File",
                        "Yesterday, 06:10 PM",
                        FileType::Jpg,
                    ),
                    file(
                        "Design Mockup.psd",
                        "12.5 MB",
                        "PSD File",
                        "Dec 09, 2026",
                        FileType::Psd,
                    ),
                    file(
                        "Notes.txt",
                        "12 KB",
                        "Text Document",
                        "Dec 09, 2026",
                        FileType::Txt,
                    ),
                    file(
                        "Invoice_2026.pdf",
                        "245 KB",
                        "PDF File",
                        "Dec 08, 2026",
                        FileType::Pdf,
                    ),
                ],
            );
            ("My Drive", root)
        }
        Service::OneDrive => {
            let root = dir(
                "OneDrive",
                "",
                vec![
                    dir(
                        "Documents",
                        "Today, 08:15 AM",
                        vec![
                            file(
                                "Notes.txt",
                                "12 KB",
                                "Text Document",
                                "Today, 08:15 AM",
                                FileType::Txt,
                            ),
                            file(
                                "Invoice_2026.pdf",
                                "245 KB",
                                "PDF File",
                                "Yesterday, 04:20 PM",
                                FileType::Pdf,
                            ),
                        ],
                    ),
                    dir(
                        "Pictures",
                        "Yesterday, 07:40 PM",
                        vec![file(
                            "Family Photo.jpg",
                            "2.8 MB",
                            "JPG File",
                            "Yesterday, 07:40 PM",
                            FileType::Jpg,
                        )],
                    ),
                    file(
                        "Family Video.mp4",
                        "48.0 MB",
                        "MP4 Video",
                        "Today, 08:15 AM",
                        FileType::Mp4,
                    ),
                    file(
                        "Design Mockup.psd",
                        "12.5 MB",
                        "PSD File",
                        "Yesterday, 02:30 PM",
                        FileType::Psd,
                    ),
                    file(
                        "Notes.txt",
                        "12 KB",
                        "Text Document",
                        "Dec 09, 2026",
                        FileType::Txt,
                    ),
                    file(
                        "Invoice_2026.pdf",
                        "245 KB",
                        "PDF File",
                        "Dec 08, 2026",
                        FileType::Pdf,
                    ),
                ],
            );
            ("OneDrive > Files", root)
        }
        Service::ICloud => {
            let root = dir(
                "iCloud Drive",
                "",
                vec![
                    dir(
                        "Documents",
                        "Today, 03:00 AM",
                        vec![
                            file(
                                "Budget.xlsx",
                                "256 KB",
                                "XLSX File",
                                "Today, 03:00 AM",
                                FileType::Xlsx,
                            ),
                            file(
                                "Notes.txt",
                                "12 KB",
                                "Text Document",
                                "Yesterday, 09:10 AM",
                                FileType::Txt,
                            ),
                        ],
                    ),
                    dir(
                        "Photos",
                        "Yesterday, 06:10 PM",
                        vec![file(
                            "Family Photo.jpg",
                            "2.8 MB",
                            "JPG File",
                            "Yesterday, 06:10 PM",
                            FileType::Jpg,
                        )],
                    ),
                    file(
                        "Family Photo.jpg",
                        "2.8 MB",
                        "JPG File",
                        "Yesterday, 06:10 PM",
                        FileType::Jpg,
                    ),
                    file(
                        "Notes.txt",
                        "12 KB",
                        "Text Document",
                        "Dec 09, 2026",
                        FileType::Txt,
                    ),
                    file(
                        "Budget.xlsx",
                        "256 KB",
                        "XLSX File",
                        "Dec 08, 2026",
                        FileType::Xlsx,
                    ),
                ],
            );
            ("iCloud Drive", root)
        }
    };
    let mut state = FilePaneState::new(root, base_path);
    if service == Service::GoogleDrive {
        state.selected = state
            .entries()
            .iter()
            .position(|entry| entry.name == "Project Plan.xlsx");
    } else {
        state.selected = state.entries().iter().position(|entry| !entry.is_dir);
    }
    state
}

fn initial_transfers() -> Vec<Transfer> {
    vec![
        Transfer {
            id: 1,
            name: "Landscape Wallpaper.jpg".to_owned(),
            from: Endpoint::Service(Service::GoogleDrive),
            to: Endpoint::Service(Service::OneDrive),
            progress: 0.78,
            total_bytes: 4_200_000,
            speed_bps: 1.6 * 1_048_576.0,
            color: ThemeColor::Accent,
            file_type: FileType::Jpg,
            status: TransferStatus::Transferring,
            delivery: None,
        },
        Transfer {
            id: 2,
            name: "Family Video.mp4".to_owned(),
            from: Endpoint::Service(Service::OneDrive),
            to: Endpoint::Service(Service::ICloud),
            progress: 0.65,
            total_bytes: 48_000_000,
            speed_bps: 2.4 * 1_048_576.0,
            color: ThemeColor::Green,
            file_type: FileType::Mp4,
            status: TransferStatus::Transferring,
            delivery: None,
        },
        Transfer {
            id: 3,
            name: "Invoice_2026.pdf".to_owned(),
            from: Endpoint::Local,
            to: Endpoint::Service(Service::GoogleDrive),
            progress: 0.0,
            total_bytes: 245_000,
            speed_bps: 0.9 * 1_048_576.0,
            color: ThemeColor::Purple,
            file_type: FileType::Pdf,
            status: TransferStatus::Queued,
            delivery: None,
        },
    ]
}

fn initial_jobs() -> Vec<SyncJob> {
    vec![
        SyncJob {
            name: "Projects Backup".to_owned(),
            source: "C:\\Users\\User\\Documents\\Projects".to_owned(),
            service: Service::GoogleDrive,
            schedule: "Hourly".to_owned(),
            last_run: "Today, 10:24 AM".to_owned(),
            active: true,
        },
        SyncJob {
            name: "Photos Sync".to_owned(),
            source: "C:\\Users\\User\\Pictures".to_owned(),
            service: Service::OneDrive,
            schedule: "6 Hours".to_owned(),
            last_run: "Today, 08:15 AM".to_owned(),
            active: true,
        },
        SyncJob {
            name: "Documents to iCloud".to_owned(),
            source: "C:\\Users\\User\\Documents".to_owned(),
            service: Service::ICloud,
            schedule: "Daily".to_owned(),
            last_run: "Today, 03:00 AM".to_owned(),
            active: true,
        },
        SyncJob {
            name: "Desktop Sync".to_owned(),
            source: "C:\\Users\\User\\Desktop".to_owned(),
            service: Service::OneDrive,
            schedule: "On Change".to_owned(),
            last_run: "Today, 09:52 AM".to_owned(),
            active: true,
        },
        SyncJob {
            name: "Website Assets".to_owned(),
            source: "C:\\Users\\User\\Web".to_owned(),
            service: Service::GoogleDrive,
            schedule: "Daily".to_owned(),
            last_run: "Yesterday, 11:00 PM".to_owned(),
            active: false,
        },
    ]
}

fn initial_activities() -> Vec<Activity> {
    [
        (
            ActivityKind::Success,
            "Project Plan.xlsx uploaded to Google Drive",
            "Today, 10:24 AM",
        ),
        (
            ActivityKind::Info,
            "Design Mockup.psd downloaded from OneDrive",
            "Today, 09:50 AM",
        ),
        (
            ActivityKind::Success,
            "Family Photo.jpg synced with iCloud Drive",
            "Yesterday, 08:20 PM",
        ),
        (
            ActivityKind::Warning,
            "Some files skipped (unsupported type)",
            "Yesterday, 07:12 PM",
        ),
        (
            ActivityKind::Info,
            "Sync job 'Projects Backup' started",
            "Today, 10:00 AM",
        ),
        (
            ActivityKind::Success,
            "3 files moved from Local to Google Drive",
            "Today, 09:41 AM",
        ),
        (
            ActivityKind::Info,
            "Snapshot 'Daily snapshot' created",
            "Today, 03:00 AM",
        ),
        (
            ActivityKind::Warning,
            "iCloud Drive quota at 82%",
            "Yesterday, 06:00 PM",
        ),
        (
            ActivityKind::Success,
            "Transfer queue drained",
            "Yesterday, 04:30 PM",
        ),
        (
            ActivityKind::Info,
            "OAuth token refreshed for OneDrive",
            "Yesterday, 02:15 PM",
        ),
        (
            ActivityKind::Info,
            "Shared link created: Design Mockup.psd",
            "Dec 11, 2026 06:42 PM",
        ),
    ]
    .into_iter()
    .map(|(kind, text, time)| Activity {
        kind,
        text: text.to_owned(),
        time: time.to_owned(),
    })
    .collect()
}

fn initial_links() -> Vec<SharedLink> {
    [
        (
            "Project Plan.xlsx",
            FileType::Xlsx,
            "https://cloudall.link/s/8f3a2c",
            "Team (3 people)",
            "View",
            "Never",
            true,
        ),
        (
            "Family Photo.jpg",
            FileType::Jpg,
            "https://cloudall.link/s/1b7d9e",
            "Family",
            "View",
            "30 days",
            true,
        ),
        (
            "Design Mockup.psd",
            FileType::Psd,
            "https://cloudall.link/s/c42a10",
            "Client (1 person)",
            "Edit",
            "90 days",
            true,
        ),
        (
            "Budget.xlsx",
            FileType::Xlsx,
            "https://cloudall.link/s/77ab21",
            "Finance team",
            "View",
            "Never",
            true,
        ),
        (
            "Invoice_2026.pdf",
            FileType::Pdf,
            "https://cloudall.link/s/9e0f55",
            "Link expired",
            "View",
            "Expired",
            false,
        ),
    ]
    .into_iter()
    .map(
        |(file, file_type, url, shared_with, permission, expires, active)| SharedLink {
            file: file.to_owned(),
            file_type,
            url: url.to_owned(),
            shared_with: shared_with.to_owned(),
            permission: permission.to_owned(),
            expires: expires.to_owned(),
            active,
        },
    )
    .collect()
}

fn initial_snapshots() -> Vec<SnapshotEntry> {
    [
        (
            "Before cleanup",
            "Dec 12, 2026 10:15 AM",
            "2.4 GB",
            "18,204 files",
            "Manual",
        ),
        (
            "Daily snapshot",
            "Dec 12, 2026 03:00 AM",
            "2.3 GB",
            "18,190 files",
            "Automatic",
        ),
        (
            "After project sync",
            "Dec 11, 2026 06:40 PM",
            "2.3 GB",
            "18,150 files",
            "Manual",
        ),
        (
            "Daily snapshot",
            "Dec 11, 2026 03:00 AM",
            "2.2 GB",
            "18,002 files",
            "Automatic",
        ),
        (
            "Weekly snapshot",
            "Dec 08, 2026 03:00 AM",
            "2.1 GB",
            "17,800 files",
            "Automatic",
        ),
        (
            "Initial backup",
            "Dec 01, 2026 12:00 AM",
            "1.9 GB",
            "16,940 files",
            "Manual",
        ),
    ]
    .into_iter()
    .map(|(name, created, size, files, kind)| SnapshotEntry {
        name: name.to_owned(),
        created: created.to_owned(),
        size: size.to_owned(),
        files: files.to_owned(),
        kind: kind.to_owned(),
    })
    .collect()
}

fn parse_size(label: &str) -> Option<u64> {
    let mut parts = label.split_whitespace();
    let value: f64 = parts.next()?.parse().ok()?;
    let unit = parts.next().unwrap_or("B").to_uppercase();
    let factor = match unit.as_str() {
        "KB" => 1024.0,
        "MB" => 1024.0 * 1024.0,
        "GB" => 1024.0 * 1024.0 * 1024.0,
        _ => 1.0,
    };
    Some((value * factor) as u64)
}

fn format_speed(bytes_per_sec: f64) -> String {
    if bytes_per_sec >= 1_048_576.0 {
        format!("{:.1} MB/s", bytes_per_sec / 1_048_576.0)
    } else if bytes_per_sec >= 1024.0 {
        format!("{:.0} KB/s", bytes_per_sec / 1024.0)
    } else {
        format!("{:.0} B/s", bytes_per_sec)
    }
}

fn unique_name(children: &[FileEntry], name: &str) -> String {
    if !children.iter().any(|child| child.name == name) {
        return name.to_owned();
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((stem, ext)) if !ext.is_empty() => (stem, Some(ext)),
        _ => (name, None),
    };
    for n in 1.. {
        let candidate = match ext {
            Some(ext) => format!("{stem} ({n}).{ext}"),
            None => format!("{stem} ({n})"),
        };
        if !children.iter().any(|child| child.name == candidate) {
            return candidate;
        }
    }
    name.to_owned()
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
            RichText::new(activity.text.as_str())
                .size(10.5)
                .color(palette().text),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(activity.time.as_str())
                    .size(9.5)
                    .color(palette().muted),
            );
        });
    });
}

fn endpoint_label(endpoint: Endpoint) -> String {
    match endpoint {
        Endpoint::Local => "Local".to_owned(),
        Endpoint::Service(service) => service.label().to_owned(),
    }
}

fn first_file(node: &FileEntry) -> Option<FileEntry> {
    if !node.is_dir {
        return Some(node.clone());
    }
    for child in &node.children {
        if let Some(found) = first_file(child) {
            return Some(found);
        }
    }
    None
}

fn collect_file_hits(
    node: &FileEntry,
    path: &mut Vec<usize>,
    query: &str,
    out: &mut Vec<(String, Vec<usize>, usize)>,
    limit: usize,
) {
    for (idx, child) in node.children.iter().enumerate() {
        if out.len() >= limit {
            return;
        }
        if child.name.to_lowercase().contains(query) {
            out.push((child.name.clone(), path.clone(), idx));
        }
        if child.is_dir {
            path.push(idx);
            collect_file_hits(child, path, query, out, limit);
            path.pop();
        }
    }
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
    let w = (ui.available_width() - 270.0).max(240.0);
    TransferCols {
        name_w: (w * 0.30).max(40.0),
        from_w: (w * 0.15).max(24.0),
        to_w: (w * 0.17).max(28.0),
        progress_w: (w * 0.18).max(64.0),
        speed_w: (w * 0.10).max(26.0),
        eta_w: (w * 0.10).max(22.0),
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

fn transfer_row(ui: &mut Ui, transfer: &Transfer, cols: TransferCols) -> TransferAction {
    let mut action = TransferAction::None;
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
            RichText::new(transfer.name.as_str())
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
                    (cols.progress_w - 36.0).max(32.0),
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
            RichText::new(transfer.speed_label())
                .size(10.0)
                .color(palette().muted),
        );
        cell(
            ui,
            cols.eta_w,
            RichText::new(transfer.eta_label())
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
            TransferStatus::Paused => {
                ui.label(RichText::new("●").size(9.0).color(palette().muted));
                ui.label(RichText::new("Paused").size(10.0).color(palette().muted));
            }
        }
        let label = if transfer.status == TransferStatus::Paused {
            "Resume"
        } else {
            "Pause"
        };
        if ui.small_button(label).clicked() {
            action = TransferAction::TogglePause;
        }
        if ui.small_button("x").clicked() {
            action = TransferAction::Cancel;
        }
    });
    action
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

fn daemon_remote_row(ui: &mut Ui, remote: &DaemonRemote) -> bool {
    let (letter, color) = match remote.kind.as_str() {
        "gdrive" => ("G", palette().amber),
        "onedrive" => ("O", palette().accent),
        "s3" => ("S", palette().green),
        "sftp" | "smb" | "webdav" | "ftp" => ("N", palette().purple),
        _ => ("?", palette().muted),
    };
    let frame = egui::Frame::new()
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(6, 4))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                badge(ui, letter, color, palette().white, 22.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.add(
                        egui::Label::new(
                            RichText::new(remote.display_name.as_str())
                                .size(11.0)
                                .color(palette().text),
                        )
                        .truncate(),
                    );
                    let subtitle = if remote.connected {
                        remote
                            .account
                            .clone()
                            .unwrap_or_else(|| "Connected".to_owned())
                    } else if remote.kind == "gdrive" {
                        "Not signed in".to_owned()
                    } else {
                        "Disconnected".to_owned()
                    };
                    ui.add(
                        egui::Label::new(RichText::new(subtitle).size(9.0).color(
                            if remote.connected {
                                palette().muted
                            } else {
                                palette().amber
                            },
                        ))
                        .truncate(),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new("●").size(9.0).color(if remote.connected {
                        palette().green
                    } else {
                        palette().amber
                    }));
                });
            });
        });
    let resp = frame.response.interact(Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.clicked()
}

fn map_ureq_error(error: ureq::Error) -> String {
    match error {
        ureq::Error::Status(code, response) => {
            let body = response.into_string().unwrap_or_default();
            let message = serde_json::from_str::<serde_json::Value>(&body)
                .ok()
                .and_then(|value| value["error"].as_str().map(str::to_owned))
                .unwrap_or(body);
            if message.is_empty() {
                format!("daemon returned HTTP {code}")
            } else {
                format!("HTTP {code}: {message}")
            }
        }
        ureq::Error::Transport(error) => error.to_string(),
    }
}

fn api_get(url: &str) -> Result<serde_json::Value, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(10))
        .build();
    let response = agent.get(url).call().map_err(map_ureq_error)?;
    let body = response.into_string().map_err(|error| error.to_string())?;
    serde_json::from_str(&body).map_err(|error| format!("invalid daemon response: {error}"))
}

fn api_post(url: &str, body: &serde_json::Value) -> Result<serde_json::Value, String> {
    let payload = serde_json::to_string(body).map_err(|error| error.to_string())?;
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(10))
        .build();
    let response = agent
        .post(url)
        .set("content-type", "application/json")
        .send_string(&payload)
        .map_err(map_ureq_error)?;
    let text = response.into_string().map_err(|error| error.to_string())?;
    serde_json::from_str(&text).map_err(|error| format!("invalid daemon response: {error}"))
}

fn api_delete(url: &str) -> Result<(), String> {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(10))
        .build();
    agent.delete(url).call().map_err(map_ureq_error)?;
    Ok(())
}

fn fetch_daemon_snapshot(api_url: &str) -> DaemonSnapshot {
    let status = match api_get(&format!("{api_url}/api/v1/status")) {
        Ok(value) => {
            let state = value["overall_state"].as_str().unwrap_or("unknown");
            let pairs = value["pairs_count"].as_u64().unwrap_or(0);
            let remotes = value["remotes_count"].as_u64().unwrap_or(0);
            format!("daemon {state} - {pairs} pairs - {remotes} remotes")
        }
        Err(_) => "daemon offline".to_owned(),
    };
    let remotes = api_get(&format!("{api_url}/api/v1/remotes"))
        .ok()
        .and_then(|value| value["items"].as_array().cloned())
        .map(|items| {
            items
                .into_iter()
                .map(|item| DaemonRemote {
                    id: item["remote_id"].as_str().unwrap_or_default().to_owned(),
                    kind: item["kind"].as_str().unwrap_or_default().to_owned(),
                    display_name: item["display_name"].as_str().unwrap_or_default().to_owned(),
                    account: item["account"].as_str().map(str::to_owned),
                    connected: item["connected"].as_bool().unwrap_or(false),
                })
                .collect()
        })
        .unwrap_or_default();
    DaemonSnapshot { status, remotes }
}

fn file_cell(ui: &mut Ui, name: &str, file_type: Option<FileType>, width: f32) {
    ui.allocate_ui_with_layout(
        egui::vec2(width, 18.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_min_width(width);
            match file_type {
                None => folder_icon(ui),
                Some(file_type) => badge(
                    ui,
                    file_type.letter(),
                    file_type.color(),
                    palette().white,
                    16.0,
                ),
            }
            ui.add(
                egui::Label::new(
                    RichText::new(name)
                        .size(11.0)
                        .strong()
                        .color(palette().text),
                )
                .truncate(),
            );
        },
    );
}

fn service_cell(ui: &mut Ui, service: Service, width: f32) {
    ui.allocate_ui_with_layout(
        egui::vec2(width, 18.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_min_width(width);
            service_badge(ui, service, 16.0);
            ui.add(
                egui::Label::new(
                    RichText::new(service.label())
                        .size(10.0)
                        .color(palette().text),
                )
                .truncate(),
            );
        },
    );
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
        ui.add(egui::Label::new(RichText::new(value).size(10.0).color(palette().text)).truncate());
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
