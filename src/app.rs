//! The Paperlane application: window chrome, controls, sidebar, document canvas and dialogs.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use eframe::Storage;
use egui::scroll_area::ScrollBarVisibility;
use egui::text::{LayoutJob, TextFormat};
use egui::{
    Align, Align2, Color32, ColorImage, Context, CornerRadius, CursorIcon, Frame, Id, Key, Layout,
    Margin, Pos2, Rect, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, TextureId, Ui, UiBuilder,
    Vec2, ViewportCommand,
};
use hayro::hayro_syntax::{LoadPdfError, Pdf};
use serde::{Deserialize, Serialize};

use crate::pdf::{file_name_for_path, format_file_size, Document, PT_TO_PX};
use crate::printing::{self, PrintOutcome, PrintRequest};
use crate::search::{self, Hit, PageText};
use crate::theme::*;
use crate::updater::{self, UpdateManager, UpdatePhase};

const SAMPLE_PDF: &[u8] = include_bytes!("../assets/sample.pdf");
const SAMPLE_NAME: &str = "The Quiet Craft of Reading.pdf";
const RECENT_KEY: &str = "paperlane_recent_v1";
const BOOKMARKS_KEY: &str = "paperlane_bookmarks_v1";
const SIDEBAR_W: f32 = 270.0;
const FIND_H: f32 = 52.0;
const TOOLBAR_H: f32 = 66.0;
const STATUS_H: f32 = 34.0;
const COMPACT_TOP_H: f32 = 56.0;
/// When nothing is known about the phone's system bars (for example a desktop preview of the
/// phone layout), keep this much clear at the very top as a guess for a status bar.
const COMPACT_FALLBACK_TOP: f32 = 24.0;
const COMPACT_BOTTOM_H: f32 = 62.0;
const COMPACT_BREAKPOINT: f32 = 1100.0;
const PAGE_PAD_TOP: f32 = 22.0;
const PAGE_PAD_BOTTOM: f32 = 28.0;
const PAGE_PAD_X: f32 = 34.0;
const PAGE_GAP: f32 = 26.0;
const ZOOM_STEPS: [f32; 15] = [
    0.25, 0.33, 0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0,
];
const MIN_ZOOM: f32 = 0.25;
const MAX_ZOOM: f32 = 3.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FitMode {
    Free,
    FitWidth,
    FitPage,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ViewMode {
    Continuous,
    Single,
}

/// How far the device's own system chrome reaches into the window, in egui points, on each
/// side: the status bar, the camera cutout, gesture or navigation bars, rounded corners.
/// Android sends its real numbers through the JNI bridge; every other platform reports zeros
/// and the compact layout falls back to a small best-guess top margin.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
struct SafeArea {
    top: f32,
    left: f32,
    right: f32,
    bottom: f32,
}

impl SafeArea {
    /// True when any side is known; Android reports real numbers, other platforms zero.
    fn is_known(&self) -> bool {
        self.top > 0.0 || self.left > 0.0 || self.right > 0.0 || self.bottom > 0.0
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct RecentFile {
    path: PathBuf,
    name: String,
}

struct Toast {
    message: String,
    until: f64,
}

struct ErrorDialog {
    title: String,
    message: String,
}

struct PasswordPrompt {
    name: String,
    path: Option<PathBuf>,
    bytes: Vec<u8>,
    input: String,
    error: Option<String>,
    focus_requested: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PrintRange {
    All,
    Current,
    Custom,
}

struct PrintDialog {
    range: PrintRange,
    custom_from: String,
    custom_to: String,
    copies: u32,
    default_printer: Option<String>,
    error: Option<String>,
}

struct ScreenshotMode {
    path: PathBuf,
    frame: u32,
    requested: bool,
}

/// What the sidebar (or the phone sheet) is showing below its tab strip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SidebarTab {
    Pages,
    Bookmarks,
    Results,
}

/// Where the document canvas should scroll after a page or search-result jump.
#[derive(Clone, Copy, Debug, PartialEq)]
enum ScrollTarget {
    /// Align the top of a page with the top of the canvas.
    Page(usize),
    /// Bring a point on a page (fractions of the displayed page size) into view.
    Point {
        page: usize,
        x_frac: f32,
        y_frac: f32,
    },
}

/// A saved place in one document: the page and the label shown in the bookmarks list.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
struct Bookmark {
    page: usize,
    label: String,
}

pub struct StartupOptions {
    pub open_path: Option<PathBuf>,
    pub screenshot_path: Option<PathBuf>,
    pub open_print_dialog: bool,
    /// Force the phone-style single-column layout (used by `--phone` previews and Android).
    pub compact: bool,
    /// Open the pages sidebar/sheet on launch.
    pub open_pages: bool,
    /// Open the find bar on launch and search for this text.
    pub search: Option<String>,
    /// Start the launch search with "match case" turned on.
    pub search_case: bool,
    /// Open the bookmarks tab on launch.
    pub show_bookmarks: bool,
    /// Bookmarks to create on launch: zero-based page index and an optional label.
    pub bookmark_specs: Vec<(usize, Option<String>)>,
    /// Open the Updates dialog on launch and check GitHub straight away.
    pub open_update_dialog: bool,
    /// Quietly check GitHub for a newer release shortly after opening.
    pub enable_auto_update: bool,
}

impl Default for StartupOptions {
    fn default() -> Self {
        Self {
            open_path: None,
            screenshot_path: None,
            open_print_dialog: false,
            compact: false,
            open_pages: false,
            search: None,
            search_case: false,
            show_bookmarks: false,
            bookmark_specs: Vec::new(),
            open_update_dialog: false,
            enable_auto_update: true,
        }
    }
}

pub struct PaperlaneApp {
    doc: Option<Document>,
    page: usize,
    page_field: String,
    page_field_focused: bool,
    zoom: f32,
    fit_mode: FitMode,
    rotation: u16,
    sidebar_open: bool,
    sidebar_tab: SidebarTab,
    view_mode: ViewMode,
    pending_scroll: Option<ScrollTarget>,
    reveal_thumbnail: Option<usize>,
    generation: u64,
    recent: Vec<RecentFile>,
    last_dir: Option<PathBuf>,
    toast: Option<Toast>,
    error_dialog: Option<ErrorDialog>,
    password_prompt: Option<PasswordPrompt>,
    print_dialog: Option<PrintDialog>,
    owner_hwnd: isize,
    screenshot: Option<ScreenshotMode>,
    /// GitHub release checks, download and install hand-off.
    updater: UpdateManager,
    /// True while the window is narrow enough for the phone-style layout.
    compact: bool,
    /// Set by `--phone` so the compact layout is used even in a wider preview window.
    force_compact: bool,
    /// How far the phone's own system chrome (status bar, camera punch-hole, gesture bar)
    /// reaches into the window, in egui points. Zero when unknown; the compact layout keeps
    /// its bars clear of it so nothing hides behind the notch or the rounded corners.
    safe_area: SafeArea,
    /// Stable identity of the open document, used to key saved bookmarks.
    doc_key: String,
    /// Saved bookmarks for every document that has any, keyed by document identity.
    bookmarks: HashMap<String, Vec<Bookmark>>,
    /// Index (into the current document's bookmark list) being renamed inline.
    editing_bookmark: Option<usize>,
    edit_label: String,
    edit_focus: bool,
    /// Find bar state.
    find_open: bool,
    find_query: String,
    find_case: bool,
    find_focus: bool,
    /// Phone read mode: the top and bottom bars hide while reading and come back on tap.
    chrome_hidden: bool,
    hits: Vec<Hit>,
    current_hit: Option<usize>,
    reveal_hit: Option<usize>,
    /// Extracted text of the open document, built the first time a search runs.
    text_index: Option<Vec<PageText>>,
    text_index_generation: Option<u64>,
    /// Bumped on every deliberate navigation so the phone sheet can close itself.
    nav_serial: u64,
    /// Page to keep reported as current after a search jump, even when the surrounding
    /// pages take up more of the viewport, until the reader scrolls or navigates away.
    pinned_page: Option<usize>,
    last_scroll_y: f32,
}

impl PaperlaneApp {
    pub fn new(cc: &eframe::CreationContext<'_>, options: StartupOptions) -> Self {
        let StartupOptions {
            open_path,
            screenshot_path,
            open_print_dialog,
            compact,
            open_pages,
            search: startup_search,
            search_case,
            show_bookmarks,
            bookmark_specs,
            open_update_dialog,
            enable_auto_update,
        } = options;
        let recent = cc
            .storage
            .and_then(|s| eframe::get_value::<Vec<RecentFile>>(s, RECENT_KEY))
            .unwrap_or_default();
        let bookmarks = cc
            .storage
            .and_then(|s| eframe::get_value::<HashMap<String, Vec<Bookmark>>>(s, BOOKMARKS_KEY))
            .unwrap_or_default();
        let screenshot_mode = screenshot_path.is_some();
        let screenshot = screenshot_path.map(|path| ScreenshotMode {
            path,
            frame: 0,
            requested: false,
        });
        let force_compact = compact || cfg!(target_os = "android");
        let mut app = Self {
            doc: None,
            page: 0,
            page_field: "1".to_owned(),
            page_field_focused: false,
            zoom: 1.0,
            fit_mode: FitMode::FitPage,
            rotation: 0,
            sidebar_open: !force_compact,
            sidebar_tab: SidebarTab::Pages,
            view_mode: ViewMode::Continuous,
            pending_scroll: Some(ScrollTarget::Page(0)),
            reveal_thumbnail: None,
            generation: 0,
            recent,
            last_dir: None,
            toast: None,
            error_dialog: None,
            password_prompt: None,
            print_dialog: None,
            owner_hwnd: owner_window_handle(cc),
            screenshot,
            updater: UpdateManager::new(enable_auto_update && !screenshot_mode),
            compact: force_compact,
            force_compact,
            // Desktop previews of the phone layout show a best-guess status-bar gap, because
            // nothing reports insets there; real Android sends the true safe area each frame.
            safe_area: if force_compact && !cfg!(target_os = "android") {
                SafeArea { top: COMPACT_FALLBACK_TOP, left: 0.0, right: 0.0, bottom: 0.0 }
            } else {
                SafeArea::default()
            },
            doc_key: String::new(),
            bookmarks,
            editing_bookmark: None,
            edit_label: String::new(),
            edit_focus: false,
            find_open: false,
            find_query: String::new(),
            find_case: false,
            find_focus: false,
            // While reading on the phone, tapping the page hides the bars; it starts shown.
            chrome_hidden: false,
            hits: Vec::new(),
            current_hit: None,
            reveal_hit: None,
            text_index: None,
            text_index_generation: None,
            nav_serial: 0,
            pinned_page: None,
            last_scroll_y: 0.0,
        };

        let ctx = &cc.egui_ctx;
        #[cfg(target_os = "android")]
        crate::android_bridge::remember_context(ctx);
        if let Some(path) = open_path {
            app.open_path(path, ctx);
        }
        if app.doc.is_none() && app.password_prompt.is_none() {
            app.load_sample(ctx);
        }
        if open_pages {
            app.sidebar_open = true;
        }
        if open_print_dialog {
            app.open_print_dialog();
        }
        for (page, label) in bookmark_specs {
            app.add_bookmark(page, label);
        }
        if show_bookmarks {
            app.sidebar_tab = SidebarTab::Bookmarks;
            app.sidebar_open = true;
        }
        if let Some(query) = startup_search {
            app.find_query = query;
            app.find_case = search_case;
            app.find_open = true;
            app.find_focus = true;
            app.sidebar_tab = SidebarTab::Results;
            app.refresh_search(true);
        }
        if open_update_dialog {
            app.updater.open_dialog(ctx);
        }
        app
    }

    // -----------------------------------------------------------------------
    // Document handling
    // -----------------------------------------------------------------------

    fn load_sample(&mut self, ctx: &Context) {
        match Pdf::new(SAMPLE_PDF.to_vec()) {
            Ok(pdf) => {
                self.install_document(
                    pdf,
                    SAMPLE_NAME.to_owned(),
                    None,
                    SAMPLE_PDF.len() as u64,
                    false,
                    ctx,
                    false,
                );
            }
            Err(_) => {
                self.show_error(
                    "The sample couldn't be opened",
                    "Something went wrong while preparing the built-in guide. Open a PDF from your computer instead.",
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn install_document(
        &mut self,
        pdf: Pdf,
        name: String,
        path: Option<PathBuf>,
        size_bytes: u64,
        encrypted: bool,
        ctx: &Context,
        announce: bool,
    ) {
        let generation = self.generation + 1;
        let key = document_key(path.as_deref(), &name, size_bytes);
        match Document::from_pdf(pdf, name.clone(), size_bytes, encrypted, generation) {
            Ok(doc) => {
                let count = doc.page_count();
                self.generation = generation;
                self.doc = Some(doc);
                self.doc_key = key;
                self.page = 0;
                self.page_field = "1".to_owned();
                self.page_field_focused = false;
                self.rotation = 0;
                self.fit_mode = FitMode::FitPage;
                self.pending_scroll = Some(ScrollTarget::Page(0));
                self.reveal_thumbnail = Some(0);
                self.nav_serial = self.nav_serial.wrapping_add(1);
                // A new document starts with a clean search index and closed find bar.
                self.text_index = None;
                self.text_index_generation = None;
                self.hits.clear();
                self.current_hit = None;
                self.reveal_hit = None;
                self.find_query.clear();
                self.find_open = false;
                self.find_focus = false;
                self.editing_bookmark = None;
                self.sidebar_tab = SidebarTab::Pages;
                self.pinned_page = None;
                self.last_scroll_y = 0.0;
                if let Some(path) = path {
                    self.last_dir = path.parent().map(Path::to_path_buf);
                    self.add_recent(path, name.clone());
                }
                if announce {
                    let noun = if count == 1 { "page" } else { "pages" };
                    self.show_toast(ctx, format!("Opened {name}  ·  {count} {noun}"));
                }
            }
            Err(message) => self.show_error("Couldn't open that PDF", &message),
        }
    }

    fn add_recent(&mut self, path: PathBuf, name: String) {
        self.recent.retain(|r| r.path != path);
        self.recent.insert(0, RecentFile { path, name });
        self.recent.truncate(3);
    }

    fn open_dialog(&mut self, ctx: &Context) {
        #[cfg(target_os = "android")]
        {
            let _ = ctx;
            crate::android_bridge::open_pdf_picker();
        }
        #[cfg(not(target_os = "android"))]
        {
            let mut dialog = rfd::FileDialog::new()
                .add_filter("PDF documents", &["pdf", "PDF"])
                .set_title("Open a PDF");
            if let Some(dir) = &self.last_dir {
                dialog = dialog.set_directory(dir);
            }
            if let Some(path) = dialog.pick_file() {
                self.open_path(path, ctx);
            }
        }
    }

    /// On Android the file chooser returns through a Java callback; pick up any finished choices.
    fn poll_android_picks(&mut self, ctx: &Context) {
        #[cfg(target_os = "android")]
        {
            let (top, left, right, bottom) = crate::android_bridge::safe_area();
            let known = top > 0.0 || left > 0.0 || right > 0.0 || bottom > 0.0;
            let fresh = if known {
                SafeArea { top, left, right, bottom }
            } else {
                // Nothing has reported yet: keep the best-guess status-bar gap instead of
                // flashing a bar against the very top of the screen.
                SafeArea { top: COMPACT_FALLBACK_TOP, ..SafeArea::default() }
            };
            if fresh != self.safe_area {
                self.safe_area = fresh;
            }
            for (name, bytes) in crate::android_bridge::take_picked_files() {
                let blocked = self.password_prompt.is_some()
                    || self.error_dialog.is_some()
                    || self.print_dialog.is_some();
                if !blocked {
                    self.open_bytes(name, None, bytes, ctx);
                }
            }
            // Camera scans: straighten each photo (find the paper, warp it into a clean
            // rectangle, like a flatbed scan) and turn the shots into a one-page PDF and
            // open it, so a scan is readable like any other document. When no paper can
            // be found, the original photo is kept and still becomes a page.
            let scans: Vec<(String, u32, u32, Vec<u8>)> = crate::android_bridge::take_scans();
            if !scans.is_empty() {
                let images: Vec<crate::scanpdf::ScanImage> = scans
                    .iter()
                    .map(|(_, width, height, jpeg)| {
                        match crate::scanfix::straighten_scan(jpeg) {
                            Some(scan) => crate::scanpdf::ScanImage {
                                jpeg: scan.jpeg,
                                width: scan.width,
                                height: scan.height,
                            },
                            None => crate::scanpdf::ScanImage {
                                jpeg: jpeg.clone(),
                                width: *width,
                                height: *height,
                            },
                        }
                    })
                    .collect();
                let name = format!("Scan {}.pdf", chrono_name_stamp());
                match crate::scanpdf::write_scan_pdf(&images) {
                    Ok(pdf) => {
                        let blocked = self.password_prompt.is_some()
                            || self.error_dialog.is_some()
                            || self.print_dialog.is_some();
                        if !blocked {
                            self.open_bytes(name, None, pdf, ctx);
                        }
                    }
                    Err(message) => self.show_error("The scan couldn't be saved", &message),
                }
            }
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = ctx;
        }
    }

    fn open_path(&mut self, path: PathBuf, ctx: &Context) {
        if let Some(parent) = path.parent() {
            self.last_dir = Some(parent.to_path_buf());
        }
        match std::fs::read(&path) {
            Ok(bytes) => {
                let name = file_name_for_path(&path);
                self.open_bytes(name, Some(path), bytes, ctx);
            }
            Err(err) => {
                let name = file_name_for_path(&path);
                self.show_error(
                    "Couldn't open that file",
                    &format!("{name} couldn't be read.\n\n{err}"),
                );
            }
        }
    }

    fn open_bytes(&mut self, name: String, path: Option<PathBuf>, bytes: Vec<u8>, ctx: &Context) {
        let size_bytes = bytes.len() as u64;
        match Pdf::new(bytes.clone()) {
            Ok(pdf) => {
                self.install_document(pdf, name, path, size_bytes, false, ctx, true);
            }
            Err(LoadPdfError::Decryption(_)) => {
                self.password_prompt = Some(PasswordPrompt {
                    name,
                    path,
                    bytes,
                    input: String::new(),
                    error: None,
                    focus_requested: false,
                });
            }
            Err(LoadPdfError::Invalid) => {
                self.show_error(
                    "That doesn't look like a PDF",
                    &format!(
                        "{name} may be damaged, incomplete, or in a format Paperlane can't read. Try another PDF."
                    ),
                );
            }
        }
    }

    fn open_recent(&mut self, index: usize, ctx: &Context) {
        let Some(entry) = self.recent.get(index).cloned() else {
            return;
        };
        if !entry.path.exists() {
            self.recent.remove(index);
            self.show_error(
                "That file has moved",
                &format!(
                    "Paperlane couldn't find {} at its old location. It may have been renamed, moved, or deleted.",
                    entry.name
                ),
            );
            return;
        }
        self.open_path(entry.path, ctx);
    }

    fn handle_dropped_files(&mut self, ctx: &Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if dropped.is_empty()
            || self.password_prompt.is_some()
            || self.error_dialog.is_some()
            || self.print_dialog.is_some()
            || self.updater.dialog_open
        {
            return;
        }
        if let Some(file) = dropped.first() {
            let path = file.path().to_path_buf();
            if path.as_os_str().is_empty() {
                match file.bytes() {
                    Ok(bytes) => {
                        self.open_bytes("Dropped document.pdf".to_owned(), None, bytes, ctx);
                    }
                    Err(err) => self.show_error(
                        "Couldn't read that dropped file",
                        &format!("The file couldn't be read: {err}"),
                    ),
                }
            } else {
                self.open_path(path, ctx);
            }
        }
    }

    fn handle_shortcuts(&mut self, ui: &Ui) {
        if self.password_prompt.is_some()
            || self.error_dialog.is_some()
            || self.print_dialog.is_some()
            || self.updater.dialog_open
        {
            return;
        }
        let ctx = ui.ctx().clone();
        let cmd = ui.input(|i| i.modifiers.command);
        let shift = ui.input(|i| i.modifiers.shift);
        let pressed = |key: Key| ui.input(|i| i.key_pressed(key));

        if self.find_open && pressed(Key::Escape) {
            self.close_find();
        }
        if cmd && pressed(Key::F) {
            self.open_find();
        }
        if cmd && pressed(Key::D) && self.doc.is_some() {
            self.toggle_bookmark(&ctx);
        }
        if cmd && pressed(Key::O) {
            self.open_dialog(&ctx);
        }
        if cmd && pressed(Key::P) {
            self.open_print_dialog();
        }
        if cmd && pressed(Key::B) {
            self.sidebar_open = !self.sidebar_open;
        }
        if cmd && (pressed(Key::Plus) || pressed(Key::Equals)) {
            self.zoom_in();
        }
        if cmd && pressed(Key::Minus) {
            self.zoom_out();
        }
        if cmd && pressed(Key::Num0) {
            self.use_fit(FitMode::FitPage);
        }

        if !ctx.egui_wants_keyboard_input() {
            if pressed(Key::R) {
                self.rotate_cw();
            }
            if pressed(Key::ArrowRight)
                || pressed(Key::ArrowDown)
                || pressed(Key::PageDown)
                || (pressed(Key::Space) && !shift)
            {
                self.next_page();
            }
            if pressed(Key::ArrowLeft)
                || pressed(Key::ArrowUp)
                || pressed(Key::PageUp)
                || (pressed(Key::Space) && shift)
            {
                self.prev_page();
            }
            if pressed(Key::Home) {
                self.go_to_page(0);
            }
            if pressed(Key::End) {
                if let Some(doc) = &self.doc {
                    self.go_to_page(doc.page_count().saturating_sub(1));
                }
            }
        }
    }

    // -----------------------------------------------------------------------
    // Navigation & view state
    // -----------------------------------------------------------------------

    fn page_count(&self) -> usize {
        self.doc.as_ref().map(Document::page_count).unwrap_or(0)
    }

    fn go_to_page(&mut self, index: usize) {
        let count = self.page_count();
        if count == 0 {
            return;
        }
        let index = index.min(count - 1);
        self.page = index;
        self.page_field = format!("{}", index + 1);
        self.pending_scroll = Some(ScrollTarget::Page(index));
        self.reveal_thumbnail = Some(index);
        self.editing_bookmark = None;
        self.pinned_page = None;
        self.nav_serial = self.nav_serial.wrapping_add(1);
    }

    fn next_page(&mut self) {
        let count = self.page_count();
        if count > 0 && self.page + 1 < count {
            self.go_to_page(self.page + 1);
        }
    }

    fn prev_page(&mut self) {
        if self.page > 0 {
            self.go_to_page(self.page - 1);
        }
    }

    fn commit_page_field(&mut self) {
        let count = self.page_count();
        if count == 0 {
            return;
        }
        match parse_page_number(&self.page_field) {
            Some(n) => {
                let index = n.clamp(1, count) - 1;
                self.go_to_page(index);
            }
            None => {
                self.page_field = format!("{}", self.page + 1);
            }
        }
    }

    fn use_fit(&mut self, mode: FitMode) {
        self.fit_mode = mode;
        self.pending_scroll = Some(ScrollTarget::Page(self.page));
        self.pinned_page = None;
    }

    fn set_zoom_free(&mut self, zoom: f32) {
        self.fit_mode = FitMode::Free;
        self.zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
    }

    fn zoom_in(&mut self) {
        let current = self.zoom;
        let next = ZOOM_STEPS
            .iter()
            .copied()
            .find(|z| *z > current + 0.005)
            .unwrap_or(MAX_ZOOM);
        self.set_zoom_free(next);
    }

    fn zoom_out(&mut self) {
        let current = self.zoom;
        let prev = ZOOM_STEPS
            .iter()
            .rev()
            .copied()
            .find(|z| *z < current - 0.005)
            .unwrap_or(MIN_ZOOM);
        self.set_zoom_free(prev);
    }

    fn rotate_cw(&mut self) {
        self.rotation = (self.rotation + 90) % 360;
        self.pending_scroll = Some(ScrollTarget::Page(self.page));
        self.pinned_page = None;
    }

    fn show_error(&mut self, title: &str, message: &str) {
        self.error_dialog = Some(ErrorDialog {
            title: title.to_owned(),
            message: message.to_owned(),
        });
    }

    fn open_print_dialog(&mut self) {
        let count = self.page_count();
        if count == 0 {
            return;
        }
        let current = (self.page + 1).clamp(1, count);
        self.print_dialog = Some(PrintDialog {
            range: PrintRange::All,
            custom_from: current.to_string(),
            custom_to: count.to_string(),
            copies: 1,
            default_printer: printing::default_printer_name(),
            error: None,
        });
    }

    fn show_toast(&mut self, ctx: &Context, message: String) {
        if self.screenshot.is_some() {
            return;
        }
        let now = ctx.input(|i| i.time);
        self.toast = Some(Toast {
            message,
            until: now + 3.4,
        });
    }

    fn tick(&mut self, ctx: &Context) {
        self.updater.tick(ctx);
        if let Some(version) = self.updater.take_notice() {
            self.show_toast(ctx, format!("Update available: Paperlane v{version}"));
        }
        if let Some(toast) = &self.toast {
            let now = ctx.input(|i| i.time);
            if now >= toast.until {
                self.toast = None;
            } else {
                ctx.request_repaint_after(Duration::from_millis(((toast.until - now) * 1000.0) as u64 + 30));
            }
        }
    }

    // -----------------------------------------------------------------------
    // Bookmarks
    // -----------------------------------------------------------------------

    fn doc_bookmarks(&self) -> &[Bookmark] {
        self.bookmarks
            .get(&self.doc_key)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    fn is_page_bookmarked(&self, page: usize) -> bool {
        self.doc_bookmarks().iter().any(|b| b.page == page)
    }

    fn add_bookmark(&mut self, page: usize, label: Option<String>) {
        if self.doc.is_none() || page >= self.page_count() {
            return;
        }
        let key = self.doc_key.clone();
        let list = self.bookmarks.entry(key).or_default();
        bookmark_add(list, page, label);
    }

    fn toggle_bookmark(&mut self, ctx: &Context) {
        if self.doc.is_none() {
            return;
        }
        let key = self.doc_key.clone();
        let page = self.page;
        let list = self.bookmarks.entry(key).or_default();
        if let Some(pos) = list.iter().position(|b| b.page == page) {
            list.remove(pos);
            match self.editing_bookmark {
                Some(e) if e == pos => {
                    self.editing_bookmark = None;
                    self.edit_focus = false;
                }
                Some(e) if e > pos => self.editing_bookmark = Some(e - 1),
                _ => {}
            }
            self.show_toast(ctx, format!("Bookmark removed from page {}", page + 1));
        } else {
            bookmark_add(list, page, None);
            self.show_toast(ctx, format!("Bookmarked page {}  ·  Ctrl+D", page + 1));
        }
    }

    fn remove_bookmark_at(&mut self, pos: usize, ctx: &Context) {
        let key = self.doc_key.clone();
        let removed = match self.bookmarks.get_mut(&key) {
            Some(list) if pos < list.len() => Some(list.remove(pos)),
            _ => None,
        };
        if removed.is_some() {
            self.editing_bookmark = None;
            self.edit_focus = false;
            self.show_toast(ctx, "Bookmark removed".to_owned());
        }
    }

    fn start_bookmark_rename(&mut self, pos: usize) {
        if let Some(bookmark) = self.doc_bookmarks().get(pos) {
            self.edit_label = bookmark.label.clone();
            self.editing_bookmark = Some(pos);
            self.edit_focus = true;
        }
    }

    fn commit_bookmark_rename(&mut self) {
        let Some(pos) = self.editing_bookmark.take() else {
            return;
        };
        self.edit_focus = false;
        let label = self.edit_label.trim().to_owned();
        let key = self.doc_key.clone();
        if let Some(list) = self.bookmarks.get_mut(&key) {
            bookmark_rename(list, pos, &label);
        }
    }

    // -----------------------------------------------------------------------
    // Search
    // -----------------------------------------------------------------------

    fn open_find(&mut self) {
        self.find_open = true;
        self.find_focus = true;
        // The sidebar/results sheet shows the matches list as soon as it is looked at.
        self.sidebar_tab = SidebarTab::Results;
        self.editing_bookmark = None;
        // Reopening picks the search up again from the page being read.
        if !self.find_query.trim().is_empty() {
            self.refresh_search(true);
        }
    }

    fn close_find(&mut self) {
        self.find_open = false;
        self.find_focus = false;
        self.hits.clear();
        self.current_hit = None;
        self.reveal_hit = None;
        self.pinned_page = None;
    }

    fn ensure_text_index(&mut self) {
        if self.text_index.is_some() && self.text_index_generation == Some(self.generation) {
            return;
        }
        let Some(doc) = &self.doc else {
            return;
        };
        let pages = search::extract_document(&doc.pdf);
        self.text_index = Some(pages);
        self.text_index_generation = Some(self.generation);
    }

    fn refresh_search(&mut self, jump: bool) {
        self.ensure_text_index();
        self.hits = match &self.text_index {
            Some(index) => search::find_matches(index, &self.find_query, self.find_case),
            None => Vec::new(),
        };
        self.current_hit = None;
        self.reveal_hit = None;
        if !jump || self.hits.is_empty() {
            return;
        }
        let idx = self
            .hits
            .iter()
            .position(|h| h.page >= self.page)
            .unwrap_or(0);
        self.jump_to_hit(idx);
    }

    fn jump_to_hit(&mut self, index: usize) {
        let Some(hit) = self.hits.get(index).cloned() else {
            return;
        };
        let count = self.page_count();
        if count == 0 || hit.page >= count {
            return;
        }
        // Start with the top of the page; when the match has a box, aim straight for it.
        let mut target = ScrollTarget::Page(hit.page);
        if let (Some(rect), Some(doc)) = (hit.boxes.first(), self.doc.as_ref()) {
            let slot = &doc.pages[hit.page];
            let cx = (rect[0] + rect[2]) * 0.5;
            let cy = (rect[1] + rect[3]) * 0.5;
            let (dx, dy) = search::rotate_point(cx, cy, slot.width_pt, slot.height_pt, self.rotation);
            let (dw, dh) = slot.render_size(self.rotation);
            target = ScrollTarget::Point {
                page: hit.page,
                x_frac: (dx / dw.max(1.0)).clamp(0.0, 1.0),
                y_frac: (dy / dh.max(1.0)).clamp(0.0, 1.0),
            };
        }
        self.page = hit.page;
        self.page_field = format!("{}", hit.page + 1);
        self.page_field_focused = false;
        self.pending_scroll = Some(target);
        self.reveal_thumbnail = Some(hit.page);
        self.reveal_hit = Some(index);
        self.current_hit = Some(index);
        self.editing_bookmark = None;
        self.pinned_page = Some(hit.page);
        self.nav_serial = self.nav_serial.wrapping_add(1);
    }

    fn step_hit(&mut self, delta: isize) {
        if self.hits.is_empty() {
            return;
        }
        let n = self.hits.len() as isize;
        let cur = match self.current_hit {
            Some(i) => i as isize,
            None if delta >= 0 => -1,
            None => 0,
        };
        let next = (cur + delta).rem_euclid(n) as usize;
        self.jump_to_hit(next);
    }

    fn toggle_find_case(&mut self) {
        self.find_case = !self.find_case;
        if !self.find_query.trim().is_empty() {
            self.refresh_search(true);
        }
    }

    // -----------------------------------------------------------------------
    // Sidebar
    // -----------------------------------------------------------------------

    fn sidebar_ui(&mut self, ui: &mut Ui) {
        let rect = ui.max_rect();
        let ctx = ui.ctx().clone();
        let p = ui.painter().clone();
        p.rect_filled(rect, CornerRadius::ZERO, SIDEBAR);

        // Brand header.
        let logo_rect = Rect::from_min_size(rect.left_top() + Vec2::new(18.0, 18.0), Vec2::splat(36.0));
        paint_logo(&p, logo_rect);
        p.text(
            logo_rect.right_top() + Vec2::new(11.0, 12.0),
            Align2::LEFT_CENTER,
            "Paperlane",
            font(Weight::DisplayBold, 20.0),
            Color32::from_rgb(248, 244, 238),
        );
        p.text(
            logo_rect.right_top() + Vec2::new(12.0, 29.0),
            Align2::LEFT_CENTER,
            "P D F   R E A D E R",
            font(Weight::SemiBold, 7.2),
            SIDEBAR_MUTED,
        );

        // Open button.
        let open_rect = Rect::from_min_size(rect.left_top() + Vec2::new(18.0, 72.0), Vec2::new(rect.width() - 36.0, 42.0));
        let open_resp = ui
            .scope_builder(
                UiBuilder::new()
                    .max_rect(open_rect)
                    .layout(Layout::left_to_right(Align::Center)),
                |ui| accent_button(ui, open_rect.width(), "Open PDF", Some(Icon::Folder)),
            )
            .inner;
        if open_resp.clicked() {
            self.open_dialog(&ctx);
        }
        let open_resp = open_resp.on_hover_cursor(CursorIcon::PointingHand);
        let _ = open_resp.on_hover_text(
            egui::RichText::new("Open a PDF from your computer  ·  Ctrl+O")
                .font(font(Weight::Medium, 11.0))
                .color(SIDEBAR_TEXT),
        );

        // Tab strip: Pages / Bookmarks / Results.
        self.sidebar_tabs_ui(ui, rect, rect.top() + 136.0, &p);

        // Bottom document card geometry.
        let has_doc = self.doc.is_some();
        let card_h = if has_doc { 98.0 } else { 78.0 };
        let card_rect = Rect::from_min_size(
            Pos2::new(rect.left() + 14.0, rect.bottom() - 14.0 - card_h),
            Vec2::new(rect.width() - 28.0, card_h),
        );

        let recent_h = if self.recent.is_empty() { 0.0 } else { 24.0 + self.recent.len().min(3) as f32 * 27.0 };
        let recent_top = card_rect.top() - 10.0 - recent_h;
        let list_top = rect.top() + 180.0;
        let list_bottom = if recent_h > 0.0 { recent_top - 12.0 } else { card_rect.top() - 10.0 };
        let list_rect = Rect::from_min_max(
            Pos2::new(rect.left() + 10.0, list_top),
            Pos2::new(rect.right() - 10.0, (list_bottom).max(list_top + 60.0)),
        );

        match self.sidebar_tab {
            SidebarTab::Pages => self.pages_tab_ui(ui, &ctx, list_rect, &p),
            SidebarTab::Bookmarks => self.bookmarks_tab_ui(ui, &ctx, list_rect, &p),
            SidebarTab::Results => self.results_tab_ui(ui, list_rect, &p),
        }

        // Recent files.
        if recent_h > 0.0 {
            p.text(
                Pos2::new(rect.left() + 20.0, recent_top + 9.0),
                Align2::LEFT_CENTER,
                "R E C E N T",
                font(Weight::SemiBold, 8.5),
                SIDEBAR_MUTED,
            );
            let mut open_recent: Option<usize> = None;
            for (i, entry) in self.recent.iter().take(3).enumerate() {
                let row = Rect::from_min_size(
                    Pos2::new(rect.left() + 12.0, recent_top + 24.0 + i as f32 * 27.0),
                    Vec2::new(rect.width() - 24.0, 25.0),
                );
                let resp = ui.interact(row, ui.scope_id().with(("recent_row", i)), Sense::click());
                if resp.hovered() {
                    p.rect_filled(row, CornerRadius::same(7), SIDEBAR_HOVER);
                }
                let icon_rect = Rect::from_center_size(Pos2::new(row.left() + 16.0, row.center().y), Vec2::splat(14.0));
                paint_icon(&p, icon_rect, Icon::FileText, if resp.hovered() { SIDEBAR_TEXT } else { SIDEBAR_MUTED });
                let name_font = font(Weight::Medium, 11.0);
                let label = truncate(&p, &entry.name, &name_font, row.width() - 40.0);
                p.text(Pos2::new(row.left() + 31.0, row.center().y - 0.5), Align2::LEFT_CENTER, label, name_font, if resp.hovered() { WHITE } else { SIDEBAR_TEXT });
                if resp.clicked() {
                    open_recent = Some(i);
                }
            }
            if let Some(i) = open_recent {
                self.open_recent(i, &ctx);
            }
        }

        // Pinned document card.
        p.rect_filled(card_rect, CornerRadius::same(12), SIDEBAR_CARD);
        p.rect_stroke(card_rect, CornerRadius::same(12), Stroke::new(1.0, SIDEBAR_BORDER), StrokeKind::Inside);
        let inner_x = card_rect.left() + 14.0;
        p.text(
            Pos2::new(inner_x, card_rect.top() + 17.0),
            Align2::LEFT_CENTER,
            "D O C U M E N T",
            font(Weight::SemiBold, 7.6),
            ACCENT_HOVER,
        );
        if let Some(doc) = &self.doc {
            let name_font = font(Weight::SemiBold, 11.8);
            let name = truncate(&p, &doc.name, &name_font, card_rect.width() - 28.0);
            p.text(Pos2::new(inner_x, card_rect.top() + 39.0), Align2::LEFT_CENTER, name, name_font, Color32::from_rgb(248, 244, 238));
            let noun = if doc.page_count() == 1 { "page" } else { "pages" };
            let details = format!("{} {}  ·  {}", doc.page_count(), noun, format_file_size(doc.size_bytes));
            p.text(Pos2::new(inner_x, card_rect.top() + 59.0), Align2::LEFT_CENTER, details, font(Weight::Regular, 10.3), SIDEBAR_MUTED);
            p.circle_filled(Pos2::new(inner_x + 4.0, card_rect.top() + 80.0), 3.0, Color32::from_rgb(104, 177, 150));
            let mut meta = format!("{}  ·  On-device", doc.version_label);
            if doc.encrypted {
                meta.push_str("  ·  Unlocked");
            }
            p.text(Pos2::new(inner_x + 14.0, card_rect.top() + 80.0), Align2::LEFT_CENTER, meta, font(Weight::Medium, 9.8), SIDEBAR_MUTED);
        } else {
            p.text(Pos2::new(inner_x, card_rect.top() + 39.0), Align2::LEFT_CENTER, "Nothing open yet", font(Weight::SemiBold, 11.8), Color32::from_rgb(248, 244, 238));
            p.text(Pos2::new(inner_x, card_rect.top() + 59.0), Align2::LEFT_CENTER, "Choose a PDF to begin reading.", font(Weight::Regular, 10.3), SIDEBAR_MUTED);
        }
    }

    /// Three equal-pill tabs that switch what the sidebar list shows.
    fn sidebar_tabs_ui(&mut self, ui: &mut Ui, rect: Rect, y: f32, p: &egui::Painter) {
        let tabs = [
            (SidebarTab::Pages, "Pages"),
            (SidebarTab::Bookmarks, "Bookmarks"),
            (SidebarTab::Results, "Results"),
        ];
        let x0 = rect.left() + 14.0;
        let avail = rect.width() - 28.0;
        let gap = 4.0;
        let tab_w = (avail - gap * 2.0) / 3.0;
        for (i, (tab, label)) in tabs.into_iter().enumerate() {
            let r = Rect::from_min_size(
                Pos2::new(x0 + i as f32 * (tab_w + gap), y - 15.0),
                Vec2::new(tab_w, 30.0),
            );
            let resp = ui.interact(r, ui.scope_id().with(("sidebar_tab", i)), Sense::click());
            let active = self.sidebar_tab == tab;
            let hovered = resp.hovered();
            if active {
                p.rect_filled(r, CornerRadius::same(9), SIDEBAR_ACTIVE);
                let bar = Rect::from_center_size(
                    Pos2::new(r.center().x, r.bottom() - 1.5),
                    Vec2::new((r.width() * 0.42).min(32.0), 2.5),
                );
                p.rect_filled(bar, CornerRadius::same(2), ACCENT);
            } else if hovered {
                p.rect_filled(r, CornerRadius::same(9), SIDEBAR_HOVER);
            }
            let color = if active {
                WHITE
            } else if hovered {
                SIDEBAR_TEXT
            } else {
                SIDEBAR_MUTED
            };
            p.text(
                Pos2::new(r.center().x, r.center().y - 1.0),
                Align2::CENTER_CENTER,
                label,
                font(Weight::SemiBold, 10.5),
                color,
            );
            if resp.clicked() {
                self.sidebar_tab = tab;
                self.editing_bookmark = None;
                self.edit_focus = false;
            }
        }
    }

    fn pages_tab_ui(&mut self, ui: &mut Ui, ctx: &Context, list_rect: Rect, p: &egui::Painter) {
        let doc_pages: Vec<(f32, f32)> = self
            .doc
            .as_ref()
            .map(|d| d.pages.iter().map(|s| (s.width_pt, s.height_pt)).collect())
            .unwrap_or_default();

        if doc_pages.is_empty() {
            p.text(
                Pos2::new(list_rect.center().x, list_rect.top() + 42.0),
                Align2::CENTER_CENTER,
                "No pages yet",
                font(Weight::SemiBold, 12.0),
                SIDEBAR_TEXT,
            );
            p.text(
                Pos2::new(list_rect.center().x, list_rect.top() + 62.0),
                Align2::CENTER_CENTER,
                "Open a PDF to see its pages here.",
                font(Weight::Regular, 10.5),
                SIDEBAR_MUTED,
            );
            return;
        }
        if list_rect.height() <= 30.0 {
            return;
        }

        let mut clicked_page: Option<usize> = None;
        let reveal = self.reveal_thumbnail.take();
        let row_h = 82.0;
        let row_visual_h = 76.0;
        let total_h = doc_pages.len() as f32 * row_h + 4.0;
        let list_w = list_rect.width();
        let current_page = self.page;
        let doc_generation = self.doc.as_ref().map(|d| d.generation).unwrap_or(0);
        let marked: Vec<bool> = (0..doc_pages.len()).map(|i| self.is_page_bookmarked(i)).collect();

        let mut list_ui = ui.new_child(
            UiBuilder::new()
                .max_rect(list_rect)
                .layout(Layout::top_down(Align::Min)),
        );
        list_ui.set_clip_rect(list_rect);
        ScrollArea::vertical()
            .id_salt(("pages_scroll", doc_generation))
            .auto_shrink([false, false])
            .scroll_bar_visibility(ScrollBarVisibility::VisibleWhenNeeded)
            .show_viewport(&mut list_ui, |ui, viewport| {
                ui.set_min_size(Vec2::new(list_w, total_h));
                let origin = ui.min_rect().left_top();
                // When the page was changed from the toolbar or keyboard, bring its
                // thumbnail into view without disturbing manual sidebar scrolling.
                if let Some(target) = reveal {
                    if target < doc_pages.len() {
                        let target_rect = Rect::from_min_size(
                            origin + Vec2::new(0.0, target as f32 * row_h),
                            Vec2::new(list_w, row_visual_h),
                        );
                        let fully_visible = target_rect.top() >= viewport.min.y + 2.0
                            && target_rect.bottom() <= viewport.max.y - 2.0;
                        if !fully_visible {
                            ui.scroll_to_rect(target_rect, Some(Align::Center));
                        }
                    }
                }
                let first = ((viewport.min.y / row_h).floor().max(0.0) as usize).min(doc_pages.len());
                let last = (((viewport.max.y / row_h).ceil().max(0.0) as usize) + 1).min(doc_pages.len());
                let painter = ui.painter().clone();

                for idx in first..last {
                    if let Some(doc) = self.doc.as_mut() {
                        doc.ensure_thumbnail(ctx, idx);
                    }
                    let row_rect = Rect::from_min_size(origin + Vec2::new(0.0, idx as f32 * row_h), Vec2::new(list_w, row_visual_h));
                    let resp = ui.interact(row_rect, ui.scope_id().with(("page_row", idx)), Sense::click());
                    if resp.clicked() {
                        clicked_page = Some(idx);
                    }
                    let active = idx == current_page;
                    let hovered = resp.hovered();

                    if active {
                        painter.rect_filled(row_rect, CornerRadius::same(11), SIDEBAR_ACTIVE);
                        let bar = Rect::from_min_size(row_rect.left_top() + Vec2::new(3.0, 18.0), Vec2::new(3.0, row_rect.height() - 36.0));
                        painter.rect_filled(bar, CornerRadius::same(2), ACCENT);
                    } else if hovered {
                        painter.rect_filled(row_rect, CornerRadius::same(11), SIDEBAR_HOVER);
                    }

                    // Thumbnail, fitted in a 72x58 box.
                    let (pw, ph) = doc_pages[idx];
                    let scale = (72.0 / pw.max(1.0)).min(58.0 / ph.max(1.0));
                    let tw = (pw * scale).max(12.0);
                    let th = (ph * scale).max(12.0);
                    let thumb_center = Pos2::new(row_rect.left() + 10.0 + 36.0, row_rect.center().y);
                    let thumb_rect = Rect::from_center_size(thumb_center, Vec2::new(tw, th));
                    painter.rect_filled(
                        thumb_rect.translate(Vec2::new(0.0, 2.5)).expand(2.0),
                        CornerRadius::same(3),
                        Color32::from_rgba_unmultiplied(4, 10, 18, 64),
                    );
                    let thumb_id = self.doc.as_ref().and_then(|d| d.thumbnail_id(idx));
                    if let Some(tex_id) = thumb_id {
                        painter.rect_filled(thumb_rect, CornerRadius::same(2), WHITE);
                        painter.image(tex_id, thumb_rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                    } else {
                        painter.rect_filled(thumb_rect, CornerRadius::same(2), Color32::from_rgb(246, 243, 237));
                        for i in 0..4 {
                            let y = thumb_rect.top() + 10.0 + i as f32 * 9.0;
                            if y < thumb_rect.bottom() - 6.0 {
                                let end = if i == 3 { thumb_rect.left() + tw * 0.58 } else { thumb_rect.right() - 8.0 };
                                painter.line_segment([Pos2::new(thumb_rect.left() + 8.0, y), Pos2::new(end, y)], Stroke::new(2.0, Color32::from_rgb(224, 218, 208)));
                            }
                        }
                    }
                    if hovered && !active {
                        painter.rect_stroke(thumb_rect.expand(1.0), CornerRadius::same(2), Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 60)), StrokeKind::Outside);
                    }
                    // A small ribbon in the corner marks bookmarked pages.
                    if marked.get(idx).copied().unwrap_or(false) {
                        let center = Pos2::new(thumb_rect.right() - 1.0, thumb_rect.top() + 3.0);
                        painter.circle_filled(center + Vec2::new(0.0, 1.0), 9.0, Color32::from_rgba_unmultiplied(8, 14, 22, 90));
                        painter.circle_filled(center, 8.5, ACCENT);
                        paint_icon(&painter, Rect::from_center_size(center + Vec2::new(0.0, 0.3), Vec2::splat(11.0)), Icon::BookmarkFilled, WHITE);
                    }

                    // Labels.
                    let text_x = row_rect.left() + 98.0;
                    let max_text = (row_rect.right() - text_x - 8.0).max(20.0);
                    let title = format!("Page {}", idx + 1);
                    let title_color = if active { WHITE } else { SIDEBAR_TEXT };
                    let title_font = font(Weight::SemiBold, 12.5);
                    let title = truncate(&painter, &title, &title_font, max_text);
                    painter.text(Pos2::new(text_x, row_rect.center().y - 9.0), Align2::LEFT_CENTER, title, title_font, title_color);
                    let dims = format!("{} × {} pt", pw.round() as i32, ph.round() as i32);
                    painter.text(
                        Pos2::new(text_x, row_rect.center().y + 9.0),
                        Align2::LEFT_CENTER,
                        dims,
                        font(Weight::Regular, 10.0),
                        if active { Color32::from_rgb(171, 187, 204) } else { SIDEBAR_MUTED },
                    );
                    if active {
                        painter.circle_filled(Pos2::new(row_rect.right() - 16.0, row_rect.center().y), 3.0, ACCENT);
                    }
                }
            });

        if let Some(idx) = clicked_page {
            self.go_to_page(idx);
        }
    }

    fn bookmarks_tab_ui(&mut self, ui: &mut Ui, ctx: &Context, list_rect: Rect, p: &egui::Painter) {
        let has_doc = self.doc.is_some();
        let page = self.page;
        let page_is_marked = has_doc && self.is_page_bookmarked(page);
        let bookmarks: Vec<Bookmark> = self.doc_bookmarks().to_vec();

        // One-tap add/remove for the page being read (also the phone-friendly way in).
        let btn_rect = Rect::from_min_size(list_rect.left_top() + Vec2::new(2.0, 0.0), Vec2::new(list_rect.width() - 4.0, 36.0));
        let btn_label = if !has_doc {
            "Open a PDF to add bookmarks".to_owned()
        } else if page_is_marked {
            format!("Remove bookmark from page {}", page + 1)
        } else {
            format!("Bookmark page {}", page + 1)
        };
        let btn_resp = ui.interact(
            btn_rect,
            ui.scope_id().with("bookmark_current_btn"),
            if has_doc { Sense::click() } else { Sense::hover() },
        );
        let hovered = has_doc && btn_resp.hovered();
        let (btn_bg, btn_fg) = if !has_doc {
            (SIDEBAR_CARD, SIDEBAR_MUTED)
        } else if btn_resp.is_pointer_button_down_on() {
            (ACCENT_PRESSED, WHITE)
        } else if hovered {
            (ACCENT_HOVER, WHITE)
        } else if page_is_marked {
            (SIDEBAR_ACTIVE, SIDEBAR_TEXT)
        } else {
            (ACCENT, WHITE)
        };
        p.rect_filled(btn_rect, CornerRadius::same(10), btn_bg);
        if page_is_marked && !hovered {
            p.rect_stroke(btn_rect, CornerRadius::same(10), Stroke::new(1.0, SIDEBAR_BORDER), StrokeKind::Inside);
        }
        let icon = if page_is_marked { Icon::BookmarkFilled } else { Icon::Bookmark };
        paint_icon(p, Rect::from_center_size(Pos2::new(btn_rect.left() + 20.0, btn_rect.center().y), Vec2::splat(15.0)), icon, btn_fg);
        let label_font = font(Weight::SemiBold, 11.8);
        let label = truncate(p, &btn_label, &label_font, btn_rect.width() - 44.0);
        p.text(Pos2::new(btn_rect.left() + 34.0, btn_rect.center().y - 0.5), Align2::LEFT_CENTER, label, label_font, btn_fg);
        let toggle_current = btn_resp.clicked() && has_doc;
        if has_doc {
            let _ = btn_resp.on_hover_cursor(CursorIcon::PointingHand);
        }

        let rows_rect = Rect::from_min_max(Pos2::new(list_rect.left(), btn_rect.bottom() + 10.0), list_rect.max);
        if bookmarks.is_empty() {
            let cx = rows_rect.center().x;
            let cy = rows_rect.top() + 64.0;
            p.circle_filled(Pos2::new(cx, cy), 24.0, SIDEBAR_CARD);
            paint_icon(p, Rect::from_center_size(Pos2::new(cx, cy), Vec2::splat(21.0)), Icon::Bookmark, SIDEBAR_MUTED);
            p.text(
                Pos2::new(cx, cy + 44.0),
                Align2::CENTER_CENTER,
                if has_doc { "No bookmarks yet" } else { "No document open" },
                font(Weight::SemiBold, 12.5),
                SIDEBAR_TEXT,
            );
            p.text(
                Pos2::new(cx, cy + 64.0),
                Align2::CENTER_CENTER,
                if has_doc { "Press Ctrl+D or use the ribbon" } else { "Open a PDF to bookmark its pages." },
                font(Weight::Regular, 10.5),
                SIDEBAR_MUTED,
            );
            if has_doc {
                p.text(
                    Pos2::new(cx, cy + 80.0),
                    Align2::CENTER_CENTER,
                    "button to save the page you are on.",
                    font(Weight::Regular, 10.5),
                    SIDEBAR_MUTED,
                );
            }
        } else if rows_rect.height() > 20.0 {
            let editing = self.editing_bookmark;
            let want_focus = self.edit_focus;
            let mut label_buf = self.edit_label.clone();
            let row_h = 50.0;
            let total_h = bookmarks.len() as f32 * row_h + 4.0;
            let list_w = rows_rect.width();
            let doc_generation = self.doc.as_ref().map(|d| d.generation).unwrap_or(0);

            let mut start_edit: Option<usize> = None;
            let mut remove_idx: Option<usize> = None;
            let mut clicked: Option<usize> = None;
            let mut commit_edit = false;
            let mut cancel_edit = false;
            let mut focus_taken = false;

            let mut list_ui = ui.new_child(
                UiBuilder::new()
                    .max_rect(rows_rect)
                    .layout(Layout::top_down(Align::Min)),
            );
            list_ui.set_clip_rect(rows_rect);
            ScrollArea::vertical()
                .id_salt(("bookmarks_scroll", doc_generation))
                .auto_shrink([false, false])
                .scroll_bar_visibility(ScrollBarVisibility::VisibleWhenNeeded)
                .show_viewport(&mut list_ui, |ui, viewport| {
                    ui.set_min_size(Vec2::new(list_w, total_h));
                    let origin = ui.min_rect().left_top();
                    let first = ((viewport.min.y / row_h).floor().max(0.0) as usize).min(bookmarks.len());
                    let last = (((viewport.max.y / row_h).ceil().max(0.0) as usize) + 1).min(bookmarks.len());
                    let painter = ui.painter().clone();

                    for i in first..last {
                        let bookmark = &bookmarks[i];
                        let row_rect = Rect::from_min_size(
                            origin + Vec2::new(0.0, i as f32 * row_h),
                            Vec2::new(list_w, row_h - 4.0),
                        );
                        let is_editing = editing == Some(i);
                        let row_resp = ui.interact(
                            row_rect,
                            ui.scope_id().with(("bookmark_row", i)),
                            if is_editing { Sense::hover() } else { Sense::click() },
                        );
                        let hovered = row_resp.hovered();
                        if !is_editing && hovered {
                            painter.rect_filled(row_rect, CornerRadius::same(10), SIDEBAR_HOVER);
                        }
                        paint_icon(
                            &painter,
                            Rect::from_center_size(Pos2::new(row_rect.left() + 18.0, row_rect.center().y), Vec2::splat(16.0)),
                            Icon::BookmarkFilled,
                            if hovered || is_editing { ACCENT_HOVER } else { ACCENT },
                        );

                        if is_editing {
                            let field_rect = Rect::from_min_max(
                                Pos2::new(row_rect.left() + 34.0, row_rect.top() + 7.0),
                                Pos2::new(row_rect.right() - 8.0, row_rect.bottom() - 7.0),
                            );
                            painter.rect_filled(field_rect, CornerRadius::same(8), FIELD_BG);
                            painter.rect_stroke(field_rect, CornerRadius::same(8), Stroke::new(1.5, ACCENT), StrokeKind::Inside);
                            let edit_rect = field_rect.shrink2(Vec2::new(5.0, 3.0));
                            let edit = TextEdit::singleline(&mut label_buf)
                                .id_salt(("bookmark_rename_field", i))
                                .frame(Frame::NONE)
                                .desired_width(edit_rect.width())
                                .char_limit(60)
                                .font(font(Weight::Medium, 12.0))
                                .text_color(TEXT)
                                .margin(Margin::symmetric(2, 2));
                            let mut edit_ui = ui.new_child(
                                UiBuilder::new()
                                    .id_salt(("bookmark_edit_ui", i))
                                    .max_rect(edit_rect)
                                    .layout(Layout::centered_and_justified(egui::Direction::LeftToRight)),
                            );
                            edit_ui.set_clip_rect(edit_rect);
                            let resp = edit_ui.add(edit);
                            if want_focus && !focus_taken {
                                resp.request_focus();
                                focus_taken = true;
                            }
                            let enter = ui.input(|i| i.key_pressed(Key::Enter));
                            let escape = ui.input(|i| i.key_pressed(Key::Escape));
                            if escape {
                                cancel_edit = true;
                            } else if resp.lost_focus() || (resp.has_focus() && enter) {
                                if resp.has_focus() {
                                    resp.surrender_focus();
                                }
                                commit_edit = true;
                            }
                        } else {
                            let mut button_used = false;
                            let actions_w = if hovered { 54.0 } else { 0.0 };
                            let text_x = row_rect.left() + 34.0;
                            let label_font = font(Weight::SemiBold, 12.0);
                            let label = truncate(&painter, &bookmark.label, &label_font, row_rect.width() - 34.0 - actions_w - 10.0);
                            painter.text(
                                Pos2::new(text_x, row_rect.center().y - 8.0),
                                Align2::LEFT_CENTER,
                                label,
                                label_font,
                                if hovered { WHITE } else { SIDEBAR_TEXT },
                            );
                            painter.text(
                                Pos2::new(text_x, row_rect.center().y + 9.0),
                                Align2::LEFT_CENTER,
                                format!("Page {}", bookmark.page + 1),
                                font(Weight::Regular, 10.0),
                                SIDEBAR_MUTED,
                            );
                            if hovered {
                                let edit_rect = Rect::from_center_size(Pos2::new(row_rect.right() - 42.0, row_rect.center().y), Vec2::splat(24.0));
                                let del_rect = Rect::from_center_size(Pos2::new(row_rect.right() - 18.0, row_rect.center().y), Vec2::splat(24.0));
                                let edit_resp = ui.interact(edit_rect, ui.scope_id().with(("bookmark_edit_btn", i)), Sense::click());
                                let del_resp = ui.interact(del_rect, ui.scope_id().with(("bookmark_del_btn", i)), Sense::click());
                                if edit_resp.hovered() {
                                    painter.rect_filled(edit_rect, CornerRadius::same(6), SIDEBAR_ACTIVE);
                                }
                                if del_resp.hovered() {
                                    painter.rect_filled(del_rect, CornerRadius::same(6), SIDEBAR_ACTIVE);
                                }
                                paint_icon(
                                    &painter,
                                    Rect::from_center_size(edit_rect.center(), Vec2::splat(13.0)),
                                    Icon::Edit,
                                    if edit_resp.hovered() { WHITE } else { SIDEBAR_TEXT },
                                );
                                paint_icon(
                                    &painter,
                                    Rect::from_center_size(del_rect.center(), Vec2::splat(12.0)),
                                    Icon::Close,
                                    if del_resp.hovered() { ACCENT_HOVER } else { SIDEBAR_TEXT },
                                );
                                if edit_resp.clicked() {
                                    start_edit = Some(i);
                                    button_used = true;
                                }
                                if del_resp.clicked() {
                                    remove_idx = Some(i);
                                    button_used = true;
                                }
                            }
                            if row_resp.clicked() && !button_used {
                                clicked = Some(i);
                            }
                        }
                    }
                });

            if editing.is_some() && label_buf != self.edit_label {
                self.edit_label = label_buf;
            }
            if focus_taken {
                self.edit_focus = false;
            }
            if let Some(i) = remove_idx {
                self.remove_bookmark_at(i, ctx);
            } else if let Some(i) = start_edit {
                self.start_bookmark_rename(i);
            } else if cancel_edit {
                self.editing_bookmark = None;
                self.edit_focus = false;
            } else if commit_edit {
                self.commit_bookmark_rename();
            } else if let Some(i) = clicked {
                if let Some(page) = self.doc_bookmarks().get(i).map(|b| b.page) {
                    self.go_to_page(page);
                }
            }
        }

        if toggle_current {
            self.toggle_bookmark(ctx);
        }
    }

    fn results_tab_ui(&mut self, ui: &mut Ui, list_rect: Rect, p: &egui::Painter) {
        let query = self.find_query.trim().to_owned();
        let has_doc = self.doc.is_some();

        // Results belong to the open find bar; when it is closed this tab offers to open it.
        if !self.find_open || query.is_empty() {
            let cx = list_rect.center().x;
            let cy = list_rect.top() + 62.0;
            p.circle_filled(Pos2::new(cx, cy), 24.0, SIDEBAR_CARD);
            paint_icon(p, Rect::from_center_size(Pos2::new(cx, cy), Vec2::splat(20.0)), Icon::Search, SIDEBAR_MUTED);
            p.text(Pos2::new(cx, cy + 44.0), Align2::CENTER_CENTER, "Search this PDF", font(Weight::SemiBold, 12.5), SIDEBAR_TEXT);
            p.text(Pos2::new(cx, cy + 64.0), Align2::CENTER_CENTER, "Find words and phrases on any page.", font(Weight::Regular, 10.5), SIDEBAR_MUTED);
            p.text(Pos2::new(cx, cy + 80.0), Align2::CENTER_CENTER, "Press Ctrl+F or use the search button.", font(Weight::Regular, 10.5), SIDEBAR_MUTED);
            if has_doc {
                let btn_rect = Rect::from_center_size(Pos2::new(cx, cy + 116.0), Vec2::new(140.0, 34.0));
                let resp = ui.interact(btn_rect, ui.scope_id().with("open_search_btn"), Sense::click());
                let bg = if resp.is_pointer_button_down_on() {
                    ACCENT_PRESSED
                } else if resp.hovered() {
                    ACCENT_HOVER
                } else {
                    ACCENT
                };
                p.rect_filled(btn_rect, CornerRadius::same(9), bg);
                paint_icon(p, Rect::from_center_size(Pos2::new(btn_rect.left() + 24.0, btn_rect.center().y), Vec2::splat(14.0)), Icon::Search, WHITE);
                p.text(Pos2::new(btn_rect.left() + 37.0, btn_rect.center().y - 0.5), Align2::LEFT_CENTER, "Open search", font(Weight::SemiBold, 11.8), WHITE);
                let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                if resp.clicked() {
                    self.open_find();
                }
            }
            // On the phone the empty state also offers the camera: a shot becomes a PDF.
            if has_doc {
                let scan_rect = Rect::from_center_size(Pos2::new(cx, cy + 156.0), Vec2::new(140.0, 34.0));
                let scan_resp = ui.interact(scan_rect, ui.scope_id().with("scan_camera_btn"), Sense::click());
                let bg = if scan_resp.is_pointer_button_down_on() {
                    SIDEBAR_ACTIVE
                } else if scan_resp.hovered() {
                    SIDEBAR_HOVER
                } else {
                    SIDEBAR_CARD
                };
                p.rect_filled(scan_rect, CornerRadius::same(9), bg);
                paint_icon(p, Rect::from_center_size(Pos2::new(scan_rect.left() + 24.0, scan_rect.center().y), Vec2::splat(14.0)), Icon::Camera, SIDEBAR_TEXT);
                p.text(Pos2::new(scan_rect.left() + 37.0, scan_rect.center().y - 0.5), Align2::LEFT_CENTER, "Scan document", font(Weight::SemiBold, 11.8), SIDEBAR_TEXT);
                if scan_resp.clicked() {
                    #[cfg(target_os = "android")]
                    crate::android_bridge::open_camera();
                }
            }
            return;
        }

        if self.hits.is_empty() {
            let cx = list_rect.center().x;
            let cy = list_rect.top() + 62.0;
            p.circle_filled(Pos2::new(cx, cy), 24.0, SIDEBAR_CARD);
            paint_icon(p, Rect::from_center_size(Pos2::new(cx, cy), Vec2::splat(20.0)), Icon::Search, SIDEBAR_MUTED);
            p.text(Pos2::new(cx, cy + 44.0), Align2::CENTER_CENTER, "No matches", font(Weight::SemiBold, 12.5), SIDEBAR_TEXT);
            let line_font = font(Weight::Regular, 10.5);
            let line = format!("Nothing here matches “{}”.", truncate(p, &query, &line_font, list_rect.width() - 44.0));
            p.text(Pos2::new(cx, cy + 64.0), Align2::CENTER_CENTER, line, line_font, SIDEBAR_MUTED);
            p.text(Pos2::new(cx, cy + 80.0), Align2::CENTER_CENTER, "Try fewer words or check the spelling.", font(Weight::Regular, 10.5), SIDEBAR_MUTED);
            return;
        }

        let mut hit_pages = std::collections::BTreeSet::new();
        for hit in &self.hits {
            hit_pages.insert(hit.page);
        }
        let noun = if self.hits.len() == 1 { "match" } else { "matches" };
        let page_noun = if hit_pages.len() == 1 { "page" } else { "pages" };
        let header = format!("{} {} on {} {}", self.hits.len(), noun, hit_pages.len(), page_noun);
        p.text(
            Pos2::new(list_rect.left() + 8.0, list_rect.top() + 8.0),
            Align2::LEFT_CENTER,
            header,
            font(Weight::SemiBold, 9.5),
            SIDEBAR_MUTED,
        );
        p.text(
            Pos2::new(list_rect.right() - 8.0, list_rect.top() + 8.0),
            Align2::RIGHT_CENTER,
            "Enter = next",
            font(Weight::Regular, 9.5),
            SIDEBAR_MUTED,
        );

        let rows_rect = Rect::from_min_max(Pos2::new(list_rect.left(), list_rect.top() + 24.0), list_rect.max);
        if rows_rect.height() <= 20.0 {
            return;
        }
        let row_h = 58.0;
        let total_h = self.hits.len() as f32 * row_h + 4.0;
        let list_w = rows_rect.width();
        let reveal = self.reveal_hit.take();
        let current = self.current_hit;
        let hits = self.hits.clone();
        let doc_generation = self.doc.as_ref().map(|d| d.generation).unwrap_or(0);
        let mut clicked_hit: Option<usize> = None;

        let mut list_ui = ui.new_child(
            UiBuilder::new()
                .max_rect(rows_rect)
                .layout(Layout::top_down(Align::Min)),
        );
        list_ui.set_clip_rect(rows_rect);
        ScrollArea::vertical()
            .id_salt(("results_scroll", doc_generation))
            .auto_shrink([false, false])
            .scroll_bar_visibility(ScrollBarVisibility::VisibleWhenNeeded)
            .show_viewport(&mut list_ui, |ui, viewport| {
                ui.set_min_size(Vec2::new(list_w, total_h));
                let origin = ui.min_rect().left_top();
                if let Some(target) = reveal {
                    if target < hits.len() {
                        let target_rect = Rect::from_min_size(
                            origin + Vec2::new(0.0, target as f32 * row_h),
                            Vec2::new(list_w, row_h - 4.0),
                        );
                        let fully_visible = target_rect.top() >= viewport.min.y + 2.0
                            && target_rect.bottom() <= viewport.max.y - 2.0;
                        if !fully_visible {
                            ui.scroll_to_rect(target_rect, Some(Align::Center));
                        }
                    }
                }
                let first = ((viewport.min.y / row_h).floor().max(0.0) as usize).min(hits.len());
                let last = (((viewport.max.y / row_h).ceil().max(0.0) as usize) + 1).min(hits.len());
                let painter = ui.painter().clone();

                for i in first..last {
                    let hit = &hits[i];
                    let row_rect = Rect::from_min_size(
                        origin + Vec2::new(0.0, i as f32 * row_h),
                        Vec2::new(list_w, row_h - 4.0),
                    );
                    let resp = ui.interact(row_rect, ui.scope_id().with(("result_row", i)), Sense::click());
                    if resp.clicked() {
                        clicked_hit = Some(i);
                    }
                    let active = current == Some(i);
                    let hovered = resp.hovered();
                    if active {
                        painter.rect_filled(row_rect, CornerRadius::same(10), SIDEBAR_ACTIVE);
                        let bar = Rect::from_min_size(row_rect.left_top() + Vec2::new(3.0, 12.0), Vec2::new(3.0, row_rect.height() - 24.0));
                        painter.rect_filled(bar, CornerRadius::same(2), ACCENT);
                    } else if hovered {
                        painter.rect_filled(row_rect, CornerRadius::same(10), SIDEBAR_HOVER);
                    }
                    painter.text(
                        Pos2::new(row_rect.left() + 14.0, row_rect.top() + 11.0),
                        Align2::LEFT_CENTER,
                        format!("Page {}", hit.page + 1),
                        font(Weight::SemiBold, 9.0),
                        if active { ACCENT_HOVER } else { SIDEBAR_MUTED },
                    );

                    let base_color = if active { Color32::from_rgb(236, 241, 246) } else { SIDEBAR_TEXT };
                    let match_color = if active { Color32::from_rgb(255, 196, 170) } else { ACCENT_HOVER };
                    let regular = || TextFormat {
                        font_id: font(Weight::Regular, 11.2),
                        color: base_color,
                        ..Default::default()
                    };
                    let strong = || TextFormat {
                        font_id: font(Weight::SemiBold, 11.2),
                        color: match_color,
                        ..Default::default()
                    };
                    let mut job = LayoutJob::default();
                    job.wrap.max_width = (row_rect.width() - 24.0).max(40.0);
                    job.wrap.max_rows = 2;
                    job.wrap.break_anywhere = false;
                    if let Some(page_text) = self.text_index.as_ref().and_then(|idx| idx.get(hit.page)) {
                        let (before, matched, after) = search::snippet(page_text, hit.start, hit.end, 26, 58);
                        if !before.is_empty() {
                            job.append(&before, 0.0, regular());
                            job.append(" ", 0.0, regular());
                        }
                        job.append(&matched, 0.0, strong());
                        if !after.is_empty() {
                            job.append(" ", 0.0, regular());
                            job.append(&after, 0.0, regular());
                        }
                    }
                    let galley = painter.layout_job(job);
                    painter.galley(Pos2::new(row_rect.left() + 14.0, row_rect.top() + 21.0), galley, base_color);
                }
            });

        if let Some(i) = clicked_hit {
            self.jump_to_hit(i);
        }
    }

    // -----------------------------------------------------------------------
    // Toolbar
    // -----------------------------------------------------------------------

    fn update_tooltip(&self) -> String {
        match &self.updater.phase {
            UpdatePhase::Checking { .. } => "Checking for updates…".to_owned(),
            UpdatePhase::Available { release } => {
                format!("Update available: Paperlane v{} — click to review", release.version)
            }
            UpdatePhase::Downloading { release, .. } => {
                format!("Downloading Paperlane v{}…", release.version)
            }
            UpdatePhase::Ready { release, .. } => {
                format!("Paperlane v{} is ready to install — click to finish", release.version)
            }
            UpdatePhase::Installing => "Restarting to install the update…".to_owned(),
            UpdatePhase::UpToDate { latest } => format!("Paperlane v{latest} is up to date"),
            UpdatePhase::Failed { .. } => "Couldn't check for updates — click to try again".to_owned(),
            UpdatePhase::Idle => "Check for updates".to_owned(),
        }
    }

    fn toolbar_ui(&mut self, ui: &mut Ui) {
        let rect = ui.max_rect();
        let p = ui.painter().clone();
        p.rect_filled(rect, CornerRadius::ZERO, TOOLBAR);
        p.line_segment([rect.left_bottom(), rect.right_bottom()], Stroke::new(1.0, TOOLBAR_LINE));

        let inner = rect.shrink2(Vec2::new(18.0, 0.0));
        let cy = rect.center().y;

        // Left: sidebar toggle, divider, document title.
        let toggle_rect = Rect::from_min_size(Pos2::new(inner.left(), cy - 17.0), Vec2::splat(34.0));
        let toggle_resp = ui
            .scope_builder(
                UiBuilder::new().max_rect(toggle_rect).layout(Layout::left_to_right(Align::Center)),
                |ui| icon_button(ui, Icon::Sidebar, "Toggle pages sidebar  ·  Ctrl+B", self.sidebar_open, true),
            )
            .inner;
        if toggle_resp.clicked() {
            self.sidebar_open = !self.sidebar_open;
        }

        let divider_x = inner.left() + 49.0;
        p.line_segment([Pos2::new(divider_x, cy - 15.0), Pos2::new(divider_x, cy + 15.0)], Stroke::new(1.0, TOOLBAR_LINE));

        let right_reserve = 760.0;
        let title_x = divider_x + 15.0;
        let title_max = (inner.right() - right_reserve - title_x).max(48.0);
        let has_doc = self.doc.is_some();
        if let Some(doc) = &self.doc {
            let title_font = font(Weight::SemiBold, 14.0);
            let title = truncate(&p, &doc.name, &title_font, title_max);
            p.text(Pos2::new(title_x, cy - 9.0), Align2::LEFT_CENTER, title, title_font, TEXT);
            let noun = if doc.page_count() == 1 { "page" } else { "pages" };
            let meta_font = font(Weight::Regular, 10.5);
            let meta_full = format!(
                "{} {}  ·  {}  ·  {}",
                doc.page_count(),
                noun,
                format_file_size(doc.size_bytes),
                doc.version_label
            );
            let meta = if title_max > 250.0 {
                meta_full
            } else {
                format!("{} {}", doc.page_count(), noun)
            };
            let meta = truncate(&p, &meta, &meta_font, title_max);
            p.text(Pos2::new(title_x, cy + 10.0), Align2::LEFT_CENTER, meta, meta_font, MUTED);
        } else {
            p.text(Pos2::new(title_x, cy - 9.0), Align2::LEFT_CENTER, "No document open", font(Weight::SemiBold, 14.0), TEXT);
            p.text(Pos2::new(title_x, cy + 10.0), Align2::LEFT_CENTER, "Open a PDF to start reading", font(Weight::Regular, 10.5), MUTED);
        }
        let _ = has_doc;

        // Right: controls laid out from the right edge inward.
        let right_rect = Rect::from_min_max(
            Pos2::new((inner.right() - 756.0).max(divider_x + 70.0), rect.top()),
            Pos2::new(inner.right(), rect.bottom()),
        );
        let mut right_ui = ui.new_child(
            UiBuilder::new()
                .max_rect(right_rect)
                .layout(Layout::right_to_left(Align::Center)),
        );
        right_ui.set_clip_rect(Rect::from_min_max(Pos2::new(rect.left(), rect.top()), Pos2::new(rect.right(), rect.bottom())));
        right_ui.spacing_mut().item_spacing.x = 6.0;
        let doc_available = has_doc;
        let count = self.page_count();
        let at_first = self.page == 0;
        let at_last = count == 0 || self.page + 1 >= count;

        // Updates: rightmost so a waiting update is easy to spot.
        let update_tip = self.update_tooltip();
        let update_ctx = ui.ctx().clone();
        if icon_button(
            &mut right_ui,
            Icon::Update,
            &update_tip,
            self.updater.dialog_open || self.updater.has_update(),
            true,
        )
        .clicked()
        {
            self.updater.open_dialog(&update_ctx);
        }

        // Rotate.
        if icon_button(&mut right_ui, Icon::Rotate, "Rotate clockwise  ·  R", self.rotation != 0, doc_available).clicked() {
            self.rotate_cw();
        }
        // Print.
        if icon_button(&mut right_ui, Icon::Printer, "Print  ·  Ctrl+P", false, doc_available).clicked() {
            self.open_print_dialog();
        }
        // View mode: continuous scrolling or one page at a time.
        let (view_icon, view_tip) = if self.view_mode == ViewMode::Continuous {
            (Icon::SinglePage, "Switch to single-page view")
        } else {
            (Icon::Continuous, "Switch to continuous scrolling")
        };
        if icon_button(&mut right_ui, view_icon, view_tip, false, doc_available).clicked() {
            self.view_mode = if self.view_mode == ViewMode::Continuous {
                ViewMode::Single
            } else {
                ViewMode::Continuous
            };
            self.pending_scroll = Some(ScrollTarget::Page(self.page));
            self.pinned_page = None;
        }
        // Fit page / fit width.
        if icon_button(&mut right_ui, Icon::FitPage, "Fit whole page  ·  Ctrl+0", self.fit_mode == FitMode::FitPage, doc_available).clicked() {
            self.use_fit(FitMode::FitPage);
        }
        if icon_button(&mut right_ui, Icon::FitWidth, "Fit page width", self.fit_mode == FitMode::FitWidth, doc_available).clicked() {
            self.use_fit(FitMode::FitWidth);
        }
        right_ui.add_space(4.0);
        // Zoom in, label, zoom out.
        if icon_button(&mut right_ui, Icon::Plus, "Zoom in  ·  Ctrl++", doc_available && self.zoom < MAX_ZOOM - 0.005, doc_available).clicked() {
            self.zoom_in();
        }
        if zoom_label_button(&mut right_ui, self.zoom, doc_available).clicked() {
            self.set_zoom_free(1.0);
        }
        if icon_button(&mut right_ui, Icon::Minus, "Zoom out  ·  Ctrl+-", doc_available && self.zoom > MIN_ZOOM + 0.005, doc_available).clicked() {
            self.zoom_out();
        }
        right_ui.add_space(4.0);
        // Thin divider.
        let (sep_rect, _) = right_ui.allocate_exact_size(Vec2::new(1.0, 22.0), Sense::hover());
        right_ui.painter().line_segment([sep_rect.center_top(), sep_rect.center_bottom()], Stroke::new(1.0, TOOLBAR_LINE));
        right_ui.add_space(4.0);

        // Bookmark the current page, and open/close the find bar.
        let ctx = ui.ctx().clone();
        let marked = doc_available && self.is_page_bookmarked(self.page);
        let bookmark_icon = if marked { Icon::BookmarkFilled } else { Icon::Bookmark };
        let bookmark_tip = if marked {
            "Remove bookmark from this page  ·  Ctrl+D"
        } else {
            "Bookmark this page  ·  Ctrl+D"
        };
        if icon_button(&mut right_ui, bookmark_icon, bookmark_tip, marked, doc_available).clicked() {
            self.toggle_bookmark(&ctx);
        }
        if icon_button(
            &mut right_ui,
            Icon::Search,
            "Find in document  ·  Ctrl+F",
            self.find_open,
            doc_available,
        )
        .clicked()
        {
            if self.find_open {
                self.close_find();
            } else {
                self.open_find();
            }
        }
        right_ui.add_space(4.0);
        let (sep2_rect, _) = right_ui.allocate_exact_size(Vec2::new(1.0, 22.0), Sense::hover());
        right_ui.painter().line_segment([sep2_rect.center_top(), sep2_rect.center_bottom()], Stroke::new(1.0, TOOLBAR_LINE));
        right_ui.add_space(4.0);

        // Page navigation.
        if icon_button(&mut right_ui, Icon::Last, "Last page  ·  End", doc_available && !at_last, doc_available).clicked() {
            self.go_to_page(count.saturating_sub(1));
        }
        if icon_button(&mut right_ui, Icon::Right, "Next page  ·  →", doc_available && !at_last, doc_available).clicked() {
            self.next_page();
        }

        // Page number field + total.
        let (nav_rect, _) = right_ui.allocate_exact_size(Vec2::new(94.0, 34.0), Sense::hover());
        let field_rect = Rect::from_min_size(nav_rect.min + Vec2::new(0.0, 0.0), Vec2::new(54.0, 34.0));
        let painter = right_ui.painter().clone();
        let field_bg = if !doc_available { TOOLBAR_HOVER } else { FIELD_BG };
        painter.rect_filled(field_rect, CornerRadius::same(9), field_bg);
        painter.rect_stroke(field_rect, CornerRadius::same(9), Stroke::new(1.0, FIELD_BORDER), StrokeKind::Inside);
        let edit_rect = field_rect.shrink2(Vec2::new(3.0, 3.0));
        let mut edit_resp = None;
        if doc_available {
            let edit = TextEdit::singleline(&mut self.page_field)
                .id_salt("page_number_field")
                .frame(Frame::NONE)
                .desired_width(edit_rect.width())
                .font(font(Weight::SemiBold, 12.5))
                .text_color(TEXT)
                .align(Align2::CENTER_CENTER)
                .margin(Margin::symmetric(2, 2));
            let mut edit_ui = right_ui.new_child(
                UiBuilder::new()
                    .id_salt("page_field_ui")
                    .max_rect(edit_rect)
                    .layout(Layout::centered_and_justified(egui::Direction::LeftToRight)),
            );
            edit_ui.set_clip_rect(edit_rect);
            let resp = edit_ui.add(edit);
            edit_resp = Some(resp);
        } else {
            painter.text(field_rect.center() - Vec2::new(0.0, 0.5), Align2::CENTER_CENTER, "–", font(Weight::SemiBold, 12.5), FAINT);
        }
        painter.text(
            Pos2::new(nav_rect.left() + 63.0, nav_rect.center().y - 0.5),
            Align2::LEFT_CENTER,
            if doc_available { format!("/ {count}") } else { "/ –".to_owned() },
            font(Weight::Medium, 11.5),
            MUTED,
        );
        if let Some(resp) = edit_resp {
            let focused_before = self.page_field_focused;
            let focused_now = resp.has_focus();
            if focused_now && !focused_before {
                self.page_field = format!("{}", self.page + 1);
            }
            let enter = right_ui.input(|i| i.key_pressed(Key::Enter));
            if focused_now && enter {
                self.commit_page_field();
                resp.surrender_focus();
                self.page_field_focused = false;
            } else if resp.lost_focus() {
                if enter {
                    self.commit_page_field();
                } else {
                    self.page_field = format!("{}", self.page + 1);
                }
                self.page_field_focused = false;
            } else {
                self.page_field_focused = focused_now;
                if !focused_now {
                    self.page_field = format!("{}", self.page + 1);
                }
            }
            if focused_now {
                right_ui.painter().rect_stroke(field_rect, CornerRadius::same(9), Stroke::new(1.5, ACCENT), StrokeKind::Inside);
            }
        } else {
            self.page_field_focused = false;
        }

        if icon_button(&mut right_ui, Icon::Left, "Previous page  ·  ←", doc_available && !at_first, doc_available).clicked() {
            self.prev_page();
        }
        if icon_button(&mut right_ui, Icon::First, "First page  ·  Home", doc_available && !at_first, doc_available).clicked() {
            self.go_to_page(0);
        }
    }

    // -----------------------------------------------------------------------
    // Status bar
    // -----------------------------------------------------------------------

    fn status_ui(&mut self, ui: &mut Ui) {
        let rect = ui.max_rect();
        let p = ui.painter().clone();
        p.rect_filled(rect, CornerRadius::ZERO, STATUS_BG);
        p.line_segment([rect.left_top(), rect.right_top()], Stroke::new(1.0, TOOLBAR_LINE));
        let cy = rect.center().y;

        if let Some(doc) = &self.doc {
            let idx = self.page.min(doc.page_count() - 1);
            let (rw, rh) = doc.pages[idx].render_size(self.rotation);
            p.circle_filled(Pos2::new(rect.left() + 22.0, cy), 3.0, ACCENT);
            p.text(
                Pos2::new(rect.left() + 33.0, cy - 0.5),
                Align2::LEFT_CENTER,
                format!("Page {} of {}", idx + 1, doc.page_count()),
                font(Weight::SemiBold, 11.5),
                TEXT,
            );
            let page_label = format!("{} × {} pt", rw.round() as i32, rh.round() as i32);
            let page_galley = p.layout_no_wrap(format!("Page {} of {}", idx + 1, doc.page_count()), font(Weight::SemiBold, 11.5), TEXT);
            let x = rect.left() + 33.0 + page_galley.size().x + 16.0;
            let page_label_width = p.layout_no_wrap(page_label.clone(), font(Weight::Regular, 11.0), MUTED).size().x;
            p.text(Pos2::new(x, cy - 0.5), Align2::LEFT_CENTER, page_label, font(Weight::Regular, 11.0), MUTED);
            if self.rotation != 0 {
                let x2 = x + page_label_width + 16.0;
                p.text(Pos2::new(x2, cy - 0.5), Align2::LEFT_CENTER, format!("Rotated {}°", self.rotation), font(Weight::Medium, 11.0), ACCENT_DARK);
            }

            let hint = match self.view_mode {
                ViewMode::Continuous => "Scroll to read  ·  Ctrl+scroll to zoom  ·  Ctrl+O to open",
                ViewMode::Single => "← → to turn pages  ·  Ctrl+scroll to zoom  ·  Ctrl+O to open",
            };
            let hint_font = font(Weight::Regular, 10.8);
            let hint_max = rect.width() * 0.5;
            let hint = truncate(&p, hint, &hint_font, hint_max);
            p.text(Pos2::new(rect.right() - 20.0, cy - 0.5), Align2::RIGHT_CENTER, hint, hint_font, MUTED);
        } else {
            p.text(Pos2::new(rect.left() + 20.0, cy - 0.5), Align2::LEFT_CENTER, "No document open", font(Weight::SemiBold, 11.5), TEXT);
            p.text(Pos2::new(rect.right() - 20.0, cy - 0.5), Align2::RIGHT_CENTER, "Open a PDF or drop it anywhere in this window", font(Weight::Regular, 10.8), MUTED);
        }
    }

    // -----------------------------------------------------------------------
    // Document canvas
    // -----------------------------------------------------------------------

    fn canvas_ui(&mut self, ui: &mut Ui) {
        let canvas = ui.max_rect();
        let p = ui.painter().clone();
        p.rect_filled(canvas, CornerRadius::ZERO, CANVAS);

        // Subtle dotted paper backdrop.
        let step = 26.0;
        let mut y = canvas.top() + 13.0;
        while y < canvas.bottom() {
            let mut x = canvas.left() + 13.0;
            while x < canvas.right() {
                p.circle_filled(Pos2::new(x, y), 1.05, CANVAS_DOT);
                x += step;
            }
            y += step;
        }

        if self.doc.is_none() {
            self.empty_canvas_ui(ui, canvas);
            return;
        }

        // Ctrl + scroll (or trackpad pinch) zooms around the document.
        let hovered = ui.rect_contains_pointer(canvas);
        let (mod_key, scroll_y, pinch) = ui.input(|i| {
            (
                i.modifiers.command || i.modifiers.ctrl,
                i.smooth_scroll_delta.y,
                i.zoom_delta(),
            )
        });
        if hovered && mod_key && scroll_y.abs() > 0.05 {
            let factor = (scroll_y * 0.0022).exp();
            let target = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
            self.set_zoom_free(target);
            ui.input_mut(|i| {
                i.smooth_scroll_delta = Vec2::ZERO;
            });
        } else if self.compact && hovered && !mod_key && (pinch - 1.0).abs() > 0.002 {
            // Two-finger pinch on a touch screen.
            let target = (self.zoom * pinch).clamp(MIN_ZOOM, MAX_ZOOM);
            self.set_zoom_free(target);
        }

        let (cur_w_pt, cur_h_pt) = {
            let doc = self.doc.as_ref().unwrap();
            let idx = self.page.min(doc.page_count() - 1);
            doc.pages[idx].render_size(self.rotation)
        };

        // Fit modes are recalculated from the live canvas size. The side and bottom
        // margins leave room for page-turn buttons and scrolling without covering ink.
        let (side_margin, vert_margin) = if self.compact { (26.0, 20.0) } else { (96.0, 48.0) };
        let avail_w = (canvas.width() - side_margin).max(120.0);
        let avail_h = (canvas.height() - vert_margin).max(120.0);
        let base_w = cur_w_pt * PT_TO_PX;
        let base_h = cur_h_pt * PT_TO_PX;
        let fit_zoom = match self.fit_mode {
            FitMode::FitWidth => avail_w / base_w,
            FitMode::FitPage => (avail_w / base_w).min(avail_h / base_h),
            FitMode::Free => self.zoom,
        };
        self.zoom = fit_zoom.clamp(MIN_ZOOM, MAX_ZOOM);

        match self.view_mode {
            ViewMode::Continuous => self.continuous_canvas(ui, canvas),
            ViewMode::Single => self.single_canvas(ui, canvas),
        }
    }

    fn empty_canvas_ui(&mut self, ui: &mut Ui, canvas: Rect) {
        let ctx = ui.ctx().clone();
        let p = ui.painter().clone();
        let center = canvas.center();
        let card_w = (canvas.width() - 36.0).clamp(260.0, 450.0);
        let card = Rect::from_center_size(center, Vec2::new(card_w, 320.0));
        p.rect_filled(card.translate(Vec2::new(0.0, 10.0)).expand(8.0), CornerRadius::same(26), Color32::from_rgba_unmultiplied(23, 35, 48, 14));
        p.rect_filled(card, CornerRadius::same(22), Color32::from_rgb(250, 247, 241));
        p.rect_stroke(card, CornerRadius::same(22), Stroke::new(1.0, TOOLBAR_LINE), StrokeKind::Inside);

        let icon_center = Pos2::new(center.x, card.top() + 84.0);
        p.circle_filled(icon_center, 42.0, ACCENT_SOFT);
        let icon_rect = Rect::from_center_size(icon_center, Vec2::splat(38.0));
        paint_icon(&p, icon_rect, Icon::FileText, ACCENT);

        p.text(Pos2::new(center.x, card.top() + 156.0), Align2::CENTER_CENTER, "Open a PDF to start reading", font(Weight::DisplaySemiBold, 23.0), INK);
        p.text(
            Pos2::new(center.x, card.top() + 186.0),
            Align2::CENTER_CENTER,
            "Choose a file from your computer, or drop a PDF",
            font(Weight::Regular, 12.5),
            MUTED,
        );
        p.text(
            Pos2::new(center.x, card.top() + 205.0),
            Align2::CENTER_CENTER,
            "anywhere in this window. Everything stays on this device.",
            font(Weight::Regular, 12.5),
            MUTED,
        );

        let btn_rect = Rect::from_center_size(Pos2::new(center.x, card.bottom() - 50.0), Vec2::new(164.0, 42.0));
        let resp = ui
            .scope_builder(
                UiBuilder::new().max_rect(btn_rect).layout(Layout::left_to_right(Align::Center)),
                |ui| accent_button(ui, 164.0, "Open PDF", Some(Icon::Folder)),
            )
            .inner;
        if resp.clicked() {
            self.open_dialog(&ctx);
        }
    }

    fn page_display_size(&self, index: usize) -> Vec2 {
        let doc = self.doc.as_ref().unwrap();
        let (w_pt, h_pt) = doc.pages[index].render_size(self.rotation);
        Vec2::new(w_pt * PT_TO_PX * self.zoom, h_pt * PT_TO_PX * self.zoom)
    }

    fn continuous_canvas(&mut self, ui: &mut Ui, canvas: Rect) {
        let ctx = ui.ctx().clone();
        let Some(doc) = self.doc.as_ref() else {
            return;
        };
        let count = doc.page_count();
        let page_pts: Vec<(f32, f32)> = doc.pages.iter().map(|p| (p.width_pt, p.height_pt)).collect();
        let sizes: Vec<Vec2> = (0..count).map(|i| self.page_display_size(i)).collect();
        let mut tops = Vec::with_capacity(count);
        let mut y = PAGE_PAD_TOP;
        for size in &sizes {
            tops.push(y);
            y += size.y + PAGE_GAP;
        }
        let total_h = (y - PAGE_GAP + PAGE_PAD_BOTTOM).max(canvas.height());
        let max_w = sizes.iter().map(|s| s.x).fold(0.0_f32, f32::max);
        let content_w = canvas.width().max(max_w + PAGE_PAD_X * 2.0);

        let pending = self.pending_scroll.take();
        let jumped = pending.is_some();
        let highlight_hits: Vec<Hit> = if self.find_open { self.hits.clone() } else { Vec::new() };
        let current_hit = self.current_hit;

        let mut area = ScrollArea::both()
            .id_salt("doc_scroll_continuous")
            .auto_shrink([false, false])
            .scroll_bar_visibility(ScrollBarVisibility::VisibleWhenNeeded);
        if let Some(target) = pending {
            match target {
                ScrollTarget::Page(idx) => {
                    let idx = idx.min(count.saturating_sub(1));
                    let offset = (tops[idx] - PAGE_PAD_TOP + 1.0).max(0.0);
                    area = area.vertical_scroll_offset(offset);
                }
                ScrollTarget::Point { page, x_frac, y_frac } => {
                    let idx = page.min(count.saturating_sub(1));
                    let page_left = (content_w - sizes[idx].x) * 0.5;
                    let px = page_left + x_frac * sizes[idx].x;
                    let py = tops[idx] + y_frac * sizes[idx].y;
                    let v = (py - canvas.height() * 0.32).clamp(0.0, (total_h - canvas.height()).max(0.0));
                    let h = (px - (canvas.width() - 56.0) * 0.5).clamp(0.0, (content_w - canvas.width()).max(0.0));
                    area = area.vertical_scroll_offset(v).horizontal_scroll_offset(h);
                }
            }
        }

        let zoom = self.zoom;
        let rotation = self.rotation;
        let ppp = ctx.pixels_per_point();
        let mut visible: Vec<usize> = Vec::new();
        let mut center_page: Option<usize> = None;

        let doc_generation = doc.generation;
        let scroll_output = area.show_viewport(ui, |ui, viewport| {
            ui.set_min_size(Vec2::new(content_w, total_h));
            let origin = ui.min_rect().left_top();
            let v_min = viewport.min.y - 4.0;
            let v_max = viewport.max.y + 4.0;
            for i in 0..count {
                if tops[i] <= v_max && tops[i] + sizes[i].y >= v_min {
                    visible.push(i);
                }
            }
            // Current page = the page showing the most area in the viewport. Ties keep the
            // earlier page, so zooming far out while reading page one does not jump ahead.
            let mut best = 0usize;
            let mut best_overlap = 0.0_f32;
            for i in 0..count {
                let top = tops[i];
                let bottom = top + sizes[i].y;
                let overlap = (bottom.min(viewport.max.y) - top.max(viewport.min.y)).max(0.0);
                if overlap > best_overlap + 0.5 {
                    best_overlap = overlap;
                    best = i;
                }
            }
            center_page = Some(best);

            // Render visible pages first (synchronously, pure Rust CPU rasterisation).
            let mut textures: Vec<Option<TextureId>> = Vec::with_capacity(visible.len());
            if let Some(doc) = self.doc.as_mut() {
                for &idx in &visible {
                    textures.push(doc.ensure_page(&ctx, idx, zoom, rotation, ppp));
                }
            }

            let painter = ui.painter().clone();
            for (slot, &idx) in visible.iter().enumerate() {
                let page_rect = Rect::from_min_size(
                    origin + Vec2::new((content_w - sizes[idx].x) * 0.5, tops[idx]),
                    sizes[idx],
                );
                paint_page_shadow(&painter, page_rect);
                if let Some(Some(tex_id)) = textures.get(slot) {
                    painter.image(
                        *tex_id,
                        page_rect,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                } else {
                    painter.rect_filled(page_rect, CornerRadius::same(2), WHITE);
                    painter.text(
                        page_rect.center(),
                        Align2::CENTER_CENTER,
                        "Couldn't draw this page",
                        font(Weight::Medium, 12.0),
                        MUTED,
                    );
                }
                // Search matches sit on top of the page so they stay aligned at any zoom or
                // rotation.
                if !highlight_hits.is_empty() {
                    for (hi, hit) in highlight_hits.iter().enumerate() {
                        if hit.page != idx {
                            continue;
                        }
                        let is_current = current_hit == Some(hi);
                        for b in &hit.boxes {
                            let r = page_box_to_screen(*b, page_pts[idx], rotation, page_rect);
                            paint_highlight(&painter, r.intersect(page_rect), is_current);
                        }
                    }
                }
            }
            let _ = doc_generation;
        });

        let offset_y = scroll_output.state.clamped_offset().y;
        if jumped {
            self.last_scroll_y = offset_y;
        } else {
            if (offset_y - self.last_scroll_y).abs() > 0.75 {
                // The reader scrolled by hand, so the page indicator follows the viewport again.
                self.pinned_page = None;
            }
            self.last_scroll_y = offset_y;
        }
        if let Some(doc) = self.doc.as_mut() {
            doc.trim_textures(&visible);
        }
        if !jumped {
            if let Some(idx) = center_page {
                let effective = match self.pinned_page {
                    Some(pin) if visible.contains(&pin) => pin,
                    _ => idx,
                };
                if effective != self.page {
                    self.page = effective;
                    if !self.page_field_focused {
                        self.page_field = format!("{}", effective + 1);
                    }
                }
            }
        }
    }

    fn single_canvas(&mut self, ui: &mut Ui, canvas: Rect) {
        let ctx = ui.ctx().clone();
        let Some(doc) = self.doc.as_ref() else {
            return;
        };
        let count = doc.page_count();
        let idx = self.page.min(count.saturating_sub(1));
        let page_pt = (doc.pages[idx].width_pt, doc.pages[idx].height_pt);
        let page_size = self.page_display_size(idx);
        let content_size = Vec2::new(
            canvas.width().max(page_size.x + PAGE_PAD_X * 2.0),
            canvas.height().max(page_size.y + PAGE_PAD_TOP + PAGE_PAD_BOTTOM),
        );
        let pending = self.pending_scroll.take();
        let ppp = ctx.pixels_per_point();
        let highlight_hits: Vec<Hit> = if self.find_open { self.hits.clone() } else { Vec::new() };
        let current_hit = self.current_hit;

        let mut area = ScrollArea::both()
            .id_salt("doc_scroll_single")
            .auto_shrink([false, false])
            .scroll_bar_visibility(ScrollBarVisibility::VisibleWhenNeeded);
        if let Some(target) = pending {
            let (mut v_off, mut h_off) = (0.0_f32, 0.0_f32);
            if let ScrollTarget::Point { x_frac, y_frac, .. } = target {
                let page_left = (content_size.x - page_size.x) * 0.5;
                let page_top = (content_size.y - page_size.y) * 0.5;
                let px = page_left + x_frac * page_size.x;
                let py = page_top + y_frac * page_size.y;
                v_off = (py - canvas.height() * 0.32).clamp(0.0, (content_size.y - canvas.height()).max(0.0));
                h_off = (px - (canvas.width() - 56.0) * 0.5).clamp(0.0, (content_size.x - canvas.width()).max(0.0));
            }
            area = area.vertical_scroll_offset(v_off).horizontal_scroll_offset(h_off);
        }
        let zoom = self.zoom;
        let rotation = self.rotation;
        area.show_viewport(ui, |ui, viewport| {
            ui.set_min_size(content_size);
            let origin = ui.min_rect().left_top();
            let pos = origin + Vec2::new((content_size.x - page_size.x) * 0.5, (content_size.y - page_size.y) * 0.5);
            let page_rect = Rect::from_min_size(pos, page_size);
            // Only rasterise when the page actually intersects the visible viewport.
            let visible = page_rect.intersects(Rect::from_min_size(viewport.min, viewport.size()));
            let texture = if visible {
                self.doc
                    .as_mut()
                    .and_then(|d| d.ensure_page(&ctx, idx, zoom, rotation, ppp))
            } else {
                None
            };
            let painter = ui.painter().clone();
            paint_page_shadow(&painter, page_rect);
            if let Some(tex_id) = texture {
                painter.image(
                    tex_id,
                    page_rect,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
            } else {
                painter.rect_filled(page_rect, CornerRadius::same(2), WHITE);
            }
            if !highlight_hits.is_empty() {
                for (hi, hit) in highlight_hits.iter().enumerate() {
                    if hit.page != idx {
                        continue;
                    }
                    let is_current = current_hit == Some(hi);
                    for b in &hit.boxes {
                        let r = page_box_to_screen(*b, page_pt, rotation, page_rect);
                        paint_highlight(&painter, r.intersect(page_rect), is_current);
                    }
                }
            }
        });
        if let Some(doc) = self.doc.as_mut() {
            doc.trim_textures(&[idx]);
        }

        // Floating page-turn buttons in the canvas margins (the compact bar has its own).
        if !self.compact {
            let cy = canvas.center().y;
            let left_rect = Rect::from_center_size(Pos2::new(canvas.left() + 24.0, cy), Vec2::splat(38.0));
            let right_rect = Rect::from_center_size(Pos2::new(canvas.right() - 24.0, cy), Vec2::splat(38.0));
            let left = overlay_round_button(ui, left_rect, Icon::Left, idx > 0, "Previous page  ·  ←");
            if left.clicked() {
                self.prev_page();
            }
            let right = overlay_round_button(ui, right_rect, Icon::Right, idx + 1 < count, "Next page  ·  →");
            if right.clicked() {
                self.next_page();
            }
        }
    }

    // -----------------------------------------------------------------------
    // Dialogs & overlays
    // -----------------------------------------------------------------------

    fn error_dialog_ui(&mut self, ctx: &Context) {
        let Some(dialog) = self.error_dialog.take() else {
            return;
        };
        let mut close = false;
        let mut choose_another = false;
        let modal_w = (ctx.content_rect().width() - 100.0).clamp(250.0, 380.0);
        let modal = egui::Modal::new(Id::unique("paperlane_error_modal"))
            .backdrop_color(Color32::from_rgba_unmultiplied(12, 18, 26, 150))
            .frame(
                Frame::new()
                    .fill(INK)
                    .inner_margin(Margin::same(26))
                    .corner_radius(CornerRadius::same(16))
                    .stroke(Stroke::new(1.0, SIDEBAR_BORDER)),
            )
            .show(ctx, |ui| {
                ui.set_width(modal_w);
                let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::hover());
                let icon_center = icon_rect.center();
                ui.painter().circle_filled(icon_center, 22.0, Color32::from_rgba_unmultiplied(226, 98, 63, 44));
                paint_icon(ui.painter(), Rect::from_center_size(icon_center, Vec2::splat(24.0)), Icon::Warning, ACCENT_HOVER);
                ui.add_space(10.0);
                ui.label(egui::RichText::new(&dialog.title).font(font(Weight::DisplaySemiBold, 21.0)).color(Color32::from_rgb(248, 244, 238)));
                ui.add_space(8.0);
                ui.label(egui::RichText::new(&dialog.message).font(font(Weight::Regular, 12.5)).color(SIDEBAR_TEXT));
                ui.add_space(20.0);
                ui.horizontal(|ui| {
                    if ui.add(modal_secondary_button("Close")).clicked() {
                        close = true;
                    }
                    if ui.add(modal_primary_button("Choose another PDF")).clicked() {
                        choose_another = true;
                    }
                });
            });
        let _ = modal;

        if choose_another {
            self.open_dialog(ctx);
        } else if !close {
            self.error_dialog = Some(dialog);
        }
    }

    fn password_dialog_ui(&mut self, ctx: &Context) {
        let Some(mut prompt) = self.password_prompt.take() else {
            return;
        };
        let mut submit = false;
        let mut cancel = false;
        let modal_w = (ctx.content_rect().width() - 100.0).clamp(250.0, 380.0);
        egui::Modal::new(Id::unique("paperlane_password_modal"))
            .backdrop_color(Color32::from_rgba_unmultiplied(12, 18, 26, 150))
            .frame(
                Frame::new()
                    .fill(INK)
                    .inner_margin(Margin::same(26))
                    .corner_radius(CornerRadius::same(16))
                    .stroke(Stroke::new(1.0, SIDEBAR_BORDER)),
            )
            .show(ctx, |ui| {
                ui.set_width(modal_w);
                let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::hover());
                let icon_center = icon_rect.center();
                ui.painter().circle_filled(icon_center, 22.0, Color32::from_rgba_unmultiplied(226, 98, 63, 44));
                paint_icon(ui.painter(), Rect::from_center_size(icon_center, Vec2::splat(22.0)), Icon::Lock, ACCENT_HOVER);
                ui.add_space(10.0);
                ui.label(egui::RichText::new("This PDF is locked").font(font(Weight::DisplaySemiBold, 21.0)).color(Color32::from_rgb(248, 244, 238)));
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(format!("Enter the password for {} to open it.", prompt.name))
                        .font(font(Weight::Regular, 12.5))
                        .color(SIDEBAR_TEXT),
                );
                ui.add_space(14.0);
                let field_frame = Frame::new()
                    .fill(FIELD_BG)
                    .corner_radius(CornerRadius::same(9))
                    .inner_margin(Margin::symmetric(12, 9));
                let resp = field_frame
                    .show(ui, |ui| {
                        ui.add(
                            TextEdit::singleline(&mut prompt.input)
                                .id_salt("pdf_password_field")
                                .frame(Frame::NONE)
                                .desired_width(f32::INFINITY)
                                .font(font(Weight::Medium, 13.0))
                                .text_color(TEXT)
                                .password(true)
                                .hint_text(egui::RichText::new("Password").color(FAINT)),
                        )
                    })
                    .inner;
                if !prompt.focus_requested {
                    resp.request_focus();
                    prompt.focus_requested = true;
                }
                if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    submit = true;
                }
                if let Some(err) = &prompt.error {
                    ui.add_space(7.0);
                    ui.label(egui::RichText::new(err).font(font(Weight::Medium, 11.5)).color(ACCENT_HOVER));
                }
                ui.add_space(18.0);
                ui.horizontal(|ui| {
                    if ui.add(modal_secondary_button("Cancel")).clicked() {
                        cancel = true;
                    }
                    if ui.add(modal_primary_button("Unlock PDF")).clicked() {
                        submit = true;
                    }
                });
            });

        if submit && !cancel {
            match Pdf::new_with_password(prompt.bytes.clone(), &prompt.input) {
                Ok(pdf) => {
                    let size = prompt.bytes.len() as u64;
                    self.install_document(pdf, prompt.name, prompt.path, size, true, ctx, true);
                }
                Err(_) => {
                    prompt.error = Some("That password didn't work. Check it and try again.".to_owned());
                    prompt.input.clear();
                    prompt.focus_requested = false;
                    self.password_prompt = Some(prompt);
                }
            }
        } else if !cancel {
            self.password_prompt = Some(prompt);
        }
    }

    fn print_dialog_ui(&mut self, ctx: &Context) {
        let Some(mut dialog) = self.print_dialog.take() else {
            return;
        };
        let count = self.page_count();
        let current_page = (self.page + 1).clamp(1, count.max(1));
        let doc_name = self
            .doc
            .as_ref()
            .map(|d| d.name.clone())
            .unwrap_or_else(|| "Document".to_owned());
        let mut do_print = false;
        let mut cancel = false;
        let modal_w = (ctx.content_rect().width() - 84.0).clamp(280.0, 468.0);

        egui::Modal::new(Id::unique("paperlane_print_modal"))
            .backdrop_color(Color32::from_rgba_unmultiplied(12, 18, 26, 150))
            .frame(
                Frame::new()
                    .fill(INK)
                    .inner_margin(Margin::same(26))
                    .corner_radius(CornerRadius::same(16))
                    .stroke(Stroke::new(1.0, SIDEBAR_BORDER)),
            )
            .show(ctx, |ui| {
                ui.set_width(modal_w);

                // Header: printer mark, title and the document's name.
                ui.horizontal(|ui| {
                    let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::hover());
                    let center = icon_rect.center();
                    ui.painter()
                        .circle_filled(center, 22.0, Color32::from_rgba_unmultiplied(226, 98, 63, 44));
                    paint_icon(
                        ui.painter(),
                        Rect::from_center_size(center, Vec2::splat(22.0)),
                        Icon::Printer,
                        ACCENT_HOVER,
                    );
                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new("Print document")
                                .font(font(Weight::DisplaySemiBold, 21.0))
                                .color(Color32::from_rgb(248, 244, 238)),
                        );
                        ui.add_space(1.0);
                        let name_font = font(Weight::Regular, 11.5);
                        let short = truncate(ui.painter(), &doc_name, &name_font, (modal_w - 102.0).max(80.0));
                        ui.label(
                            egui::RichText::new(short)
                                .font(name_font)
                                .color(SIDEBAR_MUTED),
                        );
                    });
                });
                ui.add_space(18.0);

                section_label(ui, "P A G E S");
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    let gap = ui.spacing().item_spacing.x;
                    let w = ((ui.available_width() - gap * 2.0) / 3.0).max(60.0);
                    let all_label = format!("All pages (1–{count})");
                    if ui
                        .add(
                            print_choice_button(&all_label, dialog.range == PrintRange::All)
                                .min_size(Vec2::new(w, 34.0)),
                        )
                        .clicked()
                    {
                        dialog.range = PrintRange::All;
                        dialog.error = None;
                    }
                    if ui
                        .add(
                            print_choice_button(
                                &format!("Current page ({current_page})"),
                                dialog.range == PrintRange::Current,
                            )
                            .min_size(Vec2::new(w, 34.0)),
                        )
                        .clicked()
                    {
                        dialog.range = PrintRange::Current;
                        dialog.error = None;
                    }
                    if ui
                        .add(
                            print_choice_button("Custom range", dialog.range == PrintRange::Custom)
                                .min_size(Vec2::new(w, 34.0)),
                        )
                        .clicked()
                    {
                        dialog.range = PrintRange::Custom;
                        dialog.error = None;
                    }
                });
                ui.add_space(10.0);
                let custom = dialog.range == PrintRange::Custom;
                let hint_color = if custom { SIDEBAR_TEXT } else { SIDEBAR_MUTED };
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("From")
                            .font(font(Weight::Medium, 11.5))
                            .color(hint_color),
                    );
                    if number_field(ui, "print_from", &mut dialog.custom_from, custom).changed() {
                        dialog.range = PrintRange::Custom;
                        dialog.error = None;
                    }
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new("To")
                            .font(font(Weight::Medium, 11.5))
                            .color(hint_color),
                    );
                    if number_field(ui, "print_to", &mut dialog.custom_to, custom).changed() {
                        dialog.range = PrintRange::Custom;
                        dialog.error = None;
                    }
                    ui.add_space(4.0);
                    let noun = if count == 1 { "page" } else { "pages" };
                    ui.label(
                        egui::RichText::new(format!("of {count} {noun}"))
                            .font(font(Weight::Regular, 11.0))
                            .color(SIDEBAR_MUTED),
                    );
                });
                ui.add_space(14.0);

                section_label(ui, "C O P I E S");
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.add(step_button("−", dialog.copies > 1)).clicked() {
                        dialog.copies = dialog.copies.saturating_sub(1).max(1);
                    }
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(46.0, 32.0), Sense::hover());
                    ui.painter().rect_filled(rect, CornerRadius::same(8), SIDEBAR_CARD);
                    ui.painter().rect_stroke(
                        rect,
                        CornerRadius::same(8),
                        Stroke::new(1.0, SIDEBAR_BORDER),
                        StrokeKind::Inside,
                    );
                    ui.painter().text(
                        rect.center() - Vec2::new(0.0, 0.5),
                        Align2::CENTER_CENTER,
                        dialog.copies.to_string(),
                        font(Weight::SemiBold, 12.5),
                        Color32::from_rgb(248, 244, 238),
                    );
                    if ui.add(step_button("+", dialog.copies < 99)).clicked() {
                        dialog.copies = (dialog.copies + 1).min(99);
                    }
                    ui.add_space(4.0);
                    let noun = if dialog.copies == 1 { "copy" } else { "copies" };
                    ui.label(
                        egui::RichText::new(format!("{noun} of each page  ·  scaled to fit the paper"))
                            .font(font(Weight::Regular, 11.0))
                            .color(SIDEBAR_MUTED),
                    );
                });
                ui.add_space(14.0);

                let (sep, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
                ui.painter().line_segment(
                    [sep.left_center(), sep.right_center()],
                    Stroke::new(1.0, SIDEBAR_BORDER),
                );
                ui.add_space(12.0);

                // Printer row: shows the default printer; the system dialog lets it be changed.
                ui.horizontal(|ui| {
                    let (slot, _) = ui.allocate_exact_size(Vec2::new(36.0, 36.0), Sense::hover());
                    ui.painter().rect_filled(slot, CornerRadius::same(10), SIDEBAR_CARD);
                    paint_icon(
                        ui.painter(),
                        Rect::from_center_size(slot.center(), Vec2::splat(18.0)),
                        Icon::Printer,
                        SIDEBAR_TEXT,
                    );
                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.set_max_width((modal_w - 78.0).max(140.0));
                        section_label(ui, "P R I N T E R");
                        let printer = dialog
                            .default_printer
                            .clone()
                            .unwrap_or_else(|| "Choose a printer in the next window".to_owned());
                        let printer_font = font(Weight::SemiBold, 12.0);
                        let printer_name = truncate(ui.painter(), &printer, &printer_font, (modal_w - 88.0).max(130.0));
                        ui.label(
                            egui::RichText::new(printer_name)
                                .font(printer_font)
                                .color(Color32::from_rgb(248, 244, 238)),
                        );
                        ui.add_space(2.0);
                        ui.label(
                            egui::RichText::new(
                                "A system window opens next so you can pick a printer, paper and orientation.",
                            )
                            .font(font(Weight::Regular, 10.5))
                            .color(SIDEBAR_MUTED),
                        );
                    });
                });

                if let Some(err) = &dialog.error {
                    ui.add_space(10.0);
                    ui.label(
                        egui::RichText::new(err)
                            .font(font(Weight::Medium, 11.5))
                            .color(ACCENT_HOVER),
                    );
                }

                ui.add_space(18.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(modal_primary_button("Print")).clicked() {
                        do_print = true;
                    }
                    if ui.add(modal_secondary_button("Cancel")).clicked() {
                        cancel = true;
                    }
                });
            });

        if cancel {
            return;
        }
        if !do_print {
            self.print_dialog = Some(dialog);
            return;
        }

        let pages = match resolve_print_pages(
            dialog.range,
            &dialog.custom_from,
            &dialog.custom_to,
            count,
            self.page,
        ) {
            Ok(pages) => pages,
            Err(message) => {
                dialog.error = Some(message);
                self.print_dialog = Some(dialog);
                return;
            }
        };

        let outcome = match self.doc.as_ref() {
            Some(doc) => {
                let request = PrintRequest {
                    pages,
                    copies: dialog.copies.clamp(1, 99),
                    rotation: self.rotation,
                    doc_name: doc.name.clone(),
                    owner_hwnd: self.owner_hwnd,
                };
                printing::print(&doc.pdf, &request)
            }
            None => PrintOutcome::Failed("Open a PDF before printing.".to_owned()),
        };

        match outcome {
            PrintOutcome::Printed {
                printer,
                sheets,
                copies,
            } => {
                let sheet_noun = if sheets == 1 { "page" } else { "pages" };
                let message = if copies > 1 {
                    format!("Sent {sheets} {sheet_noun} × {copies} copies to {printer}")
                } else {
                    format!("Sent {sheets} {sheet_noun} to {printer}")
                };
                self.show_toast(ctx, message);
            }
            PrintOutcome::Cancelled => {
                self.print_dialog = Some(dialog);
            }
            PrintOutcome::Failed(message) => {
                dialog.error = Some(message);
                self.print_dialog = Some(dialog);
            }
        }
    }

    /// The Updates dialog: checks GitHub Releases, shows what's new, downloads and verifies the
    /// Windows installer, then restarts into it. On Android/other systems it opens the release
    /// page instead, because those systems require the person to approve each install.
    fn update_dialog_ui(&mut self, ctx: &Context) {
        if !self.updater.dialog_open {
            return;
        }
        let phase = self.updater.phase.clone();
        let mut close = false;
        let mut check_again = false;
        let mut download: Option<updater::ReleaseInfo> = None;
        let mut install = false;
        let mut open_page: Option<String> = None;

        let modal_w = (ctx.content_rect().width() - 56.0).clamp(280.0, 440.0);
        let modal = egui::Modal::new(Id::unique("paperlane_updates_modal"))
            .backdrop_color(Color32::from_rgba_unmultiplied(12, 18, 26, 150))
            .frame(
                Frame::new()
                    .fill(INK)
                    .inner_margin(Margin::same(26))
                    .corner_radius(CornerRadius::same(16))
                    .stroke(Stroke::new(1.0, SIDEBAR_BORDER)),
            )
            .show(ctx, |ui| {
                ui.set_width(modal_w);

                // Header: icon + title + current version.
                ui.horizontal(|ui| {
                    let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::hover());
                    let center = icon_rect.center();
                    ui.painter().circle_filled(center, 20.0, Color32::from_rgba_unmultiplied(226, 98, 63, 44));
                    paint_icon(
                        ui.painter(),
                        Rect::from_center_size(center, Vec2::splat(21.0)),
                        Icon::Update,
                        ACCENT_HOVER,
                    );
                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new("Paperlane updates")
                                .font(font(Weight::DisplaySemiBold, 21.0))
                                .color(Color32::from_rgb(248, 244, 238)),
                        );
                        ui.label(
                            egui::RichText::new(format!(
                                "Version {}  ·  GitHub Releases",
                                updater::CURRENT_VERSION
                            ))
                            .font(font(Weight::Regular, 11.5))
                            .color(SIDEBAR_MUTED),
                        );
                    });
                });
                ui.add_space(16.0);

                match &phase {
                    UpdatePhase::Idle | UpdatePhase::Checking { .. } => {
                        update_banner(
                            ui,
                            Icon::Update,
                            ACCENT_HOVER,
                            Color32::from_rgba_unmultiplied(226, 98, 63, 36),
                            "Checking for updates",
                            "Paperlane is asking GitHub whether a newer version has been released.",
                        );
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(
                                egui::RichText::new("This usually takes a second or two.")
                                    .font(font(Weight::Regular, 11.8))
                                    .color(SIDEBAR_MUTED),
                            );
                        });
                        // While the check runs, the browser test is always available: if the
                        // page opens, the phone can reach GitHub and only Paperlane's own
                        // request is hanging.
                        ui.add_space(8.0);
                        if ui
                            .add(modal_secondary_button("Test connection in browser"))
                            .clicked()
                        {
                            open_page = Some(updater::release_page_url());
                        }
                    }
                    UpdatePhase::UpToDate { latest } => {
                        update_banner(
                            ui,
                            Icon::Check,
                            Color32::from_rgb(104, 177, 150),
                            Color32::from_rgba_unmultiplied(104, 177, 150, 38),
                            "You're up to date",
                            &format!("Paperlane v{latest} is the newest version on GitHub."),
                        );
                        ui.add_space(12.0);
                        ui.label(
                            egui::RichText::new(
                                "New versions are checked quietly when Paperlane opens, and you can come back here at any time.",
                            )
                            .font(font(Weight::Regular, 11.8))
                            .color(SIDEBAR_MUTED),
                        );
                    }
                    UpdatePhase::Available { release } => {
                        let can_auto = release.install_asset().is_some();
                        update_banner(
                            ui,
                            Icon::Update,
                            ACCENT_HOVER,
                            Color32::from_rgba_unmultiplied(226, 98, 63, 36),
                            &format!("Paperlane v{} is available", release.version),
                            &format!(
                                "You have v{}. The update was published on GitHub Releases.",
                                updater::CURRENT_VERSION
                            ),
                        );
                        ui.add_space(12.0);
                        update_notes_ui(ui, &release.notes);
                        if !can_auto {
                            ui.add_space(10.0);
                            ui.label(
                                egui::RichText::new(updater::manual_update_note())
                                    .font(font(Weight::Regular, 11.5))
                                    .color(SIDEBAR_MUTED),
                            );
                        }
                    }
                    UpdatePhase::Downloading {
                        release,
                        received,
                        total,
                    } => {
                        update_banner(
                            ui,
                            Icon::Update,
                            ACCENT_HOVER,
                            Color32::from_rgba_unmultiplied(226, 98, 63, 36),
                            &format!("Downloading Paperlane v{}", release.version),
                            "Paperlane will check the download's fingerprint before installing anything.",
                        );
                        ui.add_space(14.0);
                        update_progress_ui(ui, *received, *total);
                    }
                    UpdatePhase::Ready { release, prepared } => {
                        update_banner(
                            ui,
                            Icon::Check,
                            Color32::from_rgb(104, 177, 150),
                            Color32::from_rgba_unmultiplied(104, 177, 150, 38),
                            &format!("Paperlane v{} is ready to install", release.version),
                            &format!(
                                "Downloaded and verified ({}). Paperlane will close, swap in the new version and reopen by itself. Your PDFs and bookmarks stay as they are.",
                                format_file_size(prepared.size)
                            ),
                        );
                        ui.add_space(12.0);
                        update_notes_ui(ui, &release.notes);
                    }
                    UpdatePhase::Installing => {
                        update_banner(
                            ui,
                            Icon::Update,
                            ACCENT_HOVER,
                            Color32::from_rgba_unmultiplied(226, 98, 63, 36),
                            "Restarting Paperlane",
                            "The window will reopen on the new version in a moment.",
                        );
                    }
                    UpdatePhase::Failed { title, message, .. } => {
                        update_banner(
                            ui,
                            Icon::Warning,
                            ACCENT_HOVER,
                            Color32::from_rgba_unmultiplied(226, 98, 63, 36),
                            title,
                            message,
                        );
                        ui.add_space(12.0);
                        ui.label(
                            egui::RichText::new(
                                "You can try again, or open the release page on GitHub to download the newest version yourself.",
                            )
                            .font(font(Weight::Regular, 11.8))
                            .color(SIDEBAR_MUTED),
                        );
                        // On a phone whose check keeps hanging, the browser test tells the
                        // person whether Paperlane can reach the internet at all.
                        ui.add_space(8.0);
                        if ui
                            .add(modal_secondary_button("Test connection in browser"))
                            .clicked()
                        {
                            open_page = Some(updater::release_page_url());
                        }
                    }
                }

                if !matches!(phase, UpdatePhase::Installing) {
                    ui.add_space(16.0);
                    ui.label(
                        egui::RichText::new(format!(
                            "Releases come from github.com/{}/releases",
                            updater::repo()
                        ))
                        .font(font(Weight::Regular, 10.0))
                        .color(FAINT),
                    );
                    ui.add_space(10.0);
                    ui.horizontal_wrapped(|ui| {
                        match &phase {
                            UpdatePhase::Idle | UpdatePhase::Checking { .. } => {
                                if ui.add(modal_secondary_button("Close")).clicked() {
                                    close = true;
                                }
                            }
                            UpdatePhase::UpToDate { .. } => {
                                if ui.add(modal_secondary_button("Close")).clicked() {
                                    close = true;
                                }
                                if ui.add(modal_primary_button("Check again")).clicked() {
                                    check_again = true;
                                }
                            }
                            UpdatePhase::Available { release } => {
                                if ui.add(modal_secondary_button("Later")).clicked() {
                                    close = true;
                                }
                                if release.install_asset().is_some() {
                                    if ui.add(modal_secondary_button("View on GitHub")).clicked() {
                                        open_page = Some(release.html_url.clone());
                                    }
                                    if ui.add(modal_primary_button("Download update")).clicked() {
                                        download = Some(release.clone());
                                    }
                                } else if ui.add(modal_primary_button("Open download page")).clicked() {
                                    open_page = Some(release.html_url.clone());
                                }
                            }
                            UpdatePhase::Downloading { .. } => {
                                if ui.add(modal_secondary_button("Hide")).clicked() {
                                    close = true;
                                }
                            }
                            UpdatePhase::Ready { .. } => {
                                if ui.add(modal_secondary_button("Later")).clicked() {
                                    close = true;
                                }
                                if ui.add(modal_primary_button("Restart & install")).clicked() {
                                    install = true;
                                }
                            }
                            UpdatePhase::Failed { .. } => {
                                if ui.add(modal_secondary_button("Close")).clicked() {
                                    close = true;
                                }
                                if ui.add(modal_secondary_button("Open release page")).clicked() {
                                    open_page = Some(updater::release_page_url());
                                }
                                if ui.add(modal_primary_button("Try again")).clicked() {
                                    check_again = true;
                                }
                            }
                            UpdatePhase::Installing => {}
                        }
                    });
                }
            });

        if modal.should_close() {
            close = true;
        }
        if close {
            self.updater.dialog_open = false;
            return;
        }
        if let Some(release) = download {
            self.updater.start_download(ctx, release);
        }
        if check_again {
            self.updater.start_check(ctx, true);
        }
        if let Some(url) = open_page {
            if let Err(message) = updater::open_url(&url) {
                self.updater.phase = UpdatePhase::Failed {
                    title: "Couldn't open the release page",
                    message,
                    manual: true,
                };
            }
        }
        if install {
            match self.updater.begin_install() {
                Ok(()) => {
                    self.updater.dialog_open = false;
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
                Err(message) => {
                    self.updater.phase = UpdatePhase::Failed {
                        title: "The update didn't finish",
                        message,
                        manual: true,
                    };
                }
            }
        }
    }

    // -----------------------------------------------------------------------
    // Compact (phone-style) layout
    // -----------------------------------------------------------------------

    /// Single-column layout for phones: a slim top bar, the page canvas, a bottom
    /// control bar, and the pages sidebar reused as a slide-over sheet.
    fn compact_ui(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        // Phones draw their own chrome (status bar, camera punch-hole, gesture bar) over the
        // whole window, so keep the app's bars clear of it. When the safe area is unknown
        // (every non-Android platform), a small best-guess top margin keeps the buttons
        // reachable instead of hiding them under a guessed status bar.
        let top_pad = if self.safe_area.is_known() {
            self.safe_area.top
        } else {
            COMPACT_FALLBACK_TOP
        };
        // While reading, the bars hide themselves so the page fills the screen; tapping the
        // page brings them back. The spacers always stay, so whatever the bars show always
        // clears the round corners and the Android controls.
        let chrome_hidden = self.chrome_hidden && self.doc.is_some() && !self.sidebar_open && !self.find_open;

        egui::Panel::top("paperlane_compact_spacer")
            .exact_size(top_pad)
            .resizable(false)
            .frame(Frame::new().fill(SIDEBAR).inner_margin(Margin::ZERO))
            .show(ui, |_ui| {
                // The space behind the status bar, camera cutout and the round screen
                // corners; nothing interactive here.
            });
        if !chrome_hidden {
            egui::Panel::top("paperlane_compact_top")
                .exact_size(COMPACT_TOP_H)
                .resizable(false)
                .frame(Frame::new().fill(SIDEBAR).inner_margin(Margin::ZERO))
                .show(ui, |ui| self.compact_top_ui(ui));
        }
        if self.find_open {
            egui::Panel::top("paperlane_compact_find")
                .exact_size(FIND_H)
                .resizable(false)
                .frame(Frame::new().fill(TOOLBAR).inner_margin(Margin::ZERO))
                .show(ui, |ui| self.find_bar_ui(ui, true));
        }
        egui::Panel::bottom("paperlane_compact_gesture_spacer")
            .exact_size(self.safe_area.bottom)
            .resizable(false)
            .frame(Frame::new().fill(SIDEBAR).inner_margin(Margin::ZERO))
            .show(ui, |_ui| {
                // The gesture area and the rounded bottom corners; the control bar sits
                // above it so the phone's own swipes never eat the buttons.
            });
        if !chrome_hidden {
            egui::Panel::bottom("paperlane_compact_bottom")
                .exact_size(COMPACT_BOTTOM_H)
                .resizable(false)
                .frame(Frame::new().fill(SIDEBAR).inner_margin(Margin::ZERO))
                .show(ui, |ui| self.compact_bottom_ui(ui));
        }
        egui::CentralPanel::no_frame()
            .frame(Frame::new().fill(CANVAS).inner_margin(Margin::ZERO))
            .show(ui, |ui| {
                // Tapping the page toggles the bars: a tap on the canvas shows or hides
                // the controls without eating the tap itself.
                let response = ui.interact(
                    ui.max_rect(),
                    ui.scope_id().with("compact_canvas_tap"),
                    Sense::click(),
                );
                if response.clicked() && self.doc.is_some() {
                    self.chrome_hidden = !self.chrome_hidden;
                    ctx.request_repaint();
                }
                self.canvas_ui(ui);
            });

        if self.sidebar_open {
            let screen = ctx.content_rect();
            let sheet_w = (screen.width() * 0.84).clamp(250.0, 320.0);
            let sheet_rect =
                Rect::from_min_max(screen.min, Pos2::new(screen.left() + sheet_w, screen.bottom()));

            // Dim backdrop; tapping it closes the pages sheet.
            let backdrop = egui::Area::new(Id::unique("paperlane_sheet_backdrop"))
                .order(egui::Order::Foreground)
                .fixed_pos(screen.min)
                .show(&ctx, |ui| {
                    let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
                    ui.painter().rect_filled(
                        rect,
                        CornerRadius::ZERO,
                        Color32::from_rgba_unmultiplied(10, 16, 24, 150),
                    );
                    resp
                });
            if backdrop.inner.clicked() {
                self.sidebar_open = false;
            }

            let generation_before = self.generation;
            let nav_before = self.nav_serial;
            egui::Area::new(Id::unique("paperlane_sheet"))
                .order(egui::Order::Foreground)
                .fixed_pos(screen.min)
                .show(&ctx, |ui| {
                    let local = Rect::from_min_size(Pos2::ZERO, sheet_rect.size());
                    ui.set_min_size(sheet_rect.size());
                    ui.set_max_size(sheet_rect.size());
                    ui.scope_builder(
                        UiBuilder::new().max_rect(local).layout(Layout::top_down(Align::Min)),
                        |ui| self.sidebar_ui(ui),
                    );
                });
            // Choosing a page, bookmark or result, or opening another document, puts the
            // sheet away again.
            if self.generation != generation_before || self.nav_serial != nav_before {
                self.sidebar_open = false;
            }
        }
    }

    fn compact_top_ui(&mut self, ui: &mut Ui) {
        let rect = ui.max_rect();
        let ctx = ui.ctx().clone();
        let p = ui.painter().clone();
        p.rect_filled(rect, CornerRadius::ZERO, SIDEBAR);
        p.line_segment([rect.left_bottom(), rect.right_bottom()], Stroke::new(1.0, SIDEBAR_BORDER));
        let cy = rect.center().y;

        // Keep the logo and buttons clear of the phone's rounded side edges: pad by
        // whatever the safe area reports on each side, with a small minimum.
        let side_pad = self.safe_area.left.max(8.0).max(self.safe_area.right.max(8.0));
        let logo_x = rect.left() + side_pad;
        let logo_rect = Rect::from_min_size(Pos2::new(logo_x, cy - 15.0), Vec2::splat(30.0));
        paint_logo(&p, logo_rect);
        let title_x = logo_rect.right() + 10.0;

        // Right side: pages-sheet toggle and the accent Open button.
        let open_w = 94.0;
        let open_rect = Rect::from_min_size(
            Pos2::new(rect.right() - side_pad - open_w, cy - 21.0),
            Vec2::new(open_w, 42.0),
        );
        let open_resp = ui
            .scope_builder(
                UiBuilder::new().max_rect(open_rect).layout(Layout::left_to_right(Align::Center)),
                |ui| accent_button(ui, open_w, "Open", Some(Icon::Folder)),
            )
            .inner;
        if open_resp.clicked() {
            self.open_dialog(&ctx);
        }
        let _ = open_resp.on_hover_cursor(CursorIcon::PointingHand);

        let pages_rect = Rect::from_min_size(Pos2::new(open_rect.left() - 8.0 - 38.0, cy - 19.0), Vec2::splat(38.0));
        let pages_resp = ui.interact(pages_rect, ui.scope_id().with("compact_pages_btn"), Sense::click());
        let active = self.sidebar_open;
        let bg = if active {
            ACCENT
        } else if pages_resp.is_pointer_button_down_on() {
            SIDEBAR_ACTIVE
        } else if pages_resp.hovered() {
            SIDEBAR_HOVER
        } else {
            SIDEBAR_CARD
        };
        p.rect_filled(pages_rect, CornerRadius::same(10), bg);
        paint_icon(
            &p,
            Rect::from_center_size(pages_rect.center(), Vec2::splat(19.0)),
            Icon::Sidebar,
            if active { WHITE } else { SIDEBAR_TEXT },
        );
        if pages_resp.clicked() {
            self.sidebar_open = !self.sidebar_open;
        }

        // Search toggle, sitting just left of the pages-sheet button.
        let search_rect = Rect::from_min_size(Pos2::new(pages_rect.left() - 8.0 - 38.0, cy - 19.0), Vec2::splat(38.0));
        let search_resp = ui.interact(search_rect, ui.scope_id().with("compact_search_btn"), Sense::click());
        let search_active = self.find_open;
        let search_bg = if search_active {
            ACCENT
        } else if search_resp.is_pointer_button_down_on() {
            SIDEBAR_ACTIVE
        } else if search_resp.hovered() {
            SIDEBAR_HOVER
        } else {
            SIDEBAR_CARD
        };
        p.rect_filled(search_rect, CornerRadius::same(10), search_bg);
        paint_icon(
            &p,
            Rect::from_center_size(search_rect.center(), Vec2::splat(18.0)),
            Icon::Search,
            if search_active { WHITE } else { SIDEBAR_TEXT },
        );
        if search_resp.clicked() {
            if self.find_open {
                self.close_find();
            } else {
                self.open_find();
            }
        }
        let _ = search_resp.on_hover_cursor(CursorIcon::PointingHand);

        // Scan button, sitting just left of the pages-sheet button. It opens the phone's
        // camera; each shot becomes a one-page PDF the reader opens.
        let scan_rect = Rect::from_min_size(Pos2::new(pages_rect.left() - 8.0 - 38.0, cy - 19.0), Vec2::splat(38.0));
        let scan_resp = ui.interact(scan_rect, ui.scope_id().with("compact_scan_btn"), Sense::click());
        let scan_bg = if scan_resp.is_pointer_button_down_on() {
            SIDEBAR_ACTIVE
        } else if scan_resp.hovered() {
            SIDEBAR_HOVER
        } else {
            SIDEBAR_CARD
        };
        p.rect_filled(scan_rect, CornerRadius::same(10), scan_bg);
        paint_icon(
            &p,
            Rect::from_center_size(scan_rect.center(), Vec2::splat(18.0)),
            Icon::Camera,
            SIDEBAR_TEXT,
        );
        if scan_resp.clicked() {
            #[cfg(target_os = "android")]
            crate::android_bridge::open_camera();
        }

        // Updates button, sitting just left of search so it's reachable in the phone layout too.
        let update_rect = Rect::from_min_size(Pos2::new(scan_rect.left() - 8.0 - 38.0, cy - 19.0), Vec2::splat(38.0));
        let update_resp = ui.interact(update_rect, ui.scope_id().with("compact_update_btn"), Sense::click());
        let update_active = self.updater.dialog_open;
        let update_bg = if update_active {
            ACCENT
        } else if update_resp.is_pointer_button_down_on() {
            SIDEBAR_ACTIVE
        } else if update_resp.hovered() {
            SIDEBAR_HOVER
        } else {
            SIDEBAR_CARD
        };
        p.rect_filled(update_rect, CornerRadius::same(10), update_bg);
        paint_icon(
            &p,
            Rect::from_center_size(update_rect.center(), Vec2::splat(18.0)),
            Icon::Update,
            if update_active { WHITE } else { SIDEBAR_TEXT },
        );
        if self.updater.has_update() && !update_active {
            // Small terracotta dot draws the eye when an update is waiting.
            let dot = Pos2::new(update_rect.right() - 8.0, update_rect.top() + 8.0);
            p.circle_filled(dot, 5.0, SIDEBAR);
            p.circle_filled(dot, 3.4, ACCENT_HOVER);
        }
        let update_resp = update_resp
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(
                egui::RichText::new(self.update_tooltip())
                    .font(font(Weight::Medium, 11.0))
                    .color(SIDEBAR_TEXT),
            );
        if update_resp.clicked() {
            self.updater.open_dialog(&ctx);
        }

        // Document title between the logo and the buttons.
        let title_max = (update_rect.left() - 8.0 - title_x).max(20.0);
        if let Some(doc) = &self.doc {
            let title_font = font(Weight::SemiBold, 13.5);
            let title = truncate(&p, &doc.name, &title_font, title_max);
            p.text(
                Pos2::new(title_x, cy - 7.0),
                Align2::LEFT_CENTER,
                title,
                title_font,
                Color32::from_rgb(248, 244, 238),
            );
            let noun = if doc.page_count() == 1 { "page" } else { "pages" };
            let meta_font = font(Weight::Regular, 10.0);
            let meta = truncate(
                &p,
                &format!("{} {}  ·  {}", doc.page_count(), noun, format_file_size(doc.size_bytes)),
                &meta_font,
                title_max,
            );
            p.text(Pos2::new(title_x, cy + 8.5), Align2::LEFT_CENTER, meta, meta_font, SIDEBAR_MUTED);
        } else {
            let title_font = font(Weight::SemiBold, 13.5);
            let title = truncate(&p, "No document open", &title_font, title_max);
            p.text(Pos2::new(title_x, cy - 0.5), Align2::LEFT_CENTER, title, title_font, Color32::from_rgb(248, 244, 238));
        }
    }

    fn compact_bottom_ui(&mut self, ui: &mut Ui) {
        let rect = ui.max_rect();
        let p = ui.painter().clone();
        p.rect_filled(rect, CornerRadius::ZERO, SIDEBAR);
        p.line_segment([rect.left_top(), rect.right_top()], Stroke::new(1.0, SIDEBAR_BORDER));

        let has_doc = self.doc.is_some();
        let count = self.page_count();
        let at_first = self.page == 0;
        let at_last = count == 0 || self.page + 1 >= count;
        let wide = rect.width() >= 386.0;

        // Keep the controls clear of the phone's rounded side edges: pad by whatever the
        // safe area reports on each side, with a small minimum so they never crowd it.
        let side_pad = self.safe_area.left.max(8.0).max(self.safe_area.right.max(8.0));
        let inner = rect.shrink2(Vec2::new(side_pad, 0.0));
        let mut bar = ui.new_child(
            UiBuilder::new()
                .max_rect(inner)
                .layout(Layout::left_to_right(Align::Center)),
        );
        bar.set_clip_rect(rect);
        bar.spacing_mut().item_spacing.x = if wide { 5.0 } else { 3.0 };

        // Page stepping.
        if compact_icon_button(&mut bar, Icon::Left, false, has_doc && !at_first, "Previous page").clicked() {
            self.prev_page();
        }

        // Editable page number + total.
        let (field_rect, _) = bar.allocate_exact_size(Vec2::new(34.0, 34.0), Sense::hover());
        bar.painter().rect_filled(field_rect, CornerRadius::same(9), if has_doc { SIDEBAR_CARD } else { SIDEBAR });
        bar.painter().rect_stroke(field_rect, CornerRadius::same(9), Stroke::new(1.0, SIDEBAR_BORDER), StrokeKind::Inside);
        let mut edit_resp = None;
        if has_doc {
            let edit_rect = field_rect.shrink2(Vec2::new(2.0, 3.0));
            let edit = TextEdit::singleline(&mut self.page_field)
                .id_salt("compact_page_field")
                .frame(Frame::NONE)
                .desired_width(edit_rect.width())
                .font(font(Weight::SemiBold, 12.5))
                .text_color(Color32::from_rgb(248, 244, 238))
                .align(Align2::CENTER_CENTER)
                .margin(Margin::symmetric(1, 2));
            let mut edit_ui = bar.new_child(
                UiBuilder::new()
                    .id_salt("compact_page_field_ui")
                    .max_rect(edit_rect)
                    .layout(Layout::centered_and_justified(egui::Direction::LeftToRight)),
            );
            edit_ui.set_clip_rect(edit_rect);
            edit_resp = Some(edit_ui.add(edit));
        } else {
            bar.painter().text(
                field_rect.center() - Vec2::new(0.0, 0.5),
                Align2::CENTER_CENTER,
                "–",
                font(Weight::SemiBold, 12.5),
                SIDEBAR_MUTED,
            );
        }
        let (total_rect, _) = bar.allocate_exact_size(Vec2::new(28.0, 34.0), Sense::hover());
        bar.painter().text(
            total_rect.center() - Vec2::new(0.5, 0.5),
            Align2::LEFT_CENTER,
            if has_doc { format!("/{count}") } else { "/–".to_owned() },
            font(Weight::Medium, 11.0),
            SIDEBAR_MUTED,
        );
        if let Some(resp) = edit_resp {
            let focused_before = self.page_field_focused;
            let focused_now = resp.has_focus();
            if focused_now && !focused_before {
                self.page_field = format!("{}", self.page + 1);
            }
            let enter = bar.input(|i| i.key_pressed(Key::Enter));
            if focused_now && enter {
                self.commit_page_field();
                resp.surrender_focus();
                self.page_field_focused = false;
            } else if resp.lost_focus() {
                if enter {
                    self.commit_page_field();
                } else {
                    self.page_field = format!("{}", self.page + 1);
                }
                self.page_field_focused = false;
            } else {
                self.page_field_focused = focused_now;
                if !focused_now {
                    self.page_field = format!("{}", self.page + 1);
                }
            }
            if focused_now {
                bar.painter().rect_stroke(field_rect, CornerRadius::same(9), Stroke::new(1.5, ACCENT), StrokeKind::Inside);
            }
        } else {
            self.page_field_focused = false;
        }

        if compact_icon_button(&mut bar, Icon::Right, false, has_doc && !at_last, "Next page").clicked() {
            self.next_page();
        }

        if wide {
            let (sep_rect, _) = bar.allocate_exact_size(Vec2::new(1.0, 22.0), Sense::hover());
            bar.painter().line_segment([sep_rect.center_top(), sep_rect.center_bottom()], Stroke::new(1.0, SIDEBAR_BORDER));
        }

        // Zoom controls.
        if compact_icon_button(&mut bar, Icon::Minus, false, has_doc && self.zoom > MIN_ZOOM + 0.005, "Zoom out").clicked() {
            self.zoom_out();
        }
        let (zoom_rect, zoom_resp) = bar.allocate_exact_size(Vec2::new(42.0, 34.0), if has_doc { Sense::click() } else { Sense::hover() });
        let zoom_hovered = has_doc && zoom_resp.hovered();
        if zoom_hovered {
            bar.painter().rect_filled(zoom_rect, CornerRadius::same(9), SIDEBAR_HOVER);
        }
        bar.painter().text(
            zoom_rect.center() - Vec2::new(0.0, 0.5),
            Align2::CENTER_CENTER,
            format!("{}%", (self.zoom * 100.0).round() as i32),
            font(Weight::SemiBold, 11.5),
            if has_doc { Color32::from_rgb(248, 244, 238) } else { SIDEBAR_MUTED },
        );
        if zoom_resp.clicked() {
            self.set_zoom_free(1.0);
        }
        if compact_icon_button(&mut bar, Icon::Plus, false, has_doc && self.zoom < MAX_ZOOM - 0.005, "Zoom in").clicked() {
            self.zoom_in();
        }

        // Fit toggle: the icon shows what tapping it will switch to.
        let (fit_icon, fit_tip) = if self.fit_mode == FitMode::FitWidth {
            (Icon::FitPage, "Fit the whole page")
        } else {
            (Icon::FitWidth, "Fit the page width")
        };
        if compact_icon_button(&mut bar, fit_icon, false, has_doc, fit_tip).clicked() {
            let next = if self.fit_mode == FitMode::FitWidth { FitMode::FitPage } else { FitMode::FitWidth };
            self.use_fit(next);
        }

        if compact_icon_button(&mut bar, Icon::Rotate, self.rotation != 0, has_doc, "Rotate clockwise").clicked() {
            self.rotate_cw();
        }
    }

    /// The find bar: search field, match counter, case toggle, previous/next and close.
    /// It appears under the desktop toolbar and under the phone top bar.
    fn find_bar_ui(&mut self, ui: &mut Ui, compact: bool) {
        let rect = ui.max_rect();
        let p = ui.painter().clone();
        p.rect_filled(rect, CornerRadius::ZERO, TOOLBAR);
        p.line_segment([rect.left_bottom(), rect.right_bottom()], Stroke::new(1.0, TOOLBAR_LINE));
        let cy = rect.center().y;
        let pad = if compact { 10.0 } else { 18.0 };

        // Right-aligned controls first, so the field knows how much room is left.
        let btn = if compact { 32.0 } else { 34.0 };
        let gap = if compact { 3.0 } else { 5.0 };
        let close_rect = Rect::from_center_size(Pos2::new(rect.right() - pad - btn * 0.5, cy), Vec2::splat(btn));
        let next_rect = Rect::from_center_size(Pos2::new(close_rect.left() - gap - btn * 0.5, cy), Vec2::splat(btn));
        let prev_rect = Rect::from_center_size(Pos2::new(next_rect.left() - gap - btn * 0.5, cy), Vec2::splat(btn));
        let case_w = if compact { 30.0 } else { 34.0 };
        let case_rect = Rect::from_center_size(Pos2::new(prev_rect.left() - gap - 3.0 - case_w * 0.5, cy), Vec2::new(case_w, 30.0));

        // Match counter, sitting to the left of the "Aa" toggle.
        let query_empty = self.find_query.trim().is_empty();
        let count_text = if query_empty {
            String::new()
        } else if self.hits.is_empty() {
            "No matches".to_owned()
        } else {
            format!("{} of {}", self.current_hit.map(|i| i + 1).unwrap_or(0), self.hits.len())
        };
        let count_font = font(Weight::SemiBold, if compact { 10.5 } else { 11.5 });
        let count_color = if !query_empty && self.hits.is_empty() { ACCENT_DARK } else { MUTED };
        let count_w = if count_text.is_empty() {
            0.0
        } else {
            p.layout_no_wrap(count_text.clone(), count_font.clone(), count_color).size().x
        };
        let count_right = case_rect.left() - if compact { 6.0 } else { 10.0 };
        let has_count = !count_text.is_empty();
        if has_count {
            p.text(Pos2::new(count_right, cy - 0.5), Align2::RIGHT_CENTER, count_text, count_font, count_color);
        }

        // Search glyph and the text field.
        let icon_left = rect.left() + pad;
        paint_icon(&p, Rect::from_center_size(Pos2::new(icon_left + 9.0, cy), Vec2::splat(17.0)), Icon::Search, ACCENT);
        let field_left = icon_left + 26.0;
        let field_right = (count_right - count_w - if has_count { 10.0 } else { 0.0 }).max(field_left + 70.0);
        let field_rect = Rect::from_min_max(
            Pos2::new(field_left, cy - 17.0),
            Pos2::new(field_right, cy + 17.0),
        );
        let has_query = !self.find_query.is_empty();
        let clear_rect = Rect::from_center_size(Pos2::new(field_rect.right() - 15.0, cy), Vec2::splat(20.0));
        p.rect_filled(field_rect, CornerRadius::same(10), FIELD_BG);
        p.rect_stroke(field_rect, CornerRadius::same(10), Stroke::new(1.0, FIELD_BORDER), StrokeKind::Inside);

        let edit_rect = Rect::from_min_max(
            Pos2::new(field_rect.left() + 12.0, field_rect.top() + 3.0),
            Pos2::new(field_rect.right() - if has_query { 32.0 } else { 8.0 }, field_rect.bottom() - 3.0),
        );
        let edit = TextEdit::singleline(&mut self.find_query)
            .id_salt(if compact { "compact_find_field" } else { "find_field" })
            .frame(Frame::NONE)
            .desired_width(edit_rect.width().max(24.0))
            .font(font(Weight::Medium, 13.0))
            .text_color(TEXT)
            .hint_text(egui::RichText::new("Search this PDF").color(FAINT))
            .margin(Margin::symmetric(2, 2));
        let mut edit_ui = ui.new_child(
            UiBuilder::new()
                .id_salt(if compact { "compact_find_field_ui" } else { "find_field_ui" })
                .max_rect(edit_rect)
                .layout(Layout::centered_and_justified(egui::Direction::LeftToRight)),
        );
        edit_ui.set_clip_rect(edit_rect);
        let resp = edit_ui.add(edit);
        if self.find_focus {
            resp.request_focus();
            self.find_focus = false;
        }
        let focused = resp.has_focus();
        if focused {
            p.rect_stroke(field_rect, CornerRadius::same(10), Stroke::new(1.5, ACCENT), StrokeKind::Inside);
        }
        let changed = resp.changed();
        let enter = ui.input(|i| i.key_pressed(Key::Enter));
        let shift = ui.input(|i| i.modifiers.shift);
        // A single-line field gives up focus when Enter is pressed, so accept both the
        // "still focused" and "just submitted" shapes of that event and focus the field again.
        let submitted = resp.lost_focus() && enter;
        if changed {
            self.refresh_search(true);
        }
        if (focused && enter) || submitted {
            self.step_hit(if shift { -1 } else { 1 });
            self.find_focus = true;
        }

        let has_hits = !self.hits.is_empty();
        if find_bar_button(ui, prev_rect, "find_prev", Icon::Left, "Previous match  ·  Shift+Enter", has_hits, false).clicked() {
            self.step_hit(-1);
        }
        if find_bar_button(ui, next_rect, "find_next", Icon::Right, "Next match  ·  Enter", has_hits, false).clicked() {
            self.step_hit(1);
        }

        // "Aa" match-case toggle.
        let case_resp = ui.interact(case_rect, ui.scope_id().with("find_case"), Sense::click());
        if self.find_case {
            p.rect_filled(case_rect, CornerRadius::same(8), ACCENT_SOFT);
            p.rect_stroke(case_rect, CornerRadius::same(8), Stroke::new(1.0, ACCENT), StrokeKind::Inside);
        } else if case_resp.hovered() {
            p.rect_filled(case_rect, CornerRadius::same(8), TOOLBAR_HOVER);
        }
        p.text(
            case_rect.center() - Vec2::new(0.0, 0.5),
            Align2::CENTER_CENTER,
            "Aa",
            font(Weight::SemiBold, 11.5),
            if self.find_case { ACCENT_DARK } else { MUTED },
        );
        let case_resp = case_resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(
            egui::RichText::new("Match upper and lower case").font(font(Weight::Medium, 11.0)).color(SIDEBAR_TEXT),
        );
        if case_resp.clicked() {
            self.toggle_find_case();
        }

        // Clear the query without reaching for the keyboard.
        if has_query {
            let clear_resp = ui.interact(clear_rect, ui.scope_id().with("find_clear"), Sense::click());
            if clear_resp.hovered() {
                p.rect_filled(clear_rect, CornerRadius::same(10), TOOLBAR_HOVER);
            }
            paint_icon(
                &p,
                Rect::from_center_size(clear_rect.center(), Vec2::splat(10.0)),
                Icon::Close,
                if clear_resp.hovered() { TEXT } else { MUTED },
            );
            if clear_resp.clicked() {
                self.find_query.clear();
                self.refresh_search(false);
                self.find_focus = true;
            }
        }

        if find_bar_button(ui, close_rect, "find_close", Icon::Close, "Close search  ·  Esc", true, false).clicked() {
            self.close_find();
        }
    }

    fn overlays_ui(&mut self, ctx: &Context) {
        // Drag-and-drop target overlay.
        let hovering_files = ctx.input(|i| !i.raw.hovered_files.is_empty());
        if hovering_files
            && self.password_prompt.is_none()
            && self.error_dialog.is_none()
            && self.print_dialog.is_none()
            && !self.updater.dialog_open
        {
            let screen = ctx.content_rect();
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, Id::unique("drop_overlay")));
            painter.rect_filled(screen, CornerRadius::ZERO, Color32::from_rgba_unmultiplied(18, 27, 38, 218));
            let card_w = (screen.width() - 36.0).clamp(260.0, 480.0);
            let card = Rect::from_center_size(screen.center(), Vec2::new(card_w, 260.0));
            painter.rect_stroke(card, CornerRadius::same(22), Stroke::new(2.0, Color32::from_rgba_unmultiplied(226, 98, 63, 200)), StrokeKind::Inside);
            let ic = Rect::from_center_size(Pos2::new(card.center().x, card.top() + 74.0), Vec2::splat(44.0));
            paint_icon(&painter, ic, Icon::Folder, ACCENT_HOVER);
            painter.text(Pos2::new(card.center().x, card.top() + 134.0), Align2::CENTER_CENTER, "Drop your PDF to open it", font(Weight::DisplaySemiBold, 25.0), Color32::from_rgb(248, 244, 238));
            painter.text(Pos2::new(card.center().x, card.top() + 170.0), Align2::CENTER_CENTER, "It stays private and is rendered right here on this device.", font(Weight::Regular, 12.5), SIDEBAR_TEXT);
            painter.text(Pos2::new(card.center().x, card.top() + 214.0), Align2::CENTER_CENTER, "Release to open", font(Weight::SemiBold, 11.0), ACCENT_HOVER);
        }

        // Toast notification.
        if let Some(toast) = &self.toast {
            let screen = ctx.content_rect();
            let f = font(Weight::Medium, 12.0);
            let text = toast.message.clone();
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, Id::unique("toast_overlay")));
            let galley = painter.layout_no_wrap(text.clone(), f.clone(), Color32::WHITE);
            let w = (galley.size().x + 46.0).min(screen.width() - 20.0);
            let bottom_inset = if self.compact { COMPACT_BOTTOM_H + 18.0 } else { STATUS_H + 28.0 };
            let rect = Rect::from_center_size(Pos2::new(screen.center().x, screen.bottom() - bottom_inset), Vec2::new(w, 38.0));
            painter.rect_filled(rect.translate(Vec2::new(0.0, 5.0)).expand(2.0), CornerRadius::same(14), Color32::from_rgba_unmultiplied(10, 16, 24, 46));
            painter.rect_filled(rect, CornerRadius::same(12), Color32::from_rgb(28, 41, 56));
            painter.circle_filled(Pos2::new(rect.left() + 18.0, rect.center().y), 3.5, Color32::from_rgb(104, 177, 150));
            painter.text(Pos2::new(rect.left() + 30.0, rect.center().y - 0.5), Align2::LEFT_CENTER, text, f, Color32::from_rgb(246, 243, 237));
        }
    }

    fn handle_screenshot(&mut self, ctx: &Context) {
        let Some(shot) = self.screenshot.as_mut() else {
            return;
        };
        shot.frame = shot.frame.saturating_add(1);
        ctx.request_repaint();
        if shot.frame >= 120 && !shot.requested {
            shot.requested = true;
            let path = shot.path.clone();
            let close_ctx = ctx.clone();
            ctx.request_screenshot(move |image| {
                let _ = save_screenshot(&path, &image);
                close_ctx.send_viewport_cmd(ViewportCommand::Close);
            });
        }
    }
}

impl eframe::App for PaperlaneApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.tick(&ctx);
        self.poll_android_picks(&ctx);
        self.handle_shortcuts(ui);
        self.handle_dropped_files(&ctx);

        let window_w = ui.available_width();
        self.compact = self.force_compact || window_w < COMPACT_BREAKPOINT;

        if self.compact {
            self.compact_ui(ui);
        } else {
            if self.sidebar_open {
                egui::Panel::left("paperlane_sidebar")
                    .exact_size(SIDEBAR_W)
                    .resizable(false)
                    .frame(Frame::new().fill(SIDEBAR).inner_margin(Margin::ZERO))
                    .show(ui, |ui| self.sidebar_ui(ui));
            }

            egui::Panel::top("paperlane_toolbar")
                .exact_size(TOOLBAR_H)
                .resizable(false)
                .frame(Frame::new().fill(TOOLBAR).inner_margin(Margin::ZERO))
                .show(ui, |ui| self.toolbar_ui(ui));

            if self.find_open {
                egui::Panel::top("paperlane_find")
                    .exact_size(FIND_H)
                    .resizable(false)
                    .frame(Frame::new().fill(TOOLBAR).inner_margin(Margin::ZERO))
                    .show(ui, |ui| self.find_bar_ui(ui, false));
            }

            egui::Panel::bottom("paperlane_status")
                .exact_size(STATUS_H)
                .resizable(false)
                .frame(Frame::new().fill(STATUS_BG).inner_margin(Margin::ZERO))
                .show(ui, |ui| self.status_ui(ui));

            egui::CentralPanel::no_frame()
                .frame(Frame::new().fill(CANVAS).inner_margin(Margin::ZERO))
                .show(ui, |ui| self.canvas_ui(ui));
        }

        if self.password_prompt.is_some() {
            self.password_dialog_ui(&ctx);
        } else if self.print_dialog.is_some() {
            self.print_dialog_ui(&ctx);
        } else {
            self.error_dialog_ui(&ctx);
        }
        self.update_dialog_ui(&ctx);
        self.overlays_ui(&ctx);
        self.handle_screenshot(&ctx);
    }

    fn save(&mut self, storage: &mut dyn Storage) {
        if self.screenshot.is_none() {
            eframe::set_value(storage, RECENT_KEY, &self.recent);
            eframe::set_value(storage, BOOKMARKS_KEY, &self.bookmarks);
            let _ = storage.flush();
        }
    }
}

// ---------------------------------------------------------------------------
// Free-standing paint helpers
// ---------------------------------------------------------------------------

/// A short, readable stamp for scan file names ("Dec 15 22:41"), derived from the local
/// time so a scan never overwrites a document of the same name.
#[allow(dead_code)] // used by the Android scan path (poll_android_picks).
fn chrono_name_stamp() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    // Days and minutes since the epoch, good enough for a name: month/day are approximated
    // from the day count and the hour/minute from the seconds, which keeps the function
    // dependency-free and always printable.
    let days = secs / 86_400;
    let hour = (secs % 86_400) / 3_600;
    let minute = (secs % 3_600) / 60;
    let months = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let month = months[((days / 30) % 12) as usize];
    let day = (days % 30) + 1;
    format!("{month} {day} {hour:02}:{minute:02}")
}

/// Stable identity for a document's saved bookmarks: its file path when it came from disk,
/// otherwise its name and size (which covers the bundled sample and picked phone files).
fn document_key(path: Option<&Path>, name: &str, size_bytes: u64) -> String {
    match path {
        Some(path) => format!("file:{}", path.to_string_lossy().to_lowercase()),
        None => format!("doc:{}:{size_bytes}", name.to_lowercase()),
    }
}

/// Inserts a bookmark for `page` in page order. Returns its index in the list; an existing
/// bookmark on the same page is kept (and its label optionally replaced).
fn bookmark_add(list: &mut Vec<Bookmark>, page: usize, label: Option<String>) -> usize {
    if let Some(pos) = list.iter().position(|b| b.page == page) {
        if let Some(label) = label {
            let trimmed = label.trim();
            if !trimmed.is_empty() {
                list[pos].label = trimmed.to_owned();
            }
        }
        return pos;
    }
    let label = label
        .map(|l| l.trim().to_owned())
        .filter(|l| !l.is_empty())
        .unwrap_or_else(|| format!("Page {}", page + 1));
    let pos = list.partition_point(|b| b.page <= page);
    list.insert(pos, Bookmark { page, label });
    pos
}

/// Renames one bookmark. An empty label falls back to the default "Page N".
fn bookmark_rename(list: &mut [Bookmark], index: usize, label: &str) {
    let Some(bookmark) = list.get_mut(index) else {
        return;
    };
    let trimmed = label.trim();
    bookmark.label = if trimmed.is_empty() {
        format!("Page {}", bookmark.page + 1)
    } else {
        trimmed.chars().take(60).collect()
    };
}

/// Maps a page-space rectangle (PDF points, unrotated, top-left origin) onto the screen
/// rectangle where the page is being drawn, honouring the viewer's rotation.
fn page_box_to_screen(rect: [f32; 4], page_pt: (f32, f32), rotation: u16, page_rect: Rect) -> Rect {
    let (w, h) = page_pt;
    let (dw, dh) = if matches!(rotation % 360, 90 | 270) {
        (h, w)
    } else {
        (w, h)
    };
    let sx = page_rect.width() / dw.max(1.0);
    let sy = page_rect.height() / dh.max(1.0);
    let (ax, ay) = search::rotate_point(rect[0], rect[1], w, h, rotation);
    let (bx, by) = search::rotate_point(rect[2], rect[3], w, h, rotation);
    Rect::from_min_max(
        page_rect.min + Vec2::new(ax.min(bx) * sx, ay.min(by) * sy),
        page_rect.min + Vec2::new(ax.max(bx) * sx, ay.max(by) * sy),
    )
}

/// Paints one search-match highlight; the selected match is warmer and outlined.
fn paint_highlight(painter: &egui::Painter, rect: Rect, current: bool) {
    if rect.width() <= 0.5 || rect.height() <= 0.5 {
        return;
    }
    if current {
        painter.rect_filled(
            rect.expand(1.0),
            CornerRadius::same(3),
            Color32::from_rgba_unmultiplied(255, 148, 56, 132),
        );
        painter.rect_stroke(
            rect.expand(1.0),
            CornerRadius::same(3),
            Stroke::new(1.8, ACCENT),
            StrokeKind::Middle,
        );
    } else {
        painter.rect_filled(
            rect,
            CornerRadius::same(2),
            Color32::from_rgba_unmultiplied(255, 210, 84, 108),
        );
        painter.rect_stroke(
            rect,
            CornerRadius::same(2),
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(204, 146, 28, 120)),
            StrokeKind::Inside,
        );
    }
}

/// Small square icon button for the find bar.
fn find_bar_button(
    ui: &mut Ui,
    rect: Rect,
    salt: &'static str,
    icon: Icon,
    tooltip: &str,
    enabled: bool,
    active: bool,
) -> egui::Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let resp = ui.interact(rect, ui.scope_id().with(salt), sense);
    let hovered = enabled && resp.hovered();
    let pressed = enabled && resp.is_pointer_button_down_on();
    let (bg, fg) = if !enabled {
        (Color32::TRANSPARENT, FAINT.gamma_multiply(0.55))
    } else if pressed {
        (TOOLBAR_PRESSED, ACCENT_DARK)
    } else if active {
        (ACCENT_SOFT, ACCENT)
    } else if hovered {
        (TOOLBAR_HOVER, INK)
    } else {
        (Color32::TRANSPARENT, MUTED)
    };
    if bg != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, CornerRadius::same(9), bg);
    }
    paint_icon(ui.painter(), Rect::from_center_size(rect.center(), Vec2::splat(17.0)), icon, fg);
    if enabled && !tooltip.is_empty() {
        resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(
            egui::RichText::new(tooltip)
                .font(font(Weight::Medium, 11.0))
                .color(SIDEBAR_TEXT),
        )
    } else {
        resp
    }
}

/// Accepts a typed page number such as `"3"`, `" 4 "` or `"2.0"`.
fn parse_page_number(input: &str) -> Option<usize> {
    let trimmed = input.trim();
    trimmed
        .parse::<usize>()
        .ok()
        .or_else(|| trimmed.parse::<f32>().ok().filter(|v| v.is_finite()).map(|v| v.round() as usize))
}

fn paint_page_shadow(painter: &egui::Painter, page_rect: Rect) {
    let shadow_color = |a: u8| Color32::from_rgba_unmultiplied(23, 35, 48, a);
    painter.rect_filled(page_rect.translate(Vec2::new(0.0, 7.0)).expand(12.0), CornerRadius::same(4), shadow_color(9));
    painter.rect_filled(page_rect.translate(Vec2::new(0.0, 4.0)).expand(6.0), CornerRadius::same(3), shadow_color(14));
    painter.rect_filled(page_rect.expand(1.5), CornerRadius::same(2), shadow_color(22));
}

fn zoom_label_button(ui: &mut Ui, zoom: f32, enabled: bool) -> egui::Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(52.0, 34.0), sense);
    let hovered = enabled && resp.hovered();
    let pressed = enabled && resp.is_pointer_button_down_on();
    let (bg, fg) = if !enabled {
        (Color32::TRANSPARENT, FAINT.gamma_multiply(0.55))
    } else if pressed {
        (TOOLBAR_PRESSED, TEXT)
    } else if hovered {
        (TOOLBAR_HOVER, TEXT)
    } else {
        (Color32::TRANSPARENT, TEXT)
    };
    if bg != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, CornerRadius::same(9), bg);
    }
    ui.painter().text(
        rect.center() - Vec2::new(0.0, 0.5),
        Align2::CENTER_CENTER,
        format!("{}%", (zoom * 100.0).round() as i32),
        font(Weight::SemiBold, 12.0),
        fg,
    );
    if enabled {
        resp.on_hover_text(
            egui::RichText::new("Actual size — click for 100%")
                .font(font(Weight::Medium, 11.0))
                .color(SIDEBAR_TEXT),
        )
    } else {
        resp
    }
}

/// Square icon button in the dark sidebar palette, used by the compact bars.
fn compact_icon_button(ui: &mut Ui, icon: Icon, active: bool, enabled: bool, tooltip: &str) -> egui::Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(34.0), sense);
    let hovered = enabled && resp.hovered();
    let pressed = enabled && resp.is_pointer_button_down_on();
    let (bg, fg) = if !enabled {
        (Color32::TRANSPARENT, SIDEBAR_MUTED.gamma_multiply(0.45))
    } else if pressed {
        (SIDEBAR_ACTIVE, WHITE)
    } else if active {
        (ACCENT, WHITE)
    } else if hovered {
        (SIDEBAR_HOVER, Color32::from_rgb(248, 244, 238))
    } else {
        (Color32::TRANSPARENT, SIDEBAR_TEXT)
    };
    if bg != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, CornerRadius::same(9), bg);
    }
    paint_icon(ui.painter(), Rect::from_center_size(rect.center(), Vec2::splat(18.0)), icon, fg);
    if enabled && !tooltip.is_empty() {
        resp.on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(egui::RichText::new(tooltip).font(font(Weight::Medium, 11.0)).color(SIDEBAR_TEXT))
    } else {
        resp
    }
}

fn overlay_round_button(ui: &mut Ui, rect: Rect, icon: Icon, enabled: bool, tooltip: &str) -> egui::Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let resp = ui.interact(rect, ui.scope_id().with(("overlay_btn", tooltip)), sense);
    let hovered = enabled && resp.hovered();
    let painter = ui.painter();
    let c = rect.center();
    if enabled {
        painter.circle_filled(c + Vec2::new(0.0, 3.0), rect.width() * 0.5 + 2.0, Color32::from_rgba_unmultiplied(23, 35, 48, 26));
    }
    painter.circle_filled(c, rect.width() * 0.5, if hovered { WHITE } else { Color32::from_rgb(252, 250, 246) });
    painter.circle_stroke(c, rect.width() * 0.5 - 0.5, Stroke::new(1.0, TOOLBAR_LINE));
    let fg = if !enabled {
        FAINT.gamma_multiply(0.55)
    } else if hovered {
        ACCENT_DARK
    } else {
        TEXT
    };
    paint_icon(painter, Rect::from_center_size(c, Vec2::splat(18.0)), icon, fg);
    if enabled {
        let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
        resp.on_hover_text(egui::RichText::new(tooltip).font(font(Weight::Medium, 11.0)).color(SIDEBAR_TEXT))
    } else {
        resp
    }
}

fn modal_primary_button(label: &str) -> egui::Button<'static> {
    egui::Button::new(egui::RichText::new(label.to_owned()).font(font(Weight::SemiBold, 12.5)).color(WHITE))
        .fill(ACCENT)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(9))
        .min_size(Vec2::new(0.0, 38.0))
}

fn modal_secondary_button(label: &str) -> egui::Button<'static> {
    egui::Button::new(egui::RichText::new(label.to_owned()).font(font(Weight::SemiBold, 12.5)).color(SIDEBAR_TEXT))
        .fill(SIDEBAR_CARD)
        .stroke(Stroke::new(1.0, SIDEBAR_BORDER))
        .corner_radius(CornerRadius::same(9))
        .min_size(Vec2::new(0.0, 38.0))
}

/// A dark inset card with a coloured icon badge, used by every state of the Updates dialog.
fn update_banner(
    ui: &mut Ui,
    icon: Icon,
    icon_color: Color32,
    badge_bg: Color32,
    title: &str,
    body: &str,
) {
    Frame::new()
        .fill(Color32::from_rgb(29, 43, 58))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::hover());
                let center = icon_rect.center();
                ui.painter().circle_filled(center, 16.0, badge_bg);
                paint_icon(
                    ui.painter(),
                    Rect::from_center_size(center, Vec2::splat(16.0)),
                    icon,
                    icon_color,
                );
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    ui.set_width((ui.available_width() - 4.0).max(80.0));
                    ui.add_space(1.0);
                    ui.label(
                        egui::RichText::new(title.to_owned())
                            .font(font(Weight::SemiBold, 13.5))
                            .color(Color32::from_rgb(248, 244, 238)),
                    );
                    ui.add_space(2.0);
                    ui.label(
                        egui::RichText::new(body.to_owned())
                            .font(font(Weight::Regular, 11.8))
                            .color(SIDEBAR_TEXT),
                    );
                });
            });
        });
}

/// Lightly tidies GitHub's Markdown release notes for display (headings and bullet markers).
fn tidy_release_notes(notes: &str) -> String {
    let trimmed = notes.trim();
    if trimmed.is_empty() {
        return "This release includes improvements and fixes.".to_owned();
    }
    trimmed
        .lines()
        .map(|line| {
            let t = line.trim_end();
            let lead = t.trim_start();
            if let Some(heading) = lead
                .strip_prefix("### ")
                .or_else(|| lead.strip_prefix("## "))
                .or_else(|| lead.strip_prefix("# "))
            {
                heading.to_uppercase()
            } else if let Some(bullet) = lead.strip_prefix("- ").or_else(|| lead.strip_prefix("* ")) {
                format!("• {}", bullet.replace("**", ""))
            } else {
                t.replace("**", "")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn update_notes_ui(ui: &mut Ui, notes: &str) {
    ui.label(
        egui::RichText::new("W H A T ' S   N E W")
            .font(font(Weight::SemiBold, 8.5))
            .color(ACCENT_HOVER),
    );
    ui.add_space(4.0);
    let text = tidy_release_notes(notes);
    Frame::new()
        .fill(Color32::from_rgb(17, 27, 38))
        .corner_radius(CornerRadius::same(10))
        .stroke(Stroke::new(1.0, SIDEBAR_BORDER))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ScrollArea::vertical()
                .id_salt("update_notes_scroll")
                .max_height(160.0)
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new(text)
                            .font(font(Weight::Regular, 11.6))
                            .color(SIDEBAR_TEXT),
                    );
                });
        });
}

fn update_progress_ui(ui: &mut Ui, received: u64, total: Option<u64>) {
    let fraction = match total {
        Some(total) if total > 0 => (received as f32 / total as f32).clamp(0.0, 1.0),
        _ => 0.0,
    };
    let (bar, _) = ui.allocate_exact_size(Vec2::new(ui.available_width().max(60.0), 8.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(bar, CornerRadius::same(4), SIDEBAR_CARD);
    if received > 0 {
        let width = (bar.width() * fraction).clamp(6.0, bar.width());
        painter.rect_filled(
            Rect::from_min_size(bar.min, Vec2::new(width, bar.height())),
            CornerRadius::same(4),
            ACCENT,
        );
    }
    ui.add_space(6.0);
    let label = match total {
        Some(total) if total > 0 => format!(
            "{} of {}  ·  {}%",
            format_file_size(received),
            format_file_size(total),
            (fraction * 100.0).round() as i32
        ),
        _ => format!("{} downloaded", format_file_size(received)),
    };
    ui.label(
        egui::RichText::new(label)
            .font(font(Weight::Medium, 11.5))
            .color(SIDEBAR_TEXT),
    );
}

/// Native window handle for the system print dialog owner (Windows only; 0 elsewhere).
#[cfg(target_os = "windows")]
fn owner_window_handle(cc: &eframe::CreationContext<'_>) -> isize {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    match cc.window_handle().map(|handle| handle.as_raw()) {
        Ok(RawWindowHandle::Win32(handle)) => handle.hwnd.get(),
        _ => 0,
    }
}

#[cfg(not(target_os = "windows"))]
fn owner_window_handle(_cc: &eframe::CreationContext<'_>) -> isize {
    0
}

fn section_label(ui: &mut Ui, text: &str) {
    ui.label(
        egui::RichText::new(text.to_owned())
            .font(font(Weight::SemiBold, 8.5))
            .color(SIDEBAR_MUTED),
    );
}

fn print_choice_button(label: &str, selected: bool) -> egui::Button<'static> {
    egui::Button::new(
        egui::RichText::new(label.to_owned())
            .font(font(Weight::SemiBold, 11.5))
            .color(if selected { WHITE } else { SIDEBAR_TEXT }),
    )
    .fill(if selected { ACCENT } else { SIDEBAR_CARD })
    .stroke(if selected {
        Stroke::NONE
    } else {
        Stroke::new(1.0, SIDEBAR_BORDER)
    })
    .corner_radius(CornerRadius::same(9))
    .min_size(Vec2::new(0.0, 34.0))
}

fn step_button(label: &'static str, enabled: bool) -> egui::Button<'static> {
    let fg = if enabled {
        SIDEBAR_TEXT
    } else {
        SIDEBAR_MUTED.gamma_multiply(0.5)
    };
    egui::Button::new(
        egui::RichText::new(label)
            .font(font(Weight::SemiBold, 15.0))
            .color(fg),
    )
    .fill(SIDEBAR_CARD)
    .stroke(Stroke::new(1.0, SIDEBAR_BORDER))
    .corner_radius(CornerRadius::same(8))
    .min_size(Vec2::new(34.0, 32.0))
    .sense(if enabled {
        Sense::click()
    } else {
        Sense::hover()
    })
}

fn number_field(ui: &mut Ui, salt: &'static str, value: &mut String, enabled: bool) -> egui::Response {
    let frame = Frame::new()
        .fill(if enabled { FIELD_BG } else { SIDEBAR_CARD })
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(8, 5))
        .stroke(Stroke::new(
            1.0,
            if enabled { FIELD_BORDER } else { SIDEBAR_BORDER },
        ));
    frame
        .show(ui, |ui| {
            ui.add_enabled(
                enabled,
                TextEdit::singleline(value)
                    .id_salt(salt)
                    .frame(Frame::NONE)
                    .desired_width(42.0)
                    .char_limit(5)
                    .font(font(Weight::SemiBold, 12.5))
                    .text_color(if enabled { TEXT } else { SIDEBAR_MUTED })
                    .align(Align2::CENTER_CENTER)
                    .margin(Margin::symmetric(2, 2)),
            )
        })
        .inner
}

/// Turns the print dialog's page choice into zero-based page indices, or a readable error.
fn resolve_print_pages(
    range: PrintRange,
    from: &str,
    to: &str,
    count: usize,
    current: usize,
) -> Result<Vec<usize>, String> {
    if count == 0 {
        return Err("There are no pages to print.".to_owned());
    }
    match range {
        PrintRange::All => Ok((0..count).collect()),
        PrintRange::Current => Ok(vec![current.min(count - 1)]),
        PrintRange::Custom => {
            let (Some(start), Some(end)) = (parse_page_number(from), parse_page_number(to)) else {
                return Err("Enter a page number for both From and To.".to_owned());
            };
            if start == 0 || end == 0 {
                return Err("Pages are numbered from 1.".to_owned());
            }
            if start > end {
                return Err("The From page must come before the To page.".to_owned());
            }
            if end > count {
                let noun = if count == 1 { "page" } else { "pages" };
                return Err(format!("This document has only {count} {noun}."));
            }
            Ok((start - 1..end).collect())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_sample_has_five_readable_pages() {
        let pdf = Pdf::new(SAMPLE_PDF.to_vec()).expect("bundled sample parses");
        assert_eq!(pdf.pages().len(), 5);
        for page in pdf.pages().iter() {
            let (w, h) = page.render_dimensions();
            assert!((w - 612.0).abs() < 0.5, "unexpected sample width {w}");
            assert!((h - 792.0).abs() < 0.5, "unexpected sample height {h}");
        }
    }

    #[test]
    fn zoom_steps_stay_inside_limits() {
        assert!(ZOOM_STEPS.windows(2).all(|pair| pair[0] < pair[1]));
        assert_eq!(ZOOM_STEPS[0], MIN_ZOOM);
        assert_eq!(*ZOOM_STEPS.last().unwrap(), MAX_ZOOM);
    }

    #[test]
    fn page_field_accepts_plain_and_decimal_numbers() {
        assert_eq!(parse_page_number("3"), Some(3));
        assert_eq!(parse_page_number(" 4 "), Some(4));
        assert_eq!(parse_page_number("2.0"), Some(2));
        assert_eq!(parse_page_number("five"), None);
        assert_eq!(parse_page_number(""), None);
        assert_eq!(parse_page_number("inf"), None);
    }

    #[test]
    fn print_range_resolves_all_current_and_custom_pages() {
        assert_eq!(
            resolve_print_pages(PrintRange::All, "", "", 5, 2),
            Ok(vec![0, 1, 2, 3, 4])
        );
        assert_eq!(
            resolve_print_pages(PrintRange::Current, "", "", 5, 2),
            Ok(vec![2])
        );
        assert_eq!(
            resolve_print_pages(PrintRange::Custom, "2", "4", 5, 0),
            Ok(vec![1, 2, 3])
        );
        assert_eq!(
            resolve_print_pages(PrintRange::Custom, "3", "3", 5, 0),
            Ok(vec![2])
        );
        assert_eq!(
            resolve_print_pages(PrintRange::Custom, "1", "5", 5, 0),
            Ok(vec![0, 1, 2, 3, 4])
        );
        assert!(resolve_print_pages(PrintRange::Custom, "4", "2", 5, 0).is_err());
        assert!(resolve_print_pages(PrintRange::Custom, "0", "2", 5, 0).is_err());
        assert!(resolve_print_pages(PrintRange::Custom, "1", "6", 5, 0).is_err());
        assert!(resolve_print_pages(PrintRange::Custom, "x", "2", 5, 0).is_err());
        assert!(resolve_print_pages(PrintRange::All, "", "", 0, 0).is_err());
    }

    #[test]
    fn bookmarks_are_kept_in_page_order_with_readable_defaults() {
        let mut list: Vec<Bookmark> = Vec::new();
        assert_eq!(bookmark_add(&mut list, 2, None), 0);
        assert_eq!(bookmark_add(&mut list, 0, None), 0);
        assert_eq!(bookmark_add(&mut list, 1, Some("  Notes  ".to_owned())), 1);
        assert_eq!(list.iter().map(|b| b.page).collect::<Vec<_>>(), vec![0, 1, 2]);
        assert_eq!(list[0].label, "Page 1");
        assert_eq!(list[1].label, "Notes");
        assert_eq!(list[2].label, "Page 3");
        // Bookmarking the same page again never duplicates it; a new label replaces the old.
        assert_eq!(bookmark_add(&mut list, 1, None), 1);
        assert_eq!(bookmark_add(&mut list, 1, Some("Renamed".to_owned())), 1);
        assert_eq!(list.len(), 3);
        assert_eq!(list[1].label, "Renamed");
    }

    #[test]
    fn renaming_a_bookmark_keeps_a_label_and_ignores_bad_indexes() {
        let mut list = vec![
            Bookmark { page: 3, label: "Old".to_owned() },
            Bookmark { page: 4, label: "Second".to_owned() },
        ];
        bookmark_rename(&mut list, 0, "  Chapter two  ");
        assert_eq!(list[0].label, "Chapter two");
        bookmark_rename(&mut list, 0, "   ");
        assert_eq!(list[0].label, "Page 4");
        bookmark_rename(&mut list, 9, "nowhere");
        assert_eq!(list[1].label, "Second");
        let long = "x".repeat(100);
        bookmark_rename(&mut list, 1, &long);
        assert_eq!(list[1].label.chars().count(), 60);
    }

    struct MemStorage(HashMap<String, String>);
    impl Storage for MemStorage {
        fn get_string(&self, key: &str) -> Option<String> {
            self.0.get(key).cloned()
        }
        fn set_string(&mut self, key: &str, value: String) {
            self.0.insert(key.to_owned(), value);
        }
        fn remove_string(&mut self, key: &str) {
            self.0.remove(key);
        }
        fn flush(&mut self) {}
    }

    #[test]
    fn bookmarks_round_trip_through_eframe_storage_per_document() {
        let mut storage = MemStorage(HashMap::new());
        let sample_key = document_key(None, SAMPLE_NAME, SAMPLE_PDF.len() as u64);
        let file_key = document_key(Some(Path::new("C:\\Docs\\Other.pdf")), "Other.pdf", 4096);
        let phone_key = document_key(None, "Scanned.pdf", 900);
        assert_ne!(sample_key, file_key);
        assert_ne!(phone_key, file_key);

        let mut saved: HashMap<String, Vec<Bookmark>> = HashMap::new();
        saved.insert(
            sample_key.clone(),
            vec![
                Bookmark { page: 0, label: "Cover".to_owned() },
                Bookmark { page: 2, label: "Five ways · read deeply".to_owned() },
            ],
        );
        saved.insert(file_key.clone(), vec![Bookmark { page: 11, label: "Page 12".to_owned() }]);
        eframe::set_value(&mut storage, BOOKMARKS_KEY, &saved);

        // A "restart": read the map back with the same calls the app makes on launch.
        let loaded: HashMap<String, Vec<Bookmark>> =
            eframe::get_value(&storage, BOOKMARKS_KEY).expect("bookmarks deserialize");
        assert_eq!(loaded, saved);
        assert_eq!(loaded[&sample_key].len(), 2);
        assert_eq!(loaded[&sample_key][1].label, "Five ways · read deeply");
        assert_eq!(loaded[&file_key][0].page, 11);

        // Opening a different document does not disturb the first document's bookmarks.
        let mut after = loaded.clone();
        bookmark_add(after.entry(phone_key.clone()).or_default(), 4, Some("Receipt".to_owned()));
        eframe::set_value(&mut storage, BOOKMARKS_KEY, &after);
        let again: HashMap<String, Vec<Bookmark>> = eframe::get_value(&storage, BOOKMARKS_KEY).unwrap();
        assert_eq!(again[&sample_key], saved[&sample_key]);
        assert_eq!(again[&phone_key][0].label, "Receipt");

        // Recent files and bookmarks share one storage without stepping on each other.
        let recent = vec![RecentFile { path: PathBuf::from("C:\\Docs\\Other.pdf"), name: "Other.pdf".to_owned() }];
        eframe::set_value(&mut storage, RECENT_KEY, &recent);
        let bookmarks_still: HashMap<String, Vec<Bookmark>> = eframe::get_value(&storage, BOOKMARKS_KEY).unwrap();
        assert_eq!(bookmarks_still, again);
        let recent_again: Vec<RecentFile> = eframe::get_value(&storage, RECENT_KEY).unwrap();
        assert_eq!(recent_again.len(), 1);
    }

    #[test]
    fn safe_area_defaults_to_unknown_and_reports_when_any_side_is_set() {
        let unknown = SafeArea::default();
        assert!(!unknown.is_known());
        assert!(SafeArea { top: 24.0, ..SafeArea::default() }.is_known());
        assert!(SafeArea { bottom: 18.0, ..SafeArea::default() }.is_known());
        assert!(SafeArea { top: 0.0, left: 12.0, right: 0.0, bottom: 0.0 }.is_known());
        // Zero on every side means nothing has been reported yet.
        assert!(!SafeArea { top: 0.0, left: 0.0, right: 0.0, bottom: 0.0 }.is_known());
    }

    #[test]
    fn highlight_boxes_follow_page_rotation() {
        // A 612x792 page turned 90° and drawn at half size occupies 396x306 on screen.
        let page_rect = Rect::from_min_size(Pos2::new(100.0, 50.0), Vec2::new(396.0, 306.0));
        // A 72pt box at the unrotated page's top-left moves to the top-right after a quarter turn.
        let b = page_box_to_screen([0.0, 0.0, 72.0, 72.0], (612.0, 792.0), 90, page_rect);
        assert!((b.width() - 36.0).abs() < 0.01);
        assert!((b.height() - 36.0).abs() < 0.01);
        assert!((b.right() - page_rect.right()).abs() < 0.01);
        assert!((b.top() - page_rect.top()).abs() < 0.01);
        // Unrotated and 180° keep the box inside the page rectangle.
        for rotation in [0u16, 90, 180, 270] {
            let r = page_box_to_screen([100.0, 200.0, 260.0, 230.0], (612.0, 792.0), rotation, page_rect);
            assert!(r.left() >= page_rect.left() - 0.01 && r.right() <= page_rect.right() + 0.01, "rot {rotation}: {r:?}");
            assert!(r.top() >= page_rect.top() - 0.01 && r.bottom() <= page_rect.bottom() + 0.01, "rot {rotation}: {r:?}");
        }
    }
}

fn save_screenshot(path: &Path, image: &Arc<ColorImage>) -> Result<(), String> {
    let [width, height] = image.resolution();
    if width == 0 || height == 0 {
        return Err("Screenshot was empty".to_owned());
    }
    let mut rgba = Vec::with_capacity(width * height * 4);
    for pixel in image.pixels() {
        rgba.extend_from_slice(&pixel.to_array());
    }
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
    }
    ::image::save_buffer(path, &rgba, width as u32, height as u32, ::image::ColorType::Rgba8)
        .map_err(|e| e.to_string())
}
