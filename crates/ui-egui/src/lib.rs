//! GridCraft's egui frontend: an Excel-style window (title bar with Quick Access Toolbar,
//! ribbon, formula bar, grid, sheet tabs, status bar) over `gridcraft-engine`.
//!
//! The UI is thin: it reads engine state and acts through [`SheetApp::run`] (engine commands by
//! id). Everything it can do is also reachable over the control channel ([`control`]).
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]
#![forbid(unsafe_code)]

/// GridCraft as craft-update knows it, with its 128 px icon and accent colour: the update
/// prompt shows both, and an AppImage's menu entry gets the icon.
#[cfg(not(target_arch = "wasm32"))]
pub const UPDATE_APP: craft_update::app::App = craft_update::app::App {
    icon_png: Some(include_bytes!("../../../assets/app-icon/hicolor/128x128/apps/ai.storyteller.gridcraft.png")),
    accent: Some([0x1f, 0x9d, 0x55]),
    ..craft_update::suite::GRIDCRAFT
};

#[cfg(not(target_arch = "wasm32"))]
pub mod agents;
pub mod backstage;
mod border_preview;
mod capture;
mod cell_pictures;
pub mod channel;
mod chartcache;
pub mod chartview;
pub mod code_editor;
mod combo_menu;
pub mod control;
pub mod control_ui;
mod craft_fonts_policy;
pub mod credits;
pub mod dialogs;
pub mod dnd;
#[cfg(not(target_arch = "wasm32"))]
pub mod doc_windows;
pub mod editor;
pub mod equation;
mod floating_pictures;
pub mod fonts;
pub mod form_controls;
pub mod formula_bar;
mod formula_locale;
pub mod frame;
pub mod framework;
pub mod function_library;
pub mod grid;
pub mod i18n;
pub mod icons;
pub mod keymap;
pub mod keytips;
pub mod macro_editor;
pub mod macro_ui;
mod namevolatile;
pub mod objects;
pub mod outline;
pub mod panes;
pub mod paper_view;
pub mod pivot_pane;
pub mod printing;
pub mod quick_analysis;
pub mod ribbon;
pub mod selection_glide;
mod sparkcache;
pub mod tabs;
pub mod text_box;
mod text_direction;
pub mod theme;
#[cfg(not(target_arch = "wasm32"))]
mod updates_ui;
#[cfg(not(target_arch = "wasm32"))]
mod viewports;
pub mod widgets;
mod window_ui;
pub mod wordart;

pub use window_ui::WindowUi;

use std::collections::HashMap;

use gridcraft_engine::core::{CellRef, RangeRef};
use gridcraft_engine::{Session, UiRequest};
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};

pub use control::{ControlRequest, ControlResponse};

mod app;
mod clock;
mod services;
mod state;

pub use clock::{monotonic_ms, now_ms};
pub use services::{Chrome, Inbox, Services};
pub use state::{NoticeKind, OpenWindow, SaveAnswer, SaveLossAnswer, SheetView};
pub mod desktop_theme;

fn parse_resize_direction(value: &str) -> Option<egui::ResizeDirection> {
    match value {
        "north" => Some(egui::ResizeDirection::North),
        "south" => Some(egui::ResizeDirection::South),
        "east" => Some(egui::ResizeDirection::East),
        "west" => Some(egui::ResizeDirection::West),
        "northeast" => Some(egui::ResizeDirection::NorthEast),
        "northwest" => Some(egui::ResizeDirection::NorthWest),
        "southeast" => Some(egui::ResizeDirection::SouthEast),
        "southwest" => Some(egui::ResizeDirection::SouthWest),
        _ => None,
    }
}

/// Persisted UI preferences.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct UiState {
    /// The manual preference, retained when following the system appearance.
    pub dark: bool,
    pub system_theme: bool,
    pub ribbon_tab: String,
    pub ribbon_collapsed: bool,
    pub formula_bar_expanded: bool,
    /// Lines the expanded formula bar shows: the height its bottom edge was last dragged to.
    /// Expanding it again (the chevron, Ctrl+Shift+U) returns to that height.
    pub formula_bar_lines: usize,
    pub status_bar: bool,
    /// Motion in the UI: the selection outline glides to a new selection (View ▸ Animations).
    pub animations: bool,
    /// Enable AutoComplete for cell values (File ▸ Options ▸ Editing): typed text is completed
    /// from the one matching entry in the same column.
    pub autocomplete: bool,
    /// Double-click edits the cell instead of selecting its formula precedents.
    pub edit_directly_in_cells: bool,
    /// Tint the active cell's whole row (File ▸ Options ▸ General), on every sheet and workbook, so
    /// the eye keeps its place across a wide table. A preference: nothing goes into the file.
    pub highlight_active_row: bool,
    /// AutoSave (the title-bar switch): save saved-to-file .xlsx workbooks shortly after every
    /// change. A preference like the rest of this struct — it stays on across restarts (#1901).
    pub autosave: bool,
    pub recent: Vec<String>,
    /// One-shot keytip request for a ribbon control: set when a keytip action resolves to
    /// [`keytips::Action::Control`], consumed (and cleared) by the control's render site.
    #[serde(skip)]
    pub keytip_invoke: Option<&'static str>,
    /// A keytip control request for the next frame: its tab was switched to this frame, so its
    /// control is drawn only then.
    #[serde(skip)]
    pub keytip_invoke_next: Option<&'static str>,
    /// Interface language. English by default (so tests and headless renders never depend on the
    /// host's locale); the desktop app starts from [`i18n::Language::system`] when `ui.json` has
    /// no usable language (see [`i18n::saved_language`]). An unknown saved value reads as English
    /// rather than failing the whole `UiState`.
    #[serde(deserialize_with = "i18n::lenient")]
    pub language: i18n::Language,
    /// Interface size in percent on top of the desktop's scale (100 = Auto), applied as egui's
    /// zoom factor so the ribbon, menus, dialogs and grid grow together. Kept within
    /// [`INTERFACE_SCALE_MIN`]..=[`INTERFACE_SCALE_MAX`]; a malformed saved value reads as 100.
    #[serde(deserialize_with = "lenient_interface_scale")]
    pub interface_scale: u16,
}

pub const INTERFACE_SCALE_MIN: u16 = 75;
pub const INTERFACE_SCALE_MAX: u16 = 200;

/// A requested interface size, rounded and clamped to the supported range; `None` when it isn't
/// a finite number.
pub fn clamp_interface_scale(percent: f64) -> Option<u16> {
    percent.is_finite().then(|| percent.round().clamp(INTERFACE_SCALE_MIN as f64, INTERFACE_SCALE_MAX as f64) as u16)
}

fn lenient_interface_scale<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u16, D::Error> {
    let v = Json::deserialize(d)?;
    Ok(v.as_f64().and_then(clamp_interface_scale).unwrap_or(100))
}

impl Default for UiState {
    fn default() -> Self {
        UiState {
            dark: false,
            system_theme: false,
            ribbon_tab: "Home".into(),
            ribbon_collapsed: false,
            formula_bar_expanded: false,
            formula_bar_lines: formula_bar::MAX_LINES,
            status_bar: true,
            animations: true,
            autocomplete: true,
            edit_directly_in_cells: true,
            highlight_active_row: false,
            autosave: false,
            recent: vec![],
            keytip_invoke: None,
            keytip_invoke_next: None,
            language: i18n::Language::En,
            interface_scale: 100,
        }
    }
}

impl UiState {
    /// The state saved by an earlier run, as the app starts with it. The ribbon tab is written to
    /// the preferences but not restored: Excel opens on Home every launch, so a contextual tab
    /// (Table Design) cannot come back with nothing selected to justify it.
    pub fn at_startup(mut self) -> Self {
        self.ribbon_tab = "Home".into();
        self
    }

    pub fn theme_preference(&self) -> egui::ThemePreference {
        if self.system_theme {
            egui::ThemePreference::System
        } else if self.dark {
            egui::ThemePreference::Dark
        } else {
            egui::ThemePreference::Light
        }
    }

    /// The zoom factor for the interface size preference.
    pub fn zoom_factor(&self) -> f32 {
        clamp_interface_scale(self.interface_scale as f64).unwrap_or(100) as f32 / 100.0
    }

    pub fn theme_mode(&self) -> &'static str {
        if self.system_theme {
            "system"
        } else if self.dark {
            "dark"
        } else {
            "light"
        }
    }
}

/// A dismissible bar under the ribbon, in the spirit of Excel's message bar. Used to tell the
/// user what an opened file carried that GridCraft handled differently (e.g. preserved macros).
#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub text: String,
    pub kind: NoticeKind,
    /// Optional button: `(label, dialog name)` — opens that dialog when clicked.
    pub action: Option<(String, String)>,
}

#[derive(Clone, Debug, Default)]
pub struct Perf {
    pub frame_ms: f64,
    pub grid_ms: f64,
    pub fps: f64,
    last: f64,
}

/// The folders an agent's requests may use (`gridcraft_engine::file_access`).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) type AgentRoots = std::sync::Arc<gridcraft_engine::file_access::AutomationRoots>;
/// Each open workbook by document uid, to tell later which ones changed.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) type WorkbookSnapshot = Vec<(u64, std::sync::Arc<gridcraft_engine::model::Workbook>)>;

pub struct SheetApp {
    pub session: Session,
    pub ui: UiState,
    /// The window chrome to draw (see [`Chrome`]).
    pub chrome: Chrome,
    /// Scroll position per (window id, sheet uid): each sheet keeps its own when sheets are
    /// inserted, deleted or moved.
    pub views: HashMap<(u64, u64), SheetView>,
    pub editor: Option<editor::EditState>,
    pub text_box_editor: Option<text_box::EditState>,
    pub dialog: Option<dialogs::Dialog>,
    /// The File tab's Backstage view, when open (UI-only; replaces the ribbon, grid and tabs).
    pub backstage: Option<backstage::Backstage>,
    pub message: Option<(String, String)>,
    pub toast: Option<(String, f64)>,
    /// Dismissible info bar under the ribbon (open-time notices).
    pub notice: Option<Notice>,
    /// Collaborators' selections, drawn on the grid (set by the host, such as webxdc).
    pub peers: Vec<Peer>,
    /// Set by the host (webxdc).
    pub start: Start,
    pub services: Services,
    pub printing: printing::State,
    /// File › Print's page range (Pages … to …), set there or by `ui.printSettings`. Each window
    /// has its own, parked with its other interface state while another window is active.
    pub print_pages: printing::PageRange,
    print_feedback_seen: Option<printing::Feedback>,
    /// Synthetic input from agents, one batch per step (drags need several steps).
    pub synthetic: std::collections::VecDeque<Vec<egui::Event>>,
    /// The current wheel touch has seen Ctrl/Cmd (see `grid::end_stuck_ctrl_wheel`).
    ctrl_wheel: bool,
    /// The front synthetic batch was injected into `RawInput` but no `ui` pass has applied it
    /// yet. eframe retains that unconsumed input across hidden logic-only ticks; the flag makes
    /// the hook offer it once and asks for a hidden paint until a UI pass applies it.
    pub(crate) synthetic_pending: bool,
    /// `cumulative_pass_nr` when the front batch was last injected. A completed egui pass that
    /// did not apply it (the font gate's early return) consumed the events with `begin_pass`
    /// without reaching input handling, so the hook must offer the same step again.
    pub(crate) synthetic_injected_at_pass: Option<u64>,
    /// A pass since the last `before_input` applied control-channel input. The framework queues the links the
    /// passes click as requests that run at the next `before_input`, so this carries the input's origin to it.
    pub(crate) links_from_synthetic: bool,
    pub control_rx: Option<std::sync::mpsc::Receiver<ControlRequest>>,
    /// Agents in this window through the ArtCraft Launcher's switch; `None` without a settings
    /// folder, in a nightly and in tests.
    #[cfg(not(target_arch = "wasm32"))]
    pub agents: Option<agents::Agents>,
    /// The agent folders while input an agent queued (`ui.key`, `ui.click`, …) is still being
    /// applied: the app's passes run confined to them until that input is gone
    /// (`control::poll_agents`).
    #[cfg(not(target_arch = "wasm32"))]
    pub agent_input: Option<std::sync::Arc<gridcraft_engine::file_access::AutomationRoots>>,
    /// Workbooks an agent changed since they were last saved, with that agent's folders: AutoSave
    /// writes them only inside those folders (`autosave`).
    #[cfg(not(target_arch = "wasm32"))]
    pub agent_changed: std::collections::HashMap<u64, std::sync::Arc<gridcraft_engine::file_access::AutomationRoots>>,
    /// Each workbook as it was when the agent's queued input last started a frame, to see what
    /// that input changed.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) agent_seen: WorkbookSnapshot,
    /// A cell draft an agent's input opened or typed into, with that agent's folders and the
    /// workbooks as they were then: whoever commits it later, the change is the agent's for AutoSave.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) agent_draft: Option<(AgentRoots, WorkbookSnapshot)>,
    /// The cell draft's text when the agent's queued input last started a frame (`None`: no draft),
    /// so only a draft that input opens or changes becomes the agent's.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) agent_seen_draft: Option<String>,
    pub grid: grid::GridState,
    pub(crate) tab_strip_ratio_request: Option<tabs::TabStripRatioRequest>,
    pub perf: Perf,
    pub fonts_ready: bool,
    fonts_set: bool,
    /// Test harness set: rebuilds use the deterministic pinned font set instead of the host scan.
    prepared_fonts: bool,
    /// Workbook fonts bound into the current font set; a change rebinds (installed fonts only).
    fonts_bound: Vec<String>,
    /// The open workbooks' (uid, revision), folded, that `fonts_bound` was computed for, so the
    /// style tables are walked only when a workbook changes.
    fonts_seen: (u64, u64),
    /// Set while a font-set change is pending activation: skip this frame's paint, like the
    /// startup `fonts_ready` gate (egui applies new definitions at the next pass).
    fonts_rebind: bool,
    /// Han face order the installed fonts were built with; a language switch rebuilds the fonts
    /// only when it changes this (see `theme::HanOrder`).
    fonts_han: Option<theme::HanOrder>,
    effective_dark: bool,
    /// The desktop's light/dark choice, watched while the app runs (Linux has no winit answer).
    desktop_theme: desktop_theme::DesktopTheme,
    /// The last answer [`desktop_theme`] gave, so a frame that asks costs nothing.
    desktop_dark: Option<bool>,
    pub name_box: Option<String>,
    /// Transient ribbon keyboard navigation; never saved with UI preferences.
    pub keytips: keytips::KeyTips,
    pub(crate) shots: control::Shots,
    /// Monotonic epoch of [`control::CaptureGeometry`]: any resize/DPI/zoom/surface change bumps
    /// it, including a change back to an earlier value, so a capture taken in another layout is
    /// never saved against the current geometry.
    pub(crate) capture_epoch: u64,
    /// The geometry `capture_epoch` describes; `None` before the first frame.
    pub(crate) capture_geometry: Option<control::CaptureGeometry>,
    /// The recorded geometry came from a native `RawInput` frame (see `raw_input_hook`). When
    /// false (a bare test/embedder that never runs the hook) capture code falls back to egui's
    /// current input instead of reusing a stale recorded value.
    pub(crate) capture_geometry_from_raw: bool,
    /// The floating object selected on the sheet (chart, picture, shape, equation or slicer).
    pub selected_object: Option<gridcraft_engine::model::ObjRef>,
    /// Rendered charts kept between frames ([`chartcache`]).
    pub(crate) chart_cache: std::sync::Mutex<chartcache::ChartCache>,
    /// Laid-out sparklines kept between frames ([`sparkcache`]).
    pub(crate) spark_cache: std::sync::Mutex<sparkcache::SparkCache>,
    /// Whether the active workbook has a volatile defined name, shared by charts and sparklines
    /// ([`namevolatile`]).
    pub(crate) name_volatility: std::sync::Mutex<namevolatile::NameVolatility>,
    /// The system clipboard's text when GridCraft last copied without publishing to it (a
    /// control-channel or MCP `edit.copy`/`edit.cut`). While the system clipboard still holds this
    /// text, GridCraft's copy is the newer one and Paste uses it.
    clipboard_text_at_copy: Option<String>,
    /// The system clipboard's text right after GridCraft's last cut (the published text, or the
    /// text noted for an unpublished cut); `None` after a copy, or once the clipboard is seen
    /// holding other text. Once the cut has been pasted, Paste leaves this text alone.
    cut_text: Option<String>,
    /// Save losses the user said yes to, per document uid: saving asks again only about others.
    accepted_losses: std::collections::HashMap<u64, gridcraft_engine::cmd::file::SaveLosses>,
    /// The losses AutoSave last held back for, per document uid, so it says so once.
    held_losses: std::collections::HashMap<u64, gridcraft_engine::cmd::file::SaveLosses>,
    /// What follows the save being run, until a question holds that save back and takes it along.
    after_save: Option<state::AfterSave>,
    /// A run of Tabs: (doc uid, sheet, column it started in, cell the last Tab landed on).
    /// Enter on that cell goes to the next row in the starting column, as in Excel (#911).
    tab_run: Option<(u64, usize, u32, CellRef)>,
    /// Automate › Macros: relative recording, recent macros, a macro's question.
    pub macros: macro_ui::MacroUi,
    pub started: f64,
    /// Every unsaved workbook has been answered for quitting (or `app.quit` asked): the next
    /// window close goes through.
    pub allow_close: bool,
    /// Linux/BSD: the window has no system frame; the title bar draws minimize, maximize and
    /// close, and the window resizes from its edges (`ribbon::window_frame`).
    pub window_controls: bool,
    viewport_commands: Vec<egui::ViewportCommand>,
    /// A quit question is waiting in the active window: [`doc_windows`] brings its native window
    /// to the front, also when the app is hidden or the window minimized (a Dock quit).
    pub bring_forward: bool,
    /// View › Switch Windows opens its list on the next frame the View tab draws (asked for by a
    /// key tip, the command search or a menu, possibly while another tab was showing).
    pub(crate) open_switch_windows: bool,
    /// The window whose interface state the per-window fields above hold (see [`WindowUi`]).
    ui_window: Option<u64>,
    /// The other windows' interface state, by window id.
    parked: HashMap<u64, WindowUi>,
    /// Each window is a native window of its own ([`doc_windows`] on the desktop): a window's
    /// close button closes that window, and quitting is asked for separately. Without it (web,
    /// tests, embedding hosts) one window shows the active workbook window, and its close button
    /// quits.
    pub native_windows: bool,
    /// View › Arrange All's layout and windows, waiting for the native windows to move.
    pub arrange_windows: Option<(String, Vec<u64>)>,
    /// The update check, the startup prompt and a running self-update (desktop only).
    #[cfg(not(target_arch = "wasm32"))]
    updates_rt: updates_ui::Runtime,
    /// The framework dialogs GridCraft keeps as values (the update dialogs), run once per frame
    /// after GridCraft's own UI in the root window's pass.
    pub framework_dialogs: craft_ui::dialog::DialogHost,
    /// Who GridCraft is to the framework's dialogs.
    framework_host: std::sync::Arc<craft_host::Host>,
}

pub use gridcraft_engine::OTHER_DOCUMENTS;

/// The start screen of a host whose one document may not exist yet (webxdc: a chat nobody has
/// started a workbook in).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Start {
    /// The document exists; the sheet shows.
    #[default]
    Off,
    /// Shown in place of the sheet: New blank workbook, or Open a file (which arrives through
    /// [`Services::inbox`]).
    Shown,
    /// The user chose a blank workbook: the host creates it and turns the screen off.
    Blank,
    /// The host is still loading the document (webxdc: the messenger is replaying the chat's
    /// updates); nothing to show or edit yet.
    Loading,
}

/// A collaborator looking at a document: the grid outlines their selection in their colour and
/// tags their active cell with their name.
#[derive(Clone, Debug)]
pub struct Peer {
    pub name: String,
    /// [`gridcraft_engine::DocState::uid`] of the document and the sheet they look at.
    pub doc: u64,
    pub sheet: usize,
    pub selection: gridcraft_engine::Selection,
    /// Picks their colour from the grid's reference colours.
    pub color: usize,
}

/// Strips the engine's error prefixes for message boxes.
pub fn clean_error(e: &str) -> String {
    if let Some(rest) = e.split_once("`: ").map(|(_, r)| r) {
        return rest.to_string();
    }
    e.to_string()
}

/// Where a tap starts typing this frame (the active cell, the formula bar), in points. iOS opens the on-screen keyboard
/// only for a text field focused inside the touch handler itself, so the web shell focuses its text input there.
pub fn keyboard_zones(ctx: &egui::Context) -> Vec<egui::Rect> {
    ctx.data(|d| d.get_temp(egui::Id::unique(KEYBOARD_ZONES))).unwrap_or_default()
}

/// Whether a tap at `p` (points) starts typing: it hits a keyboard zone with no menu, popup or window over it.
pub fn tap_opens_keyboard(ctx: &egui::Context, p: egui::Pos2) -> bool {
    keyboard_zones(ctx).iter().any(|z| z.contains(p)) && ctx.layer_id_at(p).is_some_and(|l| l.order == egui::Order::Background)
}

/// Asks for the platform text input (the on-screen keyboard) at `rect` unless a focused text field already did:
/// an editor's TextEdit takes focus a frame late, and the keyboard must not drop meanwhile.
pub(crate) fn keep_keyboard(ctx: &egui::Context, rect: egui::Rect) {
    ctx.output_mut(|o| {
        o.ime.get_or_insert_with(|| {
            egui::output::IMEOutput::new(egui::Id::unique("gridcraft.keep_keyboard"), 1, egui::IMEPurpose::Normal, rect, rect)
        });
    });
}

/// The active cell's keyboard zone this frame, in points. iOS often keeps the keyboard down for a text field focused
/// from script, even inside a touch handler, but a tap on the field itself always opens it: so on touch screens the
/// web shell lays its (transparent) text input over this rect, and reports a tap on it with [`tap_cell_zone`].
pub fn cell_zone(ctx: &egui::Context) -> Option<egui::Rect> {
    ctx.data(|d| d.get_temp(egui::Id::unique(CELL_ZONE)))
}

/// The text input over [`cell_zone`] was tapped: the next frame edits the active cell.
pub fn tap_cell_zone(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique(CELL_TAPPED), true));
    ctx.request_repaint();
}

/// The events eframe sends for a finger on its canvas, at `pos` (points): a primary press as it lands, moves, a
/// release as it lifts. The web shell sends them itself for a drag that began on its text input over [`cell_zone`],
/// which eframe's canvas listeners never see.
pub fn finger_events(phase: egui::TouchPhase, id: egui::TouchId, pos: egui::Pos2) -> Vec<egui::Event> {
    use egui::{Event, PointerButton, TouchPhase};
    let button = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    let touch = Event::Touch { device_id: egui::TouchDeviceId(0), id, phase, pos, force: None };
    match phase {
        TouchPhase::Start => vec![button(true), touch],
        TouchPhase::Move => vec![Event::PointerMoved(pos), touch],
        TouchPhase::End | TouchPhase::Cancel => vec![button(false), Event::PointerGone, touch],
    }
}

/// A long press on the web shell's text input over [`cell_zone`], at `pos` (points): a secondary press held as it
/// lands, moves, a release as it lifts. The grid selects from the cell to wherever it is dragged, or opens the context
/// menu when it lifts without moving.
pub fn long_press_events(phase: egui::TouchPhase, pos: egui::Pos2) -> Vec<egui::Event> {
    use egui::{Event, PointerButton, TouchPhase};
    let button = |pressed| Event::PointerButton { pos, button: PointerButton::Secondary, pressed, modifiers: egui::Modifiers::NONE };
    match phase {
        TouchPhase::Start => vec![Event::PointerMoved(pos), button(true)],
        TouchPhase::Move => vec![Event::PointerMoved(pos)],
        TouchPhase::End | TouchPhase::Cancel => vec![button(false), Event::PointerGone],
    }
}

/// Publishes the active cell's keyboard zone (none while the cell doesn't show or keeps its tap); true when its text
/// input was tapped since the last frame.
pub(crate) fn cell_keyboard_zone(ctx: &egui::Context, rect: Option<egui::Rect>) -> bool {
    if let Some(rect) = rect {
        add_keyboard_zone(ctx, rect);
        add_text_zone(ctx, (rect, egui::Id::unique(CELL_ZONE), egui::LayerId::background()));
    }
    ctx.data_mut(|d| {
        if let Some(rect) = rect {
            d.insert_temp(egui::Id::unique(CELL_ZONE), rect);
        }
        d.remove_temp::<bool>(egui::Id::unique(CELL_TAPPED)).is_some()
    })
}

/// Where a tap types this frame, in points: the active cell and the text fields no other layer covers. On touch
/// screens the web shell lays its text input over these, so that the tap focuses it natively (as over [`cell_zone`])
/// and reports it with [`tap_text_zone`]. Only the active cell while the keyboard takes typing (kept up after Enter
/// for the next cell; a text field's or a cell edit's publishes no cell zone): the input then follows the cursor.
/// Read at the end of the pass, which knows whether a text field took typing.
pub fn text_zones(ctx: &egui::Context) -> Vec<egui::Rect> {
    let typing = ctx.output(|o| o.ime.is_some());
    shown_text_zones(ctx).into_iter().filter(|(_, id)| !typing || *id == egui::Id::unique(CELL_ZONE)).map(|(rect, _)| rect).collect()
}

/// The text input over [`text_zones`] was tapped at `p` (points): the next frame edits the active cell or focuses the
/// text field there. Returns the zone tapped.
pub fn tap_text_zone(ctx: &egui::Context, p: egui::Pos2) -> Option<egui::Rect> {
    let (rect, id) = shown_text_zones(ctx).into_iter().find(|(rect, _)| rect.contains(p))?;
    if id == egui::Id::unique(CELL_ZONE) {
        tap_cell_zone(ctx);
    } else {
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique(FIELD_TAPPED), id));
        ctx.request_repaint();
    }
    Some(rect)
}

/// Publishes a text field's response as one of the [`text_zones`].
pub(crate) fn text_zone(resp: egui::Response) -> egui::Response {
    if resp.enabled() {
        add_text_zone(&resp.ctx, (resp.interact_rect, resp.id, resp.layer_id));
    }
    resp
}

type TextZone = (egui::Rect, egui::Id, egui::LayerId);

fn add_text_zone(ctx: &egui::Context, zone: TextZone) {
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Vec<TextZone>>(egui::Id::unique(TEXT_ZONES)).push(zone));
}

/// The text zones no window, menu or popup covers, even in part: their layer takes a tap at their centre (so no modal
/// dialog is over them) and no interactable layer above it overlaps them.
fn shown_text_zones(ctx: &egui::Context) -> Vec<(egui::Rect, egui::Id)> {
    let zones: Vec<TextZone> = ctx.data(|d| d.get_temp(egui::Id::unique(TEXT_ZONES))).unwrap_or_default();
    // Back to front. The root layer (the grid, the formula bar) is no area, so isn't listed: every higher order is above it.
    let layers: Vec<egui::LayerId> = ctx.memory(|m| m.layer_ids().filter(|l| m.areas().is_visible(l)).collect());
    let covered = |r: egui::Rect, layer: egui::LayerId| {
        let at = layers.iter().position(|l| *l == layer);
        layers
            .iter()
            .enumerate()
            .filter(|(i, l)| at.map_or(l.order > layer.order, |at| *i > at))
            .filter_map(|(_, l)| egui::AreaState::load(ctx, l.id))
            .any(|a| a.interactable && a.rect().intersects(r))
    };
    zones
        .into_iter()
        .filter(|(rect, _, layer)| {
            let r = rect.shrink(1.0);
            r.is_positive() && ctx.layer_id_at(r.center()) == Some(*layer) && !covered(r, *layer)
        })
        .map(|(rect, id, _)| (rect, id))
        .collect()
}

/// The web shell runs on a touch screen: after Enter or Tab the on-screen keyboard stays up for the next cell. Off
/// elsewhere (a desktop with a touchscreen), where the platform IME must not stay allowed without a text field.
pub fn set_touch_screen(ctx: &egui::Context, on: bool) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique(TOUCH_SCREEN), on));
}

pub(crate) fn touch_screen(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp(egui::Id::unique(TOUCH_SCREEN))).unwrap_or(false)
}

const KEYBOARD_ZONES: &str = "gridcraft.keyboard_zones";
const TEXT_ZONES: &str = "gridcraft.text_zones";
const FIELD_TAPPED: &str = "gridcraft.field_tapped";
const CELL_ZONE: &str = "gridcraft.cell_zone";
const CELL_TAPPED: &str = "gridcraft.cell_tapped";
const TOUCH_SCREEN: &str = "gridcraft.touch_screen";

pub(crate) fn add_keyboard_zone(ctx: &egui::Context, rect: egui::Rect) {
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Vec<egui::Rect>>(egui::Id::unique(KEYBOARD_ZONES)).push(rect));
}

pub fn cell(r: u32, c: u32) -> CellRef {
    CellRef::new(r, c)
}

#[cfg(test)]
mod viewport_command_tests {
    use super::parse_resize_direction;

    #[test]
    fn resize_direction_parser_accepts_all_edges_and_rejects_unknown_values() {
        for name in ["north", "south", "east", "west", "northeast", "northwest", "southeast", "southwest"] {
            assert!(parse_resize_direction(name).is_some(), "{name}");
        }
        assert!(parse_resize_direction("middle").is_none());
    }

    #[test]
    fn window_commands_queue_viewport_commands_without_a_workbook() {
        use egui::ViewportCommand;
        let mut a = crate::SheetApp::new(gridcraft_engine::Session::new(), crate::Services::default());
        for (id, params, expected) in [
            ("ui.window.minimize", serde_json::json!({}), ViewportCommand::Minimized(true)),
            ("ui.window.maximize", serde_json::json!({"on": true}), ViewportCommand::Maximized(true)),
            ("ui.window.close", serde_json::json!({}), ViewportCommand::Close),
            ("ui.window.beginResize", serde_json::json!({"direction": "east"}), ViewportCommand::BeginResize(egui::ResizeDirection::East)),
        ] {
            assert!(a.run(id, params).is_ok(), "{id} should route without a workbook");
            assert!(a.viewport_commands.contains(&expected), "{id} queues {expected:?}");
        }
        assert!(a.run("ui.window.beginResize", serde_json::json!({"direction": "diagonal"})).is_err());
    }
}
