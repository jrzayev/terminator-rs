use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use alacritty_terminal::event::Event;
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Boundary, Column, Direction, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::search::RegexSearch;
use alacritty_terminal::term::{ClipboardType, Term, TermMode};
use alacritty_terminal::vte::ansi::{ClearMode, Handler, NamedColor};
use egui::color_picker::{color_edit_button_srgba, Alpha};
use egui::{pos2, vec2, Align2, Color32, CursorIcon, FontFamily, FontId, Id, Modifiers, Pos2, Rect, RichText, Sense, Stroke};
use regex::Regex;
use winit::event::{ElementState, Ime, WindowEvent};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{Fullscreen, UserAttentionType, Window, WindowLevel};

use crate::config::{
    read_font, write_private, Config, ExitAction, FocusMode, LayoutConfig, LayoutNode, LayoutTab, Orientation, ScrollbarPosition, TabPosition,
    ThemeMode,
};
use crate::keys::{key_to_bytes, Action};
use crate::prefs::{prefs_ui, PrefsResult, PrefsState, PrefsTab};
use crate::render::{draw_grid, Glyphs, RenderParams};
use crate::terminal::{hex_color, soft_reset, SearchState, SpawnOptions, Spawner, TermId, TermSize, Terminal};
use crate::tree::{neighbor, split_rect, Dir, HandleInfo, Node};
use crate::gtk::{self, Theme};
use crate::icons::{self, GroupIcon};
use crate::menu::{self, Entry, Icon};

const BLINK: Duration = Duration::from_millis(600);
const SILENCE: Duration = Duration::from_secs(10);
const RESTART_MIN: Duration = Duration::from_secs(1);
const AUTOSCROLL: Duration = Duration::from_millis(50);
const MAX_URL_ROWS: i32 = 32;
const MAX_FALLBACK_FONTS: usize = 16;
const MAX_FONTLESS_CHARS: usize = 256;
const FONT_LOOKUPS_PER_FRAME: usize = 8;
const SCROLLBAR_W: f32 = 14.0;

/// Pointer-only senses: keyboard focus must never move to these widgets.
const CLICK: Sense = Sense { click: true, drag: false, focusable: false };
const CLICK_DRAG: Sense = Sense { click: true, drag: true, focusable: false };

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Broadcast {
    Off,
    Group,
    All,
}

pub struct Zoom {
    pub id: TermId,
    pub prev_font: Option<f32>,
}

pub struct Tab {
    pub uid: u64,
    pub root: Node,
    pub title: Option<String>,
    pub focused: TermId,
    pub zoom: Option<Zoom>,
}

#[derive(Clone)]
pub enum CloseTarget {
    Window,
    Tab(u64),
}

#[derive(Clone)]
pub enum Dialog {
    RenameWindow { text: String, focus: bool },
    LayoutLauncher { selected: Option<String> },
    Help,
    ConfirmClose { target: CloseTarget },
    CustomColors { id: TermId, bg: Color32, fg: Color32 },
    Preferences(Box<PrefsState>),
}

enum Edit {
    Title { id: TermId, text: String, old: String, focus: bool },
    Group { id: TermId, text: String, focus: bool },
    Tab { uid: u64, text: String, old: String, focus: bool },
}

pub struct Detached {
    pub tab: Tab,
    pub terminals: Vec<Terminal>,
}

pub enum AppRequest {
    NewWindow { layout: Option<String>, cwd: Option<PathBuf> },
    SaveConfig(Box<Config>),
    Detach(Box<Detached>),
}

#[derive(Clone)]
struct DragTerm(TermId);

#[derive(Clone)]
enum Cmd {
    FocusAction(TermId, Action),
    Focus(TermId),
    Split(TermId, Orientation),
    Close(TermId),
    SetGroup(TermId, Option<String>),
    Broadcast(Broadcast),
    MoveTerm { src: TermId, target: TermId, zone: Dir },
    SetProfile(TermId, String),
    LaunchLayout(String),
    SelectTab(usize),
    CloseTab(usize),
    MoveTabTo(usize, usize),
    Dialog(Dialog),
    RunCustom(TermId, String),
    SaveScrollback(TermId),
    OpenUrl(String),
    CopyText(String),
    PastePrimary(TermId),
    ToggleScrollbar(TermId),
    ToggleWatchActivity(TermId),
    ToggleWatchSilence(TermId),
    Equalize,
    ReadOnly(TermId),
    Relaunch(TermId),
    SetColors(TermId, Option<(Color32, Color32)>),
    RemoveGroup(String),
    RemoveAllGroups,
    CloseGroup(String),
    ToggleSplitToGroup,
    ToggleAutoclean,
    InsertName(TermId),
    EditTitle(TermId),
    NewGroup(TermId),
    EditTab(usize),
}

#[derive(Default)]
struct MouseState {
    selecting: Option<TermId>,
    entered: Option<TermId>,
    last_click: Option<(Instant, TermId, Point)>,
    clicks: u8,
    report: Vec<(TermId, u8)>,
    last_cell: Option<(TermId, usize, usize)>,
    next_scroll: Option<Instant>,
}

/// Clipboard access, one for all windows of the process. GNOME gives the clipboard to only one connection.
pub struct Clip {
    cb: Option<arboard::Clipboard>,
    #[cfg(all(unix, not(target_os = "macos")))]
    wayland: Option<smithay_clipboard::Clipboard>,
    primary: String,
}

impl Clip {
    pub fn new(window: &Window) -> Self {
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            use winit::raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
            if let Ok(RawDisplayHandle::Wayland(d)) = window.display_handle().map(|h| h.as_raw()) {
                // SAFETY: the Wayland display outlives its windows
                let wayland = Some(unsafe { smithay_clipboard::Clipboard::new(d.display.as_ptr()) });
                return Self { cb: None, wayland, primary: String::new() };
            }
        }
        #[cfg(not(all(unix, not(target_os = "macos"))))]
        let _ = window;
        let cb = match arboard::Clipboard::new() {
            Ok(c) => Some(c),
            Err(e) => {
                log::warn!("clipboard unavailable: {e}");
                None
            }
        };
        Self {
            cb,
            #[cfg(all(unix, not(target_os = "macos")))]
            wayland: None,
            primary: String::new(),
        }
    }

    fn set(&mut self, s: String) {
        #[cfg(all(unix, not(target_os = "macos")))]
        if let Some(c) = &self.wayland {
            return c.store(s);
        }
        if let Some(cb) = &mut self.cb {
            if let Err(e) = cb.set_text(s) {
                log::warn!("clipboard set failed: {e}");
            }
        }
    }

    fn get(&mut self) -> String {
        #[cfg(all(unix, not(target_os = "macos")))]
        if let Some(c) = &self.wayland {
            return c.load().inspect_err(|e| log::debug!("clipboard get failed: {e}")).unwrap_or_default();
        }
        let Some(cb) = &mut self.cb else { return String::new() };
        cb.get_text().inspect_err(|e| log::debug!("clipboard get failed: {e}")).unwrap_or_default()
    }

    fn set_primary(&mut self, s: String) {
        #[cfg(all(unix, not(target_os = "macos")))]
        if let Some(c) = &self.wayland {
            c.store_primary(s.clone());
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        if let Some(cb) = &mut self.cb {
            use arboard::{LinuxClipboardKind, SetExtLinux};
            let _ = cb.set().clipboard(LinuxClipboardKind::Primary).text(s.clone());
        }
        self.primary = s;
    }

    fn get_primary(&mut self) -> String {
        #[cfg(all(unix, not(target_os = "macos")))]
        if let Some(Ok(t)) = self.wayland.as_ref().map(|c| c.load_primary()) {
            return t;
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        if let Some(cb) = &mut self.cb {
            use arboard::{GetExtLinux, LinuxClipboardKind};
            if let Ok(t) = cb.get().clipboard(LinuxClipboardKind::Primary).text() {
                return t;
            }
        }
        self.primary.clone()
    }
}

fn url_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"(?:(?:https?|ftp|file)://|www\.|mailto:)[^\s<>"'`{}|\\^]+"#).expect("valid url regex")
    })
}

pub struct TermWindow {
    pub window: Arc<Window>,
    ctx: egui::Context,
    state: egui_winit::State,
    painter: egui_wgpu::winit::Painter,
    frame_lost: Arc<AtomicBool>,
    spawner: Spawner,
    pub tabs: Vec<Tab>,
    pub active: usize,
    pub terminals: HashMap<TermId, Terminal>,
    broadcast: Broadcast,
    title_override: Option<String>,
    last_title: String,
    mods: ModifiersState,
    dialog: Option<Dialog>,
    leaf_rects: Vec<(TermId, Rect)>,
    grab_rects: Vec<Rect>,
    option_meta: bool,
    central: Rect,
    cursor_on: bool,
    last_blink: Instant,
    focused_window: bool,
    mouse: MouseState,
    clip: Rc<RefCell<Clip>>,
    cmds: Vec<Cmd>,
    pub requests: Vec<AppRequest>,
    pub should_close: bool,
    next_repaint: Option<Instant>,
    status: Option<(String, Instant)>,
    custom_fonts: HashSet<String>,
    glyphs: HashMap<FontFamily, Glyphs>,
    fallback: Fallback,
    theme: Theme,
    theme_mode: ThemeMode,
    win_flags: (bool, bool),
    sys_fonts: gtk::SystemFonts,
    ui_px: f32,
    font_sig: String,
    prev_bases: HashMap<String, f32>,
    editing: Option<Edit>,
    split_to_group: bool,
    autoclean: bool,
    pointer_hidden: bool,
    edit_drawn: bool,
    menu_open: bool,
    menu_shown: bool,
    menu_url: Option<String>,
    known_groups: BTreeSet<String>,
    preedit: Option<String>,
    ime_area: Option<(i32, i32, u32, u32)>,
    start_minimized: bool,
    /// Textures of the first pass, which is never painted.
    textures: egui::TexturesDelta,
}

/// System fonts added for characters that the configured fonts lack.
#[derive(Default)]
struct Fallback {
    faces: Vec<gtk::FontFace>,
    missing: Vec<char>,
    fontless: HashSet<char>,
}

const GREEK: [&str; 24] = [
    "Alpha", "Beta", "Gamma", "Delta", "Epsilon", "Zeta", "Eta", "Theta", "Iota", "Kappa", "Lambda", "Mu", "Nu", "Xi",
    "Omicron", "Pi", "Rho", "Sigma", "Tau", "Upsilon", "Phi", "Chi", "Psi", "Omega",
];

impl TermWindow {
    pub fn new(window: Arc<Window>, cfg: &Config, spawner: Spawner, title: Option<String>, clip: Rc<RefCell<Clip>>) -> anyhow::Result<TermWindow> {
        // an outdated surface (resize, suspend) is configured again and the frame painted once more
        let frame_lost = Arc::new(AtomicBool::new(false));
        let lost = frame_lost.clone();
        let gpu = egui_wgpu::WgpuConfiguration {
            desired_maximum_frame_latency: Some(1),
            on_surface_error: Arc::new(move |e| match e {
                wgpu::SurfaceError::Outdated => {
                    lost.store(true, Ordering::Relaxed);
                    egui_wgpu::SurfaceErrorAction::RecreateSurface
                }
                _ => {
                    log::warn!("frame dropped: {e}");
                    egui_wgpu::SurfaceErrorAction::SkipFrame
                }
            }),
            ..Default::default()
        };
        let mut painter = egui_wgpu::winit::Painter::new(gpu, 1, None, true, false);
        pollster::block_on(painter.set_window(egui::ViewportId::ROOT, Some(window.clone())))?;
        let ctx = egui::Context::default();
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let mut state = egui_winit::State::new(
            ctx.clone(),
            egui::ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            None,
            painter.max_texture_side(),
        );
        // egui-winit only reports a paste if its own text is not empty
        state.set_clipboard_text(" ".into());
        window.set_ime_allowed(true);
        let theme = gtk::theme_for(cfg.global.theme);
        let sys_fonts = gtk::detect_fonts();
        let ui_px = sys_fonts.ui.as_ref().map(|f| f.px).unwrap_or(14.0);
        let mut w = TermWindow {
            window,
            ctx,
            state,
            painter,
            frame_lost,
            spawner,
            tabs: Vec::new(),
            active: 0,
            terminals: HashMap::new(),
            broadcast: Broadcast::Off,
            title_override: title,
            last_title: String::new(),
            mods: ModifiersState::empty(),
            dialog: None,
            leaf_rects: Vec::new(),
            grab_rects: Vec::new(),
            option_meta: false,
            central: Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0)),
            cursor_on: true,
            last_blink: Instant::now(),
            focused_window: true,
            mouse: MouseState::default(),
            clip,
            cmds: Vec::new(),
            requests: Vec::new(),
            should_close: false,
            next_repaint: None,
            status: None,
            custom_fonts: HashSet::new(),
            glyphs: HashMap::new(),
            fallback: Fallback::default(),
            theme,
            theme_mode: cfg.global.theme,
            win_flags: (cfg.global.borderless, cfg.global.always_on_top),
            sys_fonts,
            ui_px,
            font_sig: String::new(),
            prev_bases: HashMap::new(),
            editing: None,
            split_to_group: false,
            autoclean: true,
            pointer_hidden: false,
            edit_drawn: false,
            menu_open: false,
            menu_shown: false,
            menu_url: None,
            known_groups: BTreeSet::new(),
            preedit: None,
            ime_area: None,
            start_minimized: false,
            textures: egui::TexturesDelta::default(),
        };
        w.setup_fonts(cfg);
        gtk::apply_style(&w.ctx, &w.theme, w.ui_px);
        #[cfg(target_os = "macos")]
        w.window.set_transparent(see_through(cfg));
        w.prev_bases = cfg.profiles.iter().map(|(n, p)| (n.clone(), w.base_font_size(p))).collect();
        // load the fonts and the window size, so terminals start with their final grid
        let raw = w.state.take_egui_input(&w.window);
        w.textures = w.ctx.run(raw, |_| {}).textures_delta;
        Ok(w)
    }

    fn setup_fonts(&mut self, cfg: &Config) {
        let sig = format!(
            "{}|{:?}|{:?}",
            self.fallback.faces.len(),
            cfg.global.fallback_fonts,
            cfg.profiles.iter().map(|(n, p)| format!("{n}={}", p.font)).collect::<Vec<_>>()
        );
        if sig == self.font_sig {
            return;
        }
        self.font_sig = sig;
        let mut fonts = egui::FontDefinitions::default();
        let builtin_mono = fonts.families.get(&FontFamily::Monospace).cloned().unwrap_or_default();
        let mut fallback_keys = Vec::new();
        for (i, path) in cfg.global.fallback_fonts.iter().enumerate() {
            match read_font(path.as_ref(), 0) {
                Ok(bytes) => {
                    let key = format!("fallback{i}");
                    fonts.font_data.insert(key.clone(), egui::FontData::from_owned(bytes));
                    fallback_keys.push(key);
                }
                Err(e) => log::warn!("failed to load fallback font {path}: {e}"),
            }
        }
        for (i, face) in self.fallback.faces.iter().enumerate() {
            if let Ok(data) = face_data(face) {
                fonts.font_data.insert(format!("system{i}"), data);
                fallback_keys.push(format!("system{i}"));
            }
        }
        self.glyphs.clear();
        self.fallback.missing.clear();
        for fam in [FontFamily::Monospace, FontFamily::Proportional] {
            if let Some(list) = fonts.families.get_mut(&fam) {
                list.extend(fallback_keys.iter().cloned());
            }
        }
        let mut builtin = builtin_mono;
        builtin.extend(fallback_keys.iter().cloned());
        fonts.families.insert(FontFamily::Name("builtin-mono".into()), builtin);
        if let Some(f) = &self.sys_fonts.ui {
            match face_data(&f.face) {
                Ok(data) => {
                    fonts.font_data.insert("sys-ui".into(), data);
                    if let Some(list) = fonts.families.get_mut(&FontFamily::Proportional) {
                        list.insert(0, "sys-ui".into());
                    }
                }
                Err(e) => log::warn!("failed to load system UI font: {e}"),
            }
        }
        let mut bold = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
        if let Some(face) = &self.sys_fonts.ui_bold {
            if let Ok(data) = face_data(face) {
                fonts.font_data.insert("sys-ui-bold".into(), data);
                bold.insert(0, "sys-ui-bold".into());
            }
        }
        fonts.families.insert(FontFamily::Name("bold".into()), bold);
        if let Some(f) = &self.sys_fonts.mono {
            match face_data(&f.face) {
                Ok(data) => {
                    fonts.font_data.insert("sys-mono".into(), data);
                    if let Some(list) = fonts.families.get_mut(&FontFamily::Monospace) {
                        list.insert(0, "sys-mono".into());
                    }
                }
                Err(e) => log::warn!("failed to load system monospace font: {e}"),
            }
        }
        let mono = fonts.families.get(&FontFamily::Monospace).cloned().unwrap_or_default();
        self.custom_fonts.clear();
        for (name, prof) in &cfg.profiles {
            if prof.font.is_empty() {
                continue;
            }
            match read_font(prof.font.as_ref(), 0) {
                Ok(bytes) => {
                    let key = format!("profile:{name}");
                    fonts.font_data.insert(key.clone(), egui::FontData::from_owned(bytes));
                    let mut list = vec![key.clone()];
                    list.extend(mono.iter().cloned());
                    fonts.families.insert(FontFamily::Name(key.clone().into()), list);
                    self.custom_fonts.insert(name.clone());
                }
                Err(e) => log::warn!("failed to load font {} for profile {name}: {e}", prof.font),
            }
        }
        self.ctx.set_fonts(fonts);
    }

    /// Look for system fonts with the characters that the current fonts lack.
    fn find_fonts(&mut self, cfg: &Config) {
        let ui = FontId::proportional(13.0);
        let titles = self.terminals.values().map(|t| t.display_title()).chain(self.tabs.iter().filter_map(|t| t.title.clone()));
        let glyphs = self.glyphs.entry(FontFamily::Proportional).or_default();
        titles.for_each(|t| t.chars().for_each(|c| glyphs.check(&self.ctx, &ui, c)));
        let fb = &mut self.fallback;
        fb.missing.extend(self.glyphs.values_mut().flat_map(|g| g.missing.drain(..)).filter(|c| !fb.fontless.contains(c)));
        let known = fb.faces.len();
        for _ in 0..FONT_LOOKUPS_PER_FRAME {
            if fb.faces.len() == MAX_FALLBACK_FONTS || fb.fontless.len() == MAX_FONTLESS_CHARS {
                fb.missing.clear();
            }
            let Some(c) = fb.missing.pop() else { break };
            let Some(face) = gtk::font_with(c).filter(|f| !fb.faces.contains(f)) else {
                fb.fontless.insert(c);
                continue;
            };
            log::info!("font {} added for {c:?}", face.path.display());
            if let Ok(data) = face_data(&face) {
                if let Ok(font) = ab_glyph::FontRef::try_from_slice_and_index(&data.font, data.index) {
                    fb.missing.retain(|c| !gtk::has_outline(&font, *c));
                }
            }
            fb.faces.push(face);
        }
        if fb.faces.len() > known || !fb.missing.is_empty() {
            self.setup_fonts(cfg);
            self.window.request_redraw();
        }
    }

    fn font_for(&self, cfg: &Config, profile: &str, size: f32) -> FontId {
        let p = cfg.profile(profile);
        if p.system_font() {
            FontId::monospace(size)
        } else if self.custom_fonts.contains(profile) {
            FontId::new(size, FontFamily::Name(format!("profile:{profile}").into()))
        } else {
            FontId::new(size, FontFamily::Name("builtin-mono".into()))
        }
    }

    fn base_font_size(&self, p: &crate::config::Profile) -> f32 {
        if p.system_font() {
            self.sys_fonts.mono.as_ref().map(|f| f.px).unwrap_or(p.font_size)
        } else {
            p.font_size
        }
    }

    fn bold_font(&self, size: f32) -> FontId {
        FontId::new(size, FontFamily::Name("bold".into()))
    }

    fn dialog_frame(&self) -> egui::Frame {
        egui::Frame::window(&self.ctx.style()).fill(self.theme.bg)
    }

    pub fn minimize_on_start(&mut self) {
        self.start_minimized = true;
    }

    fn set_theme(&mut self, theme: Theme) {
        if theme.dark != self.theme.dark || theme.selected != self.theme.selected {
            self.theme = theme;
            gtk::apply_style(&self.ctx, &self.theme, self.ui_px);
            self.window.request_redraw();
        }
    }

    pub fn apply_config(&mut self, cfg: &Config) {
        if cfg.global.theme != self.theme_mode {
            self.theme_mode = cfg.global.theme;
            self.set_theme(gtk::theme_for(cfg.global.theme));
        }
        if let Some(Dialog::Preferences(st)) = &mut self.dialog {
            st.sync(cfg);
        }
        self.setup_fonts(cfg);
        let bases: HashMap<String, f32> = cfg.profiles.iter().map(|(n, p)| (n.clone(), self.base_font_size(p))).collect();
        for t in self.terminals.values_mut() {
            let name = if cfg.profiles.contains_key(&t.profile) { t.profile.clone() } else { "default".to_string() };
            let zoomed = self.prev_bases.get(&t.profile).is_some_and(|b| (t.font_size - b).abs() > 0.01);
            let size = t.font_size;
            t.apply_profile(&name, cfg.profile(&name));
            t.font_size = if zoomed { size } else { bases.get(&name).copied().unwrap_or(size) };
        }
        self.prev_bases = bases;
        let flags = (cfg.global.borderless, cfg.global.always_on_top);
        if flags.0 != self.win_flags.0 {
            self.window.set_decorations(!flags.0);
        }
        if flags.1 != self.win_flags.1 {
            self.window.set_window_level(if flags.1 { WindowLevel::AlwaysOnTop } else { WindowLevel::Normal });
        }
        self.win_flags = flags;
        #[cfg(target_os = "macos")]
        self.window.set_transparent(see_through(cfg));
        self.window.request_redraw();
    }

    pub fn adopt(&mut self, d: Detached) {
        for t in d.terminals {
            self.known_groups.extend(t.group.clone());
            self.terminals.insert(t.id, t);
        }
        let focus = d.tab.focused;
        self.tabs.push(d.tab);
        self.active = self.tabs.len() - 1;
        self.set_focus(focus);
    }

    fn detach_tab(&mut self, idx: usize) {
        if self.tabs.len() < 2 || idx >= self.tabs.len() {
            return;
        }
        let tab = self.tabs.remove(idx);
        let terminals: Vec<Terminal> = tab.root.leaves().iter().filter_map(|id| self.terminals.remove(id)).collect();
        if self.active >= self.tabs.len() || idx < self.active {
            self.active = self.active.saturating_sub(1).min(self.tabs.len() - 1);
        }
        self.requests.push(AppRequest::Detach(Box::new(Detached { tab, terminals })));
    }

    fn live_groups(&self) -> BTreeSet<String> {
        self.terminals.values().filter_map(|t| t.group.clone()).collect()
    }

    /// Groups in use; without autoclean, emptied groups stay listed.
    fn groups(&self) -> Vec<String> {
        let mut g = self.live_groups();
        if !self.autoclean {
            g.extend(self.known_groups.iter().cloned());
        }
        g.into_iter().collect()
    }

    fn hoover_groups(&mut self) {
        if self.autoclean {
            let live = self.live_groups();
            self.known_groups.retain(|g| live.contains(g));
        }
    }

    fn random_group(&self) -> String {
        let used = self.groups();
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos() as usize).unwrap_or(0);
        let free: Vec<&str> = GREEK.iter().copied().filter(|g| !used.iter().any(|u| u == g)).collect();
        if !free.is_empty() {
            return free[seed % free.len()].to_string();
        }
        let a = GREEK[seed % 24];
        let b = GREEK[(seed / 24) % 24];
        format!("{a}{b}")
    }

    /// First "Tab N" name that no terminal outside `leaves` uses, counting from the active tab.
    fn tab_group_name(&self, leaves: &[TermId]) -> String {
        let others: HashSet<&str> = self.terminals.values().filter(|t| !leaves.contains(&t.id)).filter_map(|t| t.group.as_deref()).collect();
        (self.active + 1..).map(|n| format!("Tab {n}")).find(|n| !others.contains(n.as_str())).unwrap_or_default()
    }

    fn start_group_edit(&mut self, id: TermId) {
        let text = self.terminals.get(&id).and_then(|t| t.group.clone()).unwrap_or_else(|| self.random_group());
        self.editing = Some(Edit::Group { id, text, focus: true });
    }

    fn is_zoomed(&self) -> bool {
        self.tabs.get(self.active).is_some_and(|t| t.zoom.is_some())
    }

    // ---------- terminal management ----------

    /// Area for the panes once the window has `tabs` tabs.
    fn pane_area(&self, cfg: &Config, tabs: usize) -> Rect {
        let mut area = self.ctx.screen_rect();
        if tabs_shown(cfg, tabs) {
            match cfg.global.tab_position {
                TabPosition::Bottom => area.max.y -= self.tab_bar_height(),
                _ => area.min.y += self.tab_bar_height(),
            }
        }
        area
    }

    /// Grid and cell size in pixels of a new terminal drawn in `area`.
    fn grid_for(&self, cfg: &Config, opts: &SpawnOptions, area: Rect) -> (TermSize, (u16, u16)) {
        let size = self.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return (TermSize { cols: 80, rows: 24 }, (8, 16));
        }
        let prof = cfg.profile(&opts.profile);
        let mut font = self.font_for(cfg, &opts.profile, self.base_font_size(prof));
        // fonts of a changed config are loaded with the next frame
        if !self.ctx.fonts(|f| f.families().contains(&font.family)) {
            font.family = FontFamily::Monospace;
        }
        let ppp = self.ctx.pixels_per_point();
        let mut body = area;
        if prof.show_titlebar || opts.group.is_some() {
            body.min.y += self.title_height(cfg);
        }
        let cell = self.ctx.fonts(|f| crate::render::cell_metrics(f, &font, ppp, prof.line_height));
        let (vte, _) = split_scrollbar(body, prof.scrollbar_position);
        (fit_grid(inner_grid(vte, prof.padding, ppp), cell), cell_px(cell, ppp))
    }

    pub fn spawn(&mut self, cfg: &Config, mut opts: SpawnOptions, area: Rect) -> Option<TermId> {
        if !cfg.profiles.contains_key(&opts.profile) {
            opts.profile = "default".into();
        }
        let (size, cell_px) = self.grid_for(cfg, &opts, area);
        match Terminal::spawn(opts.clone(), cfg.profile(&opts.profile), &self.spawner, size, cell_px) {
            Ok(mut t) => {
                let id = t.id;
                t.font_size = self.base_font_size(cfg.profile(&opts.profile));
                self.known_groups.extend(t.group.clone());
                self.terminals.insert(id, t);
                Some(id)
            }
            Err(e) => {
                log::error!("failed to spawn terminal: {e}");
                self.set_status(format!("Failed to spawn terminal: {e}"));
                None
            }
        }
    }

    pub fn open_tab(&mut self, cfg: &Config, opts: SpawnOptions) -> Option<TermId> {
        let id = self.spawn(cfg, opts, self.pane_area(cfg, self.tabs.len() + 1))?;
        self.tabs.push(Tab { uid: crate::terminal::next_id(), root: Node::Leaf(id), title: None, focused: id, zoom: None });
        self.active = self.tabs.len() - 1;
        Some(id)
    }

    pub fn open_layout(&mut self, cfg: &Config, layout: &LayoutConfig, cwd: Option<PathBuf>, default_profile: &str) {
        let area = self.pane_area(cfg, layout.tabs.len());
        for lt in &layout.tabs {
            if let Some(root) = self.build_node(cfg, &lt.root, cwd.as_ref(), default_profile, area) {
                let focused = root.first_leaf();
                self.tabs.push(Tab { uid: crate::terminal::next_id(), root, title: lt.title.clone(), focused, zoom: None });
            }
        }
        if !self.tabs.is_empty() {
            self.active = 0;
        }
    }

    fn build_node(&mut self, cfg: &Config, node: &LayoutNode, cwd: Option<&PathBuf>, default_profile: &str, area: Rect) -> Option<Node> {
        match node {
            LayoutNode::Split { split, ratio, first, second } => {
                let (ra, _, rb) = split_rect(area, *split, *ratio, cfg.global.handle_size.round());
                let a = self.build_node(cfg, first, cwd, default_profile, ra);
                let b = self.build_node(cfg, second, cwd, default_profile, rb);
                match (a, b) {
                    (Some(a), Some(b)) => Some(Node::Split { orient: *split, ratio: ratio.clamp(0.05, 0.95), first: Box::new(a), second: Box::new(b) }),
                    (a, b) => a.or(b),
                }
            }
            LayoutNode::Terminal { command, directory, profile, title, group } => {
                let dir = directory.as_ref().map(|d| expand_home(d)).or_else(|| cwd.cloned());
                let opts = SpawnOptions {
                    command: command.clone(),
                    cwd: dir,
                    profile: profile.as_deref().filter(|p| *p != "default").unwrap_or(default_profile).into(),
                    title: title.clone(),
                    group: group.clone(),
                };
                self.spawn(cfg, opts, area).map(Node::Leaf)
            }
        }
    }

    fn tab_of(&self, id: TermId) -> Option<usize> {
        self.tabs.iter().position(|t| t.root.contains(id))
    }

    pub fn focused(&self) -> Option<TermId> {
        self.tabs.get(self.active).map(|t| t.focused)
    }

    fn all_terms(&self) -> Vec<TermId> {
        self.tabs.iter().flat_map(|t| t.root.leaves()).collect()
    }

    fn report_focus(&self, id: TermId, on: bool) {
        if !self.focused_window {
            return;
        }
        if let Some(t) = self.terminals.get(&id) {
            if t.term.lock().mode().contains(TermMode::FOCUS_IN_OUT) {
                t.write(if on { &b"\x1b[I"[..] } else { &b"\x1b[O"[..] });
            }
        }
    }

    /// Send focus-in to the newly focused terminal after a close changed it.
    fn refocus(&self, before: Option<TermId>) {
        if let Some(a) = self.focused().filter(|a| Some(*a) != before) {
            self.report_focus(a, true);
        }
    }

    fn set_focus(&mut self, id: TermId) {
        let Some(ti) = self.tab_of(id) else { return };
        let prev = self.focused();
        self.active = ti;
        self.tabs[ti].focused = id;
        if prev != Some(id) {
            if let Some(p) = prev {
                self.report_focus(p, false);
            }
            self.report_focus(id, true);
        }
        if let Some(t) = self.terminals.get_mut(&id) {
            t.activity = false;
        }
        self.cursor_on = true;
        self.last_blink = Instant::now();
    }

    fn close_terminal(&mut self, id: TermId) {
        let Some(ti) = self.tab_of(id) else {
            self.terminals.remove(&id);
            return;
        };
        let before = self.focused();
        let tab = &mut self.tabs[ti];
        let sibling = tab.root.sibling_leaf(id);
        let root = std::mem::replace(&mut tab.root, Node::Leaf(0));
        match root.remove(id) {
            Some(r) => {
                tab.root = r;
                if tab.zoom.as_ref().is_some_and(|z| z.id == id) {
                    tab.zoom = None;
                }
                if tab.focused == id {
                    tab.focused = sibling.filter(|s| tab.root.contains(*s)).unwrap_or_else(|| tab.root.first_leaf());
                }
            }
            None => {
                self.tabs.remove(ti);
                if self.active >= self.tabs.len() && !self.tabs.is_empty() {
                    self.active = self.tabs.len() - 1;
                } else if ti < self.active {
                    self.active -= 1;
                }
            }
        }
        self.terminals.remove(&id);
        if self.tabs.is_empty() {
            self.should_close = true;
        }
        self.refocus(before);
        self.window.request_redraw();
    }

    fn close_tab(&mut self, idx: usize) {
        if idx >= self.tabs.len() {
            return;
        }
        let before = self.focused();
        let tab = self.tabs.remove(idx);
        for id in tab.root.leaves() {
            self.terminals.remove(&id);
        }
        if self.tabs.is_empty() {
            self.should_close = true;
        } else if self.active >= self.tabs.len() || idx < self.active {
            self.active = self.active.saturating_sub(1).min(self.tabs.len() - 1);
        }
        self.refocus(before);
    }

    fn unzoom(&mut self, ti: usize) {
        if let Some(z) = self.tabs.get_mut(ti).and_then(|t| t.zoom.take()) {
            if let (Some(f), Some(t)) = (z.prev_font, self.terminals.get_mut(&z.id)) {
                t.font_size = f;
            }
        }
    }

    fn split(&mut self, cfg: &Config, target: TermId, orient: Orientation) {
        let (cwd, profile) = match self.terminals.get(&target) {
            Some(t) => (t.cwd(), t.profile.clone()),
            None => return,
        };
        let Some(ti) = self.tab_of(target) else { return };
        let group = if self.split_to_group { self.terminals.get(&target).and_then(|t| t.group.clone()) } else { None };
        let area = self.leaf_rects.iter().find(|(l, _)| *l == target).map_or(self.central, |(_, r)| *r);
        let (_, _, area) = split_rect(area, orient, 0.5, cfg.global.handle_size.round());
        let Some(new) = self.spawn(cfg, SpawnOptions { cwd, profile, group, ..Default::default() }, area) else { return };
        self.unzoom(ti);
        self.tabs[ti].root.split(target, orient, new, false);
        self.set_focus(new);
    }

    fn input_targets(&self) -> Vec<TermId> {
        let Some(f) = self.focused() else { return vec![] };
        match self.broadcast {
            Broadcast::Off => vec![f],
            Broadcast::All => self.all_terms(),
            Broadcast::Group => match self.terminals.get(&f).and_then(|t| t.group.clone()) {
                Some(g) => self.all_terms().into_iter().filter(|id| self.terminals.get(id).and_then(|t| t.group.as_ref()) == Some(&g)).collect(),
                None => vec![f],
            },
        }
    }

    fn send_input(&mut self, cfg: &Config, encode: impl Fn(&Terminal) -> Option<Vec<u8>>) {
        for id in self.input_targets() {
            if let Some(t) = self.terminals.get(&id) {
                if t.read_only {
                    continue;
                }
                let Some(bytes) = encode(t) else { continue };
                if cfg.profile(&t.profile).scroll_on_keystroke {
                    let mut term = t.term.lock();
                    term.scroll_display(Scroll::Bottom);
                    term.selection = None;
                }
                t.write(bytes);
            }
        }
        self.cursor_on = true;
        self.last_blink = Instant::now();
    }

    fn paste_into(&mut self, cfg: &Config, targets: Vec<TermId>, text: &str) {
        if text.is_empty() {
            return;
        }
        for id in targets {
            if let Some(t) = self.terminals.get(&id) {
                if t.read_only {
                    continue;
                }
                let bracketed = t.term.lock().mode().contains(TermMode::BRACKETED_PASTE);
                let bytes = if bracketed {
                    let clean = text.replace(['\x1b', '\x03'], "");
                    format!("\x1b[200~{clean}\x1b[201~").into_bytes()
                } else {
                    text.replace("\r\n", "\r").replace('\n', "\r").into_bytes()
                };
                if cfg.profile(&t.profile).scroll_on_keystroke {
                    t.term.lock().scroll_display(Scroll::Bottom);
                }
                t.write(bytes);
            }
        }
    }

    pub fn set_status(&mut self, s: String) {
        self.status = Some((s, Instant::now()));
    }

    fn notify(&mut self, msg: String) {
        log::info!("{msg}");
        if !self.focused_window {
            self.window.request_user_attention(Some(UserAttentionType::Informational));
        }
        self.set_status(msg);
    }

    // ---------- actions ----------

    fn perform(&mut self, cfg: &Config, action: Action) {
        let focused = self.focused();
        let scroll = |w: &mut Self, s: Scroll| {
            if let Some(t) = focused.and_then(|f| w.terminals.get(&f)) {
                t.term.lock().scroll_display(s);
            }
        };
        match action {
            Action::ZoomIn | Action::ZoomOut | Action::ZoomNormal => {
                if let Some(f) = focused {
                    let base = self.terminals.get(&f).map(|t| self.base_font_size(cfg.profile(&t.profile))).unwrap_or(13.0);
                    if let Some(t) = self.terminals.get_mut(&f) {
                        t.font_size = zoom_font(t.font_size, action, base);
                    }
                }
            }
            Action::ZoomInAll | Action::ZoomOutAll | Action::ZoomNormalAll => {
                let single = match action {
                    Action::ZoomInAll => Action::ZoomIn,
                    Action::ZoomOutAll => Action::ZoomOut,
                    _ => Action::ZoomNormal,
                };
                let bases: HashMap<TermId, f32> = self.terminals.iter().map(|(id, t)| (*id, self.base_font_size(cfg.profile(&t.profile)))).collect();
                for (id, t) in self.terminals.iter_mut() {
                    t.font_size = zoom_font(t.font_size, single, bases.get(id).copied().unwrap_or(13.0));
                }
            }
            Action::NewTab => {
                let (cwd, profile) = focused
                    .and_then(|f| self.terminals.get(&f))
                    .map(|t| (t.cwd(), t.profile.clone()))
                    .unwrap_or((None, "default".into()));
                if let Some(id) = self.open_tab(cfg, SpawnOptions { cwd, profile, ..Default::default() }) {
                    self.set_focus(id);
                }
            }
            Action::CycleNext | Action::GoNext | Action::CyclePrev | Action::GoPrev => {
                if let (Some(f), Some(tab)) = (focused, self.tabs.get(self.active)) {
                    let leaves = tab.root.leaves();
                    if let Some(pos) = leaves.iter().position(|l| *l == f) {
                        let n = leaves.len();
                        let next = if matches!(action, Action::CycleNext | Action::GoNext) { (pos + 1) % n } else { (pos + n - 1) % n };
                        let id = leaves[next];
                        self.unzoom(self.active);
                        self.set_focus(id);
                    }
                }
            }
            Action::GoUp | Action::GoDown | Action::GoLeft | Action::GoRight => {
                let dir = match action {
                    Action::GoUp => Dir::Up,
                    Action::GoDown => Dir::Down,
                    Action::GoLeft => Dir::Left,
                    _ => Dir::Right,
                };
                if let Some(f) = focused {
                    if let Some(n) = neighbor(&self.leaf_rects, f, dir) {
                        self.set_focus(n);
                    }
                }
            }
            Action::RotateCw | Action::RotateCcw => {
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    tab.root.rotate(action == Action::RotateCw);
                }
            }
            Action::SplitHoriz | Action::SplitVert | Action::SplitAuto => {
                if let Some(f) = focused {
                    let orient = match action {
                        Action::SplitHoriz => Orientation::Horizontal,
                        Action::SplitVert => Orientation::Vertical,
                        _ => {
                            let r = self.leaf_rects.iter().find(|(l, _)| *l == f).map(|(_, r)| *r);
                            match r {
                                Some(r) if r.height() > r.width() => Orientation::Horizontal,
                                _ => Orientation::Vertical,
                            }
                        }
                    };
                    self.split(cfg, f, orient);
                }
            }
            Action::CloseTerm => {
                if let Some(f) = focused {
                    self.close_terminal(f);
                }
            }
            Action::Copy => {
                let text = focused.and_then(|f| self.terminals.get(&f)).and_then(|t| t.term.lock().selection_to_string());
                if let Some(s) = text.filter(|s| !s.is_empty()) {
                    self.clip.borrow_mut().set(s);
                }
            }
            Action::Paste => {
                let text = self.clip.borrow_mut().get();
                let targets = self.input_targets();
                self.paste_into(cfg, targets, &text);
            }
            Action::PasteSelection => {
                let text = self.clip.borrow_mut().get_primary();
                let targets = self.input_targets();
                self.paste_into(cfg, targets, &text);
            }
            Action::ToggleScrollbar => {
                if let Some(t) = focused.and_then(|f| self.terminals.get_mut(&f)) {
                    t.scrollbar = !t.scrollbar;
                }
            }
            Action::Search => {
                if let Some(t) = focused.and_then(|f| self.terminals.get_mut(&f)) {
                    let st = t.search.get_or_insert_with(|| SearchState { wrap: true, case_sensitive: cfg.global.case_sensitive, ..Default::default() });
                    st.focus_request = true;
                }
            }
            Action::PageUp => scroll(self, Scroll::PageUp),
            Action::PageDown => scroll(self, Scroll::PageDown),
            Action::PageUpHalf | Action::PageDownHalf => {
                let rows = focused.and_then(|f| self.terminals.get(&f)).map_or(24, |t| t.size.rows) as i32;
                let d = if action == Action::PageUpHalf { rows / 2 } else { -(rows / 2) };
                scroll(self, Scroll::Delta(d));
            }
            Action::LineUp => scroll(self, Scroll::Delta(1)),
            Action::LineDown => scroll(self, Scroll::Delta(-1)),
            Action::CloseWindow => self.request_close(cfg),
            Action::ResizeUp | Action::ResizeDown | Action::ResizeLeft | Action::ResizeRight => {
                let dir = match action {
                    Action::ResizeUp => Dir::Up,
                    Action::ResizeDown => Dir::Down,
                    Action::ResizeLeft => Dir::Left,
                    _ => Dir::Right,
                };
                if let (Some(f), Some(tab)) = (focused, self.tabs.get_mut(self.active)) {
                    tab.root.resize(f, dir, 0.025);
                }
            }
            Action::MoveTabRight => self.move_tab(self.active, 1),
            Action::MoveTabLeft => self.move_tab(self.active, -1),
            Action::ToggleZoom | Action::ScaledZoom => {
                if let Some(f) = focused {
                    self.toggle_zoom(f, action == Action::ScaledZoom);
                }
            }
            Action::NextTab => {
                if !self.tabs.is_empty() {
                    let i = (self.active + 1) % self.tabs.len();
                    self.select_tab(i);
                }
            }
            Action::PrevTab => {
                if !self.tabs.is_empty() {
                    let i = (self.active + self.tabs.len() - 1) % self.tabs.len();
                    self.select_tab(i);
                }
            }
            Action::SwitchToTab1 => self.select_tab(0),
            Action::SwitchToTab2 => self.select_tab(1),
            Action::SwitchToTab3 => self.select_tab(2),
            Action::SwitchToTab4 => self.select_tab(3),
            Action::SwitchToTab5 => self.select_tab(4),
            Action::SwitchToTab6 => self.select_tab(5),
            Action::SwitchToTab7 => self.select_tab(6),
            Action::SwitchToTab8 => self.select_tab(7),
            Action::SwitchToTab9 => self.select_tab(8),
            Action::SwitchToTab10 => self.select_tab(9),
            Action::FullScreen => {
                let on = self.window.fullscreen().is_none();
                self.window.set_fullscreen(on.then_some(Fullscreen::Borderless(None)));
            }
            Action::Reset | Action::ResetClear => {
                if let Some(t) = focused.and_then(|f| self.terminals.get(&f)) {
                    let mut term = t.term.lock();
                    if action == Action::Reset {
                        soft_reset(&mut *term);
                    } else {
                        term.reset_state();
                        term.clear_screen(ClearMode::All);
                        term.clear_screen(ClearMode::Saved);
                    }
                }
            }
            Action::HideWindow => self.window.set_minimized(true),
            Action::CreateGroup => {
                if let Some(f) = focused {
                    self.start_group_edit(f);
                }
            }
            Action::GroupAll => self.group_terms(self.all_terms(), Some("All".into())),
            Action::GroupWin => {
                let name = format!("Window group {}", self.groups().len() + 1);
                self.group_terms(self.all_terms(), Some(name));
            }
            Action::GroupAllToggle => {
                let all = self.all_terms();
                let grouped = all.iter().all(|id| self.terminals.get(id).and_then(|t| t.group.as_deref()) == Some("All"));
                self.group_terms(all, if grouped { None } else { Some("All".into()) });
            }
            Action::UngroupAll => self.group_terms(self.all_terms(), None),
            Action::GroupTab => {
                let leaves = self.tabs.get(self.active).map(|t| t.root.leaves()).unwrap_or_default();
                let name = self.tab_group_name(&leaves);
                self.group_terms(leaves, Some(name));
            }
            Action::GroupTabToggle => {
                let leaves = self.tabs.get(self.active).map(|t| t.root.leaves()).unwrap_or_default();
                let group = |id: &TermId| self.terminals.get(id).and_then(|t| t.group.clone());
                let first = leaves.first().and_then(group).filter(|g| g.starts_with("Tab "));
                let grouped = first.is_some() && leaves.iter().all(|id| group(id) == first);
                let name = (!grouped).then(|| self.tab_group_name(&leaves));
                self.group_terms(leaves, name);
            }
            Action::UngroupTab => {
                let leaves = self.tabs.get(self.active).map(|t| t.root.leaves()).unwrap_or_default();
                self.group_terms(leaves, None);
            }
            Action::NewWindow => {
                let cwd = focused.and_then(|f| self.terminals.get(&f)).and_then(|t| t.cwd());
                self.requests.push(AppRequest::NewWindow { layout: None, cwd });
            }
            Action::NewTerminator => match std::env::current_exe() {
                Ok(exe) => match std::process::Command::new(exe).spawn() {
                    Ok(mut child) => {
                        std::thread::spawn(move || {
                            let _ = child.wait();
                        });
                    }
                    Err(e) => log::error!("failed to spawn new instance: {e}"),
                },
                Err(e) => log::error!("cannot locate executable: {e}"),
            },
            Action::BroadcastOff => self.broadcast = Broadcast::Off,
            Action::BroadcastGroup => self.broadcast = Broadcast::Group,
            Action::BroadcastAll => self.broadcast = Broadcast::All,
            Action::InsertNumber | Action::InsertPadded => {
                let all = self.all_terms();
                let width = all.len().to_string().len();
                for id in self.input_targets() {
                    if let (Some(pos), Some(t)) = (all.iter().position(|x| *x == id), self.terminals.get(&id)) {
                        if t.read_only {
                            continue;
                        }
                        let n = pos + 1;
                        let s = if action == Action::InsertPadded { format!("{n:0width$}") } else { n.to_string() };
                        t.write(s.into_bytes());
                    }
                }
            }
            Action::EditWindowTitle => {
                let text = self.title_override.clone().unwrap_or_default();
                self.dialog = Some(Dialog::RenameWindow { text, focus: true });
            }
            Action::EditTabTitle => {
                if self.tabs_visible(cfg) && self.active < self.tabs.len() {
                    let text = self.tab_title(self.active);
                    let uid = self.tabs[self.active].uid;
                    self.editing = Some(Edit::Tab { uid, old: text.clone(), text, focus: true });
                }
            }
            Action::EditTerminalTitle => {
                if let Some(t) = focused.and_then(|f| self.terminals.get(&f)) {
                    self.editing = Some(Edit::Title { id: t.id, text: t.display_title(), old: t.display_title(), focus: true });
                }
            }
            Action::LayoutLauncher => self.dialog = Some(Dialog::LayoutLauncher { selected: None }),
            Action::NextProfile | Action::PreviousProfile => {
                if let Some(t) = focused.and_then(|f| self.terminals.get_mut(&f)) {
                    let names = cfg.profile_names();
                    let pos = names.iter().position(|n| *n == t.profile).unwrap_or(0);
                    let n = names.len();
                    let next = if action == Action::NextProfile { (pos + 1) % n } else { (pos + n - 1) % n };
                    let name = names[next].clone();
                    t.apply_profile(&name, cfg.profile(&name));
                    let p = cfg.profile(&name);
                    t.font_size = if p.system_font() { self.sys_fonts.mono.as_ref().map(|f| f.px).unwrap_or(p.font_size) } else { p.font_size };
                    self.set_status(format!("Profile: {name}"));
                }
            }
            Action::Preferences | Action::PreferencesKeybindings => {
                let tab = if action == Action::Preferences { PrefsTab::Global } else { PrefsTab::Keybindings };
                let profile = focused.and_then(|f| self.terminals.get(&f)).map(|t| t.profile.clone()).unwrap_or_else(|| "default".into());
                self.dialog = Some(Dialog::Preferences(Box::new(PrefsState::new(cfg, tab, &profile))));
            }
            Action::Help => self.dialog = Some(Dialog::Help),
            Action::ToggleReadonly => {
                if let Some(t) = focused.and_then(|f| self.terminals.get_mut(&f)) {
                    t.read_only = !t.read_only;
                }
            }
            Action::DetachTab => self.detach_tab(self.active),
            Action::UngroupWin => self.group_terms(self.all_terms(), None),
            Action::GroupWinToggle => {
                let all = self.all_terms();
                let grouped = !all.is_empty() && all.iter().all(|id| self.terminals.get(id).is_some_and(|t| t.group.is_some()));
                let name = format!("Window group {}", self.groups().len() + 1);
                self.group_terms(all, if grouped { None } else { Some(name) });
            }
            Action::SendNewline => {
                if let Some(t) = focused.and_then(|f| self.terminals.get(&f)) {
                    if !t.read_only {
                        t.write(&b"\n"[..]);
                    }
                }
            }
            Action::Zoom | Action::Maximise => {
                if let (Some(f), false) = (focused, self.is_zoomed()) {
                    self.toggle_zoom(f, action == Action::Zoom);
                }
            }
            Action::Unzoom => {
                if let (Some(f), true) = (focused, self.is_zoomed()) {
                    self.toggle_zoom(f, false);
                }
            }
        }
        self.window.request_redraw();
    }

    pub fn open_launcher(&mut self) {
        self.dialog = Some(Dialog::LayoutLauncher { selected: None });
    }

    fn group_terms(&mut self, ids: Vec<TermId>, group: Option<String>) {
        self.known_groups.extend(group.clone());
        for id in ids {
            if let Some(t) = self.terminals.get_mut(&id) {
                t.group = group.clone();
            }
        }
    }

    fn select_tab(&mut self, i: usize) {
        if let Some(tab) = self.tabs.get(i) {
            let f = tab.focused;
            self.set_focus(f);
        }
    }

    fn move_tab(&mut self, i: usize, delta: isize) {
        let j = i as isize + delta;
        if i < self.tabs.len() && j >= 0 && (j as usize) < self.tabs.len() {
            self.tabs.swap(i, j as usize);
            if self.active == i {
                self.active = j as usize;
            } else if self.active == j as usize {
                self.active = i;
            }
        }
    }

    fn toggle_zoom(&mut self, id: TermId, scaled: bool) {
        let Some(ti) = self.tab_of(id) else { return };
        if self.tabs[ti].zoom.is_some() {
            self.unzoom(ti);
            return;
        }
        if self.tabs[ti].root.leaves().len() < 2 {
            return;
        }
        let mut prev_font = None;
        if scaled {
            if let (Some((_, r)), Some(t)) = (self.leaf_rects.iter().find(|(l, _)| *l == id), self.terminals.get_mut(&id)) {
                let factor = (self.central.width() / r.width().max(1.0)).min(self.central.height() / r.height().max(1.0)).clamp(1.0, 4.0);
                prev_font = Some(t.font_size);
                t.font_size = (t.font_size * factor).min(200.0);
            }
        }
        self.tabs[ti].zoom = Some(Zoom { id, prev_font });
        self.set_focus(id);
    }

    pub fn asks_before_closing(&self, cfg: &Config) -> bool {
        !self.should_close && self.terminals.len() > 1 && !cfg.global.suppress_multiple_term_dialog
    }

    #[cfg(target_os = "macos")]
    pub fn confirming_close(&self) -> bool {
        matches!(self.dialog, Some(Dialog::ConfirmClose { target: CloseTarget::Window }))
    }

    #[cfg(target_os = "macos")]
    pub fn show(&self) {
        self.window.set_minimized(false);
        self.window.focus_window();
        self.window.request_redraw();
    }

    pub fn request_close(&mut self, cfg: &Config) {
        if self.asks_before_closing(cfg) {
            self.dialog = Some(Dialog::ConfirmClose { target: CloseTarget::Window });
        } else {
            self.should_close = true;
        }
    }

    fn move_term(&mut self, src: TermId, target: TermId, zone: Dir) {
        if src == target {
            return;
        }
        let (Some(si), Some(_)) = (self.tab_of(src), self.tab_of(target)) else { return };
        let root = std::mem::replace(&mut self.tabs[si].root, Node::Leaf(0));
        match root.remove(src) {
            Some(r) => {
                self.tabs[si].root = r;
                if self.tabs[si].focused == src {
                    self.tabs[si].focused = self.tabs[si].root.first_leaf();
                }
                self.unzoom(si);
            }
            None => {
                self.tabs.remove(si);
                if self.active >= self.tabs.len() {
                    self.active = self.tabs.len().saturating_sub(1);
                }
            }
        }
        let Some(ti) = self.tab_of(target) else { return };
        let (orient, first) = match zone {
            Dir::Left => (Orientation::Vertical, true),
            Dir::Right => (Orientation::Vertical, false),
            Dir::Up => (Orientation::Horizontal, true),
            Dir::Down => (Orientation::Horizontal, false),
        };
        self.unzoom(ti);
        self.tabs[ti].root.split(target, orient, src, first);
        self.set_focus(src);
    }

    fn layout_from_tabs(&self) -> LayoutConfig {
        fn conv(w: &TermWindow, n: &Node) -> LayoutNode {
            match n {
                Node::Leaf(id) => {
                    let t = w.terminals.get(id);
                    LayoutNode::Terminal {
                        command: t.and_then(|t| t.opts.command.clone()),
                        directory: t.and_then(|t| t.cwd()).map(|p| p.to_string_lossy().into_owned()),
                        profile: t.map(|t| t.profile.clone()).filter(|p| p != "default"),
                        title: t.and_then(|t| t.custom_title.clone()),
                        group: t.and_then(|t| t.group.clone()),
                    }
                }
                Node::Split { orient, ratio, first, second } => LayoutNode::Split {
                    split: *orient,
                    ratio: (*ratio * 1000.0).round() / 1000.0,
                    first: Box::new(conv(w, first)),
                    second: Box::new(conv(w, second)),
                },
            }
        }
        LayoutConfig { tabs: self.tabs.iter().map(|t| LayoutTab { title: t.title.clone(), root: conv(self, &t.root) }).collect() }
    }

    fn apply_cmds(&mut self, cfg: &Config) {
        let cmds = std::mem::take(&mut self.cmds);
        for c in cmds {
            match c {
                Cmd::Focus(id) => self.set_focus(id),
                Cmd::Split(id, o) => self.split(cfg, id, o),
                Cmd::Close(id) => self.close_terminal(id),
                Cmd::SetGroup(id, g) => self.group_terms(vec![id], g),
                Cmd::Broadcast(b) => self.broadcast = b,
                Cmd::MoveTerm { src, target, zone } => self.move_term(src, target, zone),
                Cmd::SetProfile(id, p) => {
                    let base = self.base_font_size(cfg.profile(&p));
                    if let Some(t) = self.terminals.get_mut(&id) {
                        t.apply_profile(&p, cfg.profile(&p));
                        t.font_size = base;
                    }
                }
                Cmd::FocusAction(id, a) => {
                    self.set_focus(id);
                    self.perform(cfg, a);
                }
                Cmd::ReadOnly(id) => {
                    if let Some(t) = self.terminals.get_mut(&id) {
                        t.read_only = !t.read_only;
                    }
                }
                Cmd::Relaunch(id) => {
                    if !self.respawn(cfg, id) {
                        self.close_terminal(id);
                    }
                }
                Cmd::SetColors(id, c) => {
                    if let Some(t) = self.terminals.get_mut(&id) {
                        t.colors = c;
                    }
                }
                Cmd::RemoveGroup(g) => {
                    for t in self.terminals.values_mut() {
                        if t.group.as_ref() == Some(&g) {
                            t.group = None;
                        }
                    }
                    self.known_groups.remove(&g);
                }
                Cmd::RemoveAllGroups => {
                    for t in self.terminals.values_mut() {
                        t.group = None;
                    }
                    self.known_groups.clear();
                }
                Cmd::CloseGroup(g) => {
                    let ids: Vec<TermId> = self.terminals.values().filter(|t| t.group.as_ref() == Some(&g)).map(|t| t.id).collect();
                    for id in ids {
                        self.close_terminal(id);
                    }
                }
                Cmd::ToggleSplitToGroup => self.split_to_group = !self.split_to_group,
                Cmd::ToggleAutoclean => {
                    self.hoover_groups();
                    self.autoclean = !self.autoclean;
                }
                Cmd::InsertName(id) => {
                    self.set_focus(id);
                    for tid in self.input_targets() {
                        if let Some(t) = self.terminals.get(&tid) {
                            if !t.read_only {
                                t.write(t.display_title().into_bytes());
                            }
                        }
                    }
                }
                Cmd::EditTitle(id) => {
                    if let Some(t) = self.terminals.get(&id) {
                        self.editing = Some(Edit::Title { id, text: t.display_title(), old: t.display_title(), focus: true });
                    }
                }
                Cmd::NewGroup(id) => self.start_group_edit(id),
                Cmd::EditTab(i) => {
                    if let Some(tab) = self.tabs.get(i) {
                        let uid = tab.uid;
                        let text = self.tab_title(i);
                        self.editing = Some(Edit::Tab { uid, old: text.clone(), text, focus: true });
                    }
                }
                Cmd::LaunchLayout(name) => self.requests.push(AppRequest::NewWindow { layout: Some(name), cwd: None }),
                Cmd::SelectTab(i) => self.select_tab(i),
                Cmd::CloseTab(i) => {
                    let Some(tab) = self.tabs.get(i) else { continue };
                    let count = tab.root.leaves().len();
                    if count > 1 && !cfg.global.suppress_multiple_term_dialog {
                        self.dialog = Some(Dialog::ConfirmClose { target: CloseTarget::Tab(tab.uid) });
                    } else {
                        self.close_tab(i);
                    }
                }
                Cmd::MoveTabTo(from, to) => {
                    if from < self.tabs.len() && to < self.tabs.len() && from != to {
                        let active_uid = self.tabs.get(self.active).map(|t| t.uid);
                        let tab = self.tabs.remove(from);
                        self.tabs.insert(to, tab);
                        if let Some(u) = active_uid {
                            self.active = self.tabs.iter().position(|t| t.uid == u).unwrap_or(0);
                        }
                    }
                }
                Cmd::Dialog(d) => self.dialog = Some(d),
                Cmd::RunCustom(id, command) => {
                    let targets = if self.focused() == Some(id) { self.input_targets() } else { vec![id] };
                    for t in targets.iter().filter_map(|id| self.terminals.get(id)).filter(|t| !t.read_only) {
                        t.write(format!("{command}\r").into_bytes());
                    }
                }
                Cmd::SaveScrollback(id) => self.save_scrollback(id),
                Cmd::OpenUrl(u) => open_url(u),
                Cmd::CopyText(s) => self.clip.borrow_mut().set(s),
                Cmd::PastePrimary(id) => {
                    let text = self.clip.borrow_mut().get_primary();
                    let targets = if self.focused() == Some(id) { self.input_targets() } else { vec![id] };
                    self.paste_into(cfg, targets, &text);
                }
                Cmd::ToggleScrollbar(id) => {
                    if let Some(t) = self.terminals.get_mut(&id) {
                        t.scrollbar = !t.scrollbar;
                    }
                }
                Cmd::ToggleWatchActivity(id) => {
                    if let Some(t) = self.terminals.get_mut(&id) {
                        t.watch_activity = !t.watch_activity;
                        t.activity = false;
                    }
                }
                Cmd::ToggleWatchSilence(id) => {
                    if let Some(t) = self.terminals.get_mut(&id) {
                        t.watch_silence = !t.watch_silence;
                        t.silence = false;
                        t.last_output = Instant::now();
                    }
                }
                Cmd::Equalize => {
                    if let Some(tab) = self.tabs.get_mut(self.active) {
                        tab.root.equalize();
                    }
                }
            }
        }
    }

    fn save_scrollback(&mut self, id: TermId) {
        let Some(t) = self.terminals.get(&id) else { return };
        let text = {
            let term = t.term.lock();
            let history = term.grid().history_size() as i32;
            let start = Point::new(Line(-history), Column(0));
            let end = Point::new(Line(term.screen_lines() as i32 - 1), term.last_column());
            term.bounds_to_string(start, end)
        };
        let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let path = dirs::home_dir().unwrap_or_else(|| PathBuf::from(".")).join(format!("terminator-rs-scrollback-{id}-{ts}.txt"));
        match write_private(&path, text.as_bytes()) {
            Ok(()) => {
                log::info!("scrollback saved to {}", path.display());
                self.set_status(format!("Scrollback saved to {}", path.display()));
            }
            Err(e) => self.set_status(format!("Failed to save scrollback: {e}")),
        }
    }

    // ---------- events ----------

    pub fn handle_term_event(&mut self, id: TermId, ev: Event, cfg: &Config) {
        match ev {
            Event::Wakeup => {
                let focused = self.focused() == Some(id) && self.focused_window;
                let mut note = None;
                if let Some(t) = self.terminals.get_mut(&id) {
                    t.last_output = Instant::now();
                    t.silence = false;
                    if t.watch_activity && !focused && !t.activity {
                        t.activity = true;
                        note = Some(format!("Activity in: {}", t.display_title()));
                    }
                    if cfg.profile(&t.profile).scroll_on_output {
                        t.term.lock().scroll_display(Scroll::Bottom);
                    }
                }
                if let Some(n) = note {
                    self.notify(n);
                }
                self.window.request_redraw();
            }
            Event::Title(s) => {
                if let Some(t) = self.terminals.get_mut(&id) {
                    t.title = s.chars().filter(|c| !c.is_control()).take(256).collect();
                }
                self.window.request_redraw();
            }
            Event::ResetTitle => {
                if let Some(t) = self.terminals.get_mut(&id) {
                    t.title = t.default_title.clone();
                }
                self.window.request_redraw();
            }
            Event::Bell => {
                if let Some(t) = self.terminals.get_mut(&id) {
                    let p = cfg.profile(&t.profile);
                    if p.visible_bell {
                        t.bell_until = Some(Instant::now() + Duration::from_millis(150));
                    }
                    if p.icon_bell {
                        t.bell_icon_until = Some(Instant::now() + Duration::from_secs(1));
                    }
                    if p.urgent_bell && !self.focused_window {
                        self.window.request_user_attention(Some(UserAttentionType::Informational));
                    }
                }
                self.window.request_redraw();
            }
            Event::PtyWrite(s) => {
                if let Some(t) = self.terminals.get(&id) {
                    t.write(s.into_bytes());
                }
            }
            Event::ClipboardStore(..) if !self.focused_window || self.focused() != Some(id) => {
                log::debug!("terminal {id} is not focused, clipboard unchanged");
            }
            Event::ClipboardStore(ty, s) => match ty {
                ClipboardType::Clipboard => self.clip.borrow_mut().set(s),
                ClipboardType::Selection => self.clip.borrow_mut().set_primary(s),
            },
            Event::ClipboardLoad(ty, f) => {
                let text = match ty {
                    ClipboardType::Clipboard => self.clip.borrow_mut().get(),
                    ClipboardType::Selection => self.clip.borrow_mut().get_primary(),
                };
                if let Some(t) = self.terminals.get(&id) {
                    t.write(f(&text).into_bytes());
                }
            }
            Event::ColorRequest(idx, f) => {
                if let Some(t) = self.terminals.get(&id) {
                    let rgb = {
                        let term = t.term.lock();
                        t.active_palette().rgb(term.colors(), idx.min(268))
                    };
                    t.write(f(rgb).into_bytes());
                }
            }
            Event::TextAreaSizeRequest(f) => {
                if let Some(t) = self.terminals.get(&id) {
                    t.write(f(t.window_size()).into_bytes());
                }
            }
            Event::ChildExit(code) => {
                if let Some(t) = self.terminals.get_mut(&id) {
                    t.exited.get_or_insert(code);
                }
            }
            Event::Exit => self.on_exit(id, cfg),
            Event::CursorBlinkingChange | Event::MouseCursorDirty => self.window.request_redraw(),
        }
    }

    fn on_exit(&mut self, id: TermId, cfg: &Config) {
        let Some(t) = self.terminals.get_mut(&id) else { return };
        let code = *t.exited.get_or_insert(0);
        let mut action = cfg.profile(&t.profile).exit_action;
        if action == ExitAction::Restart && t.started.elapsed() < RESTART_MIN {
            log::warn!("terminal {id} exited too quickly, holding instead of restarting");
            action = ExitAction::Hold;
        }
        log::info!("terminal {id} exited with {code}, action {action:?}");
        match action {
            ExitAction::Close => self.close_terminal(id),
            ExitAction::Hold => {
                t.held = true;
                self.window.request_redraw();
            }
            ExitAction::Restart => {
                if !self.respawn(cfg, id) {
                    self.close_terminal(id);
                }
            }
        }
    }

    fn respawn(&mut self, cfg: &Config, id: TermId) -> bool {
        let Some(t) = self.terminals.get(&id) else { return false };
        let mut opts = t.opts.clone();
        opts.title = t.custom_title.clone();
        opts.group = t.group.clone();
        opts.profile = t.profile.clone();
        let keep = (t.font_size, t.colors, t.scrollbar, t.read_only, t.watch_activity, t.watch_silence);
        let area = self.leaf_rects.iter().find(|(l, _)| *l == id).map_or(self.central, |(_, r)| *r);
        let Some(new) = self.spawn(cfg, opts, area) else { return false };
        if let Some(n) = self.terminals.get_mut(&new) {
            (n.font_size, n.colors, n.scrollbar, n.read_only, n.watch_activity, n.watch_silence) = keep;
        }
        if let Some(ti) = self.tab_of(id) {
            self.tabs[ti].root.replace(id, new);
            if self.tabs[ti].focused == id {
                self.tabs[ti].focused = new;
            }
            if let Some(z) = &mut self.tabs[ti].zoom {
                if z.id == id {
                    z.id = new;
                }
            }
        }
        self.terminals.remove(&id);
        true
    }

    /// Whether keys belong to the user interface instead of the terminal.
    fn ui_has_keyboard(&self) -> bool {
        self.dialog.is_some() || self.editing.is_some() || self.menu_open || self.ctx.wants_keyboard_input()
    }

    fn has_selection(&self) -> bool {
        self.focused()
            .and_then(|f| self.terminals.get(&f))
            .is_some_and(|t| t.term.lock().selection.as_ref().is_some_and(|s| !s.is_empty()))
    }

    pub fn handle_window_event(&mut self, event: &WindowEvent, cfg: &Config) {
        match event {
            WindowEvent::ModifiersChanged(m) => {
                self.mods = m.state();
                let _ = self.state.on_window_event(&self.window, event);
                self.window.request_redraw();
                return;
            }
            WindowEvent::KeyboardInput { event: key, is_synthetic, .. } => {
                if self.ui_has_keyboard() {
                    let n = self.state.egui_input().events.len();
                    let r = self.state.on_window_event(&self.window, event);
                    if let Some(egui::Event::Paste(text)) = self.state.egui_input_mut().events.get_mut(n) {
                        *text = self.clip.borrow_mut().get().replace("\r\n", "\n");
                    }
                    if r.repaint {
                        self.window.request_redraw();
                    }
                    return;
                }
                if key.state != ElementState::Pressed || *is_synthetic {
                    return;
                }
                if is_modifier_key(&key.logical_key) || self.preedit.is_some() {
                    return;
                }
                let action = cfg.keymap.lookup(key, self.mods);
                let plain_ctrl = self.mods.control_key() && !self.mods.shift_key();
                let interrupt = action == Some(Action::Copy) && plain_ctrl && !self.has_selection();
                if let Some(action) = action.filter(|_| !interrupt) {
                    self.perform(cfg, action);
                    return;
                }
                if self.mods.super_key() {
                    return;
                }
                let insert = matches!(key.logical_key, Key::Named(NamedKey::Insert)) && !self.mods.alt_key();
                if insert && plain_ctrl {
                    self.perform(cfg, Action::Copy);
                    return;
                }
                if insert && self.mods.shift_key() {
                    let text = if self.mods.control_key() { self.clip.borrow_mut().get() } else { self.clip.borrow_mut().get_primary() };
                    let targets = self.input_targets();
                    self.paste_into(cfg, targets, &text);
                    self.window.request_redraw();
                    return;
                }
                self.pointer_hidden = true;
                let Some(f) = self.focused() else { return };
                let Some(t) = self.terminals.get(&f) else { return };
                let mode = *t.term.lock().mode();
                if self.mods.shift_key() && !mode.contains(TermMode::ALT_SCREEN) {
                    let s = match &key.logical_key {
                        Key::Named(NamedKey::PageUp) => Some(Scroll::PageUp),
                        Key::Named(NamedKey::PageDown) => Some(Scroll::PageDown),
                        Key::Named(NamedKey::Home) => Some(Scroll::Top),
                        Key::Named(NamedKey::End) => Some(Scroll::Bottom),
                        _ => None,
                    };
                    if let Some(s) = s {
                        t.term.lock().scroll_display(s);
                        self.window.request_redraw();
                        return;
                    }
                }
                let (mods, meta) = (self.mods, self.option_meta);
                self.send_input(cfg, |t| {
                    let mode = *t.term.lock().mode();
                    key_to_bytes(key, mods, mode, meta)
                });
                self.window.request_redraw();
                return;
            }
            WindowEvent::Ime(ime) => {
                if self.ui_has_keyboard() {
                    self.preedit = None;
                    let _ = self.state.on_window_event(&self.window, event);
                    // egui-winit ignores input methods on Linux
                    if let (true, Ime::Commit(text)) = (cfg!(target_os = "linux"), ime) {
                        self.state.egui_input_mut().events.push(egui::Event::Text(text.clone()));
                    }
                } else {
                    match ime {
                        Ime::Preedit(text, _) => self.preedit = (!text.is_empty()).then(|| text.clone()),
                        Ime::Commit(text) => {
                            self.preedit = None;
                            self.send_input(cfg, |_| Some(text.as_bytes().to_vec()));
                        }
                        Ime::Disabled => self.preedit = None,
                        Ime::Enabled => {}
                    }
                }
                self.window.request_redraw();
                return;
            }
            WindowEvent::ThemeChanged(th) => {
                if cfg.global.theme == ThemeMode::Auto {
                    let mode = if *th == winit::window::Theme::Dark { ThemeMode::Dark } else { ThemeMode::Light };
                    self.set_theme(gtk::theme_for(mode));
                }
            }
            WindowEvent::CursorMoved { .. } => self.pointer_hidden = false,
            WindowEvent::CursorLeft { .. } => {
                self.pointer_hidden = false;
                self.mouse.entered = None;
            }
            WindowEvent::Resized(size) => {
                if let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) {
                    self.painter.on_window_resized(egui::ViewportId::ROOT, w, h);
                }
            }
            WindowEvent::Focused(f) => {
                self.focused_window = *f;
                if !*f {
                    self.preedit = None;
                }
                if let Some(t) = self.focused().and_then(|id| self.terminals.get_mut(&id)) {
                    if t.term.lock().mode().contains(TermMode::FOCUS_IN_OUT) {
                        t.write(if *f { &b"\x1b[I"[..] } else { &b"\x1b[O"[..] });
                    }
                    if *f {
                        t.activity = false;
                    }
                }
            }
            WindowEvent::CloseRequested => {
                self.request_close(cfg);
                self.window.request_redraw();
                return;
            }
            WindowEvent::RedrawRequested => {
                self.redraw(cfg);
                return;
            }
            _ => {}
        }
        let r = self.state.on_window_event(&self.window, event);
        if r.repaint {
            self.window.request_redraw();
        }
    }

    /// Let Option act as Meta while a terminal whose profile wants it has the keyboard.
    #[cfg(target_os = "macos")]
    fn sync_option_key(&mut self, cfg: &Config) {
        use winit::platform::macos::{OptionAsAlt, WindowExtMacOS};
        let term = self.focused().filter(|_| !self.ui_has_keyboard()).and_then(|f| self.terminals.get(&f));
        let meta = term.is_some_and(|t| cfg.profile(&t.profile).option_as_meta);
        if meta != self.option_meta {
            self.option_meta = meta;
            self.window.set_option_as_alt(if meta { OptionAsAlt::Both } else { OptionAsAlt::None });
        }
    }

    pub fn tick(&mut self, cfg: &Config) -> Option<Instant> {
        #[cfg(target_os = "macos")]
        self.sync_option_key(cfg);
        let now = Instant::now();
        let mut next: Option<Instant> = None;
        let mut redraw = false;
        let mut min = |t: Instant| next = Some(next.map_or(t, |n: Instant| n.min(t)));
        let blink = self
            .focused()
            .and_then(|f| self.terminals.get(&f))
            .is_some_and(|t| t.term.lock().cursor_style().blinking && cfg.profile(&t.profile).cursor_blink);
        if blink && self.focused_window && self.dialog.is_none() {
            if now >= self.last_blink + BLINK {
                // a window opened in the background gets no focus event
                self.focused_window = self.window.has_focus();
                self.cursor_on = !self.cursor_on || !self.focused_window;
                self.last_blink = now;
                redraw = true;
            }
            min(self.last_blink + BLINK);
        } else if !self.cursor_on {
            self.cursor_on = true;
            redraw = true;
        }
        let mut silent = Vec::new();
        for t in self.terminals.values_mut() {
            if t.watch_silence {
                if !t.silence && now.duration_since(t.last_output) >= SILENCE {
                    t.silence = true;
                    silent.push(format!("Silence in: {}", t.display_title()));
                    redraw = true;
                }
                min(now + Duration::from_secs(1));
            }
            if let Some(b) = t.bell_icon_until {
                if now >= b {
                    t.bell_icon_until = None;
                    redraw = true;
                } else {
                    min(b);
                }
            }
            if let Some(b) = t.bell_until {
                if now >= b {
                    t.bell_until = None;
                    redraw = true;
                } else {
                    min(b);
                }
            }
        }
        for msg in silent {
            self.notify(msg);
        }
        if let Some((_, at)) = &self.status {
            let end = *at + Duration::from_secs(4);
            if now >= end {
                self.status = None;
                redraw = true;
            } else {
                min(end);
            }
        }
        if let Some(r) = self.next_repaint {
            if now >= r {
                self.next_repaint = None;
                redraw = true;
            } else {
                min(r);
            }
        }
        if redraw {
            self.window.request_redraw();
        }
        next
    }

    fn redraw(&mut self, cfg: &Config) {
        let size = self.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return;
        }
        let raw = self.state.take_egui_input(&self.window);
        let ctx = self.ctx.clone();
        let mut out = ctx.run(raw, |ctx| self.ui(ctx, cfg));
        // egui turns the input method off when no text field is focused, terminals need it too
        self.state.set_allow_ime(out.platform_output.ime.is_some());
        if out.platform_output.ime.is_some() {
            self.ime_area = None;
        }
        let copied = std::mem::take(&mut out.platform_output.copied_text);
        if !copied.is_empty() {
            self.clip.borrow_mut().set(copied);
        }
        self.state.handle_platform_output(&self.window, out.platform_output);
        let prims = ctx.tessellate(out.shapes, out.pixels_per_point);
        let clear = if see_through(cfg) {
            [0.0, 0.0, 0.0, 0.0]
        } else {
            let c = hex_color(&cfg.profile("default").background_color, Color32::BLACK);
            [c.r() as f32 / 255.0, c.g() as f32 / 255.0, c.b() as f32 / 255.0, 1.0]
        };
        self.window.pre_present_notify();
        let mut textures = std::mem::take(&mut self.textures);
        textures.append(out.textures_delta);
        for _ in 0..2 {
            self.painter.paint_and_update_textures(egui::ViewportId::ROOT, out.pixels_per_point, clear, &prims, &textures, false);
            if !self.frame_lost.swap(false, Ordering::Relaxed) {
                break;
            }
        }
        self.find_fonts(cfg);
        if std::mem::take(&mut self.start_minimized) {
            self.window.set_minimized(true);
        }
        if let Some(vo) = out.viewport_output.get(&egui::ViewportId::ROOT) {
            if vo.repaint_delay.is_zero() {
                self.window.request_redraw();
            } else if vo.repaint_delay < Duration::from_secs(3600) {
                self.next_repaint = Some(Instant::now() + vo.repaint_delay);
            }
        }
        if !self.cmds.is_empty() {
            self.apply_cmds(cfg);
            self.window.request_redraw();
        }
        let title = self.title_override.clone().unwrap_or_else(|| {
            self.focused().and_then(|f| self.terminals.get(&f)).map(|t| t.display_title()).unwrap_or_else(|| "Terminator".into())
        });
        if title != self.last_title {
            self.window.set_title(&title);
            self.last_title = title;
        }
    }

    // ---------- UI ----------

    fn ui(&mut self, ctx: &egui::Context, cfg: &Config) {
        self.hoover_groups();
        self.edit_drawn = false;
        self.menu_shown = false;
        self.ui_inner(ctx, cfg);
        self.menu_open = self.menu_shown;
        if self.editing.is_some() && !self.edit_drawn {
            self.editing = None;
        }
    }

    fn ui_inner(&mut self, ctx: &egui::Context, cfg: &Config) {
        let t = self.theme.clone();
        if self.tabs_visible(cfg) {
            let h = self.tab_bar_height();
            let panel = match cfg.global.tab_position {
                TabPosition::Bottom => egui::TopBottomPanel::bottom("tabs"),
                _ => egui::TopBottomPanel::top("tabs"),
            };
            panel.exact_height(h).show_separator_line(false).frame(egui::Frame::none().fill(t.bg)).show(ctx, |ui| self.tab_bar(ui, cfg));
        }
        // panes draw their own background, a fill below would shine through
        let fill = if see_through(cfg) { Color32::TRANSPARENT } else { t.bg };
        egui::CentralPanel::default().frame(egui::Frame::none().fill(fill)).show(ctx, |ui| self.panes(ui, cfg));
        if let Some(mut d) = self.dialog.take() {
            if self.dialog_ui(ctx, cfg, &mut d) && self.dialog.is_none() {
                self.dialog = Some(d);
            }
        }
        if let Some((msg, _)) = &self.status {
            egui::Area::new(Id::new("status")).order(egui::Order::Foreground).anchor(Align2::CENTER_BOTTOM, vec2(0.0, -16.0)).show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| ui.label(msg.as_str()));
            });
        }
    }

    fn tabs_visible(&self, cfg: &Config) -> bool {
        tabs_shown(cfg, self.tabs.len())
    }

    fn tab_bar_height(&self) -> f32 {
        (self.ui_px + 20.0).round()
    }

    fn title_height(&self, cfg: &Config) -> f32 {
        let font = self.title_font(cfg);
        (self.ctx.fonts(|f| f.row_height(&font)).max(16.0) + 2.0).round()
    }

    fn tab_title(&self, i: usize) -> String {
        let tab = &self.tabs[i];
        tab.title.clone().unwrap_or_else(|| self.terminals.get(&tab.focused).map(|t| t.display_title()).unwrap_or_default())
    }

    fn tab_bar(&mut self, ui: &mut egui::Ui, cfg: &Config) {
        let t = self.theme.clone();
        let full = ui.max_rect();
        let bottom = cfg.global.tab_position == TabPosition::Bottom;
        let painter = ui.painter().clone();
        let edge = if bottom { full.min.y + 0.5 } else { full.max.y - 0.5 };
        painter.hline(full.x_range(), edge, Stroke::new(1.0_f32, t.borders));
        let n = self.tabs.len().max(1);
        let font = self.bold_font(self.ui_px);
        let close_w = if cfg.global.close_button_on_tab { 28.0 } else { 0.0 };
        let titles: Vec<String> = (0..self.tabs.len()).map(|i| self.tab_title(i)).collect();
        let mut widths: Vec<f32> = if cfg.global.homogeneous_tabbar {
            vec![full.width() / n as f32; self.tabs.len()]
        } else {
            titles.iter().map(|s| ui.fonts(|f| f.layout_no_wrap(s.clone(), font.clone(), t.fg).size().x).min(260.0) + 24.0 + close_w).collect()
        };
        if widths.iter().sum::<f32>() > full.width() {
            widths = vec![full.width() / n as f32; self.tabs.len()];
        }
        let mut rects = Vec::with_capacity(widths.len());
        let mut x = full.min.x;
        for w in &widths {
            rects.push(Rect::from_min_size(pos2(x, full.min.y), vec2(*w, full.height())));
            x += w;
        }
        for i in 0..self.tabs.len() {
            let rect = rects[i];
            let uid = self.tabs[i].uid;
            let resp = ui.interact(rect, Id::new(("tab", uid)), CLICK_DRAG);
            let active = i == self.active;
            let hovered = resp.hovered() || resp.dragged();
            let line = if bottom {
                Rect::from_min_size(rect.min, vec2(rect.width(), 3.0))
            } else {
                Rect::from_min_max(pos2(rect.min.x, rect.max.y - 3.0), rect.max)
            };
            if active {
                painter.rect_filled(line, 0.0, t.selected);
            } else if hovered {
                painter.rect_filled(line, 0.0, t.borders);
            }
            let color = if active {
                t.fg
            } else if hovered {
                lerp_color(t.insensitive, t.fg, 0.5)
            } else {
                t.insensitive
            };
            let label_rect = Rect::from_min_max(pos2(rect.min.x + 12.0, rect.min.y), pos2(rect.max.x - 8.0 - close_w, rect.max.y));
            let editing = matches!(&self.editing, Some(Edit::Tab { uid: u, .. }) if *u == uid);
            if !editing {
                let galley = elided(ui, &titles[i], font.clone(), color, label_rect.width());
                painter.galley(label_rect.center() - galley.size() / 2.0, galley, color);
            }
            if close_w > 0.0 {
                let cr = Rect::from_center_size(pos2(rect.max.x - 8.0 - close_w / 2.0, rect.center().y), vec2(24.0, 24.0));
                let cresp = ui.interact(cr, Id::new(("tabclose", uid)), CLICK).on_hover_text("Close Tab");
                if cresp.hovered() {
                    painter.rect_filled(cr, 5.0, if t.dark { Color32::from_white_alpha(20) } else { Color32::from_black_alpha(20) });
                }
                icons::close(&painter, Rect::from_center_size(cr.center(), vec2(16.0, 16.0)), color);
                if cresp.clicked() {
                    self.cmds.push(Cmd::CloseTab(i));
                }
            }
            if resp.clicked() {
                self.cmds.push(Cmd::SelectTab(i));
            }
            if resp.middle_clicked() {
                self.cmds.push(Cmd::CloseTab(i));
            }
            if resp.double_clicked() {
                self.cmds.push(Cmd::EditTab(i));
            }
            if resp.dragged() {
                if let Some(p) = ui.ctx().pointer_interact_pos() {
                    if let Some(j) = rects.iter().position(|r| r.x_range().contains(p.x)) {
                        if j != i && stays_under_pointer(&rects, i, j, p.x) {
                            self.cmds.push(Cmd::MoveTabTo(i, j));
                        }
                    }
                }
            }
            if editing {
                self.inline_edit(ui, label_rect.shrink2(vec2(0.0, 4.0)));
            }
        }
    }

    fn inline_edit(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let Some(mut ed) = self.editing.take() else { return };
        self.edit_drawn = true;
        let (text, focus) = match &mut ed {
            Edit::Title { text, focus, .. } | Edit::Group { text, focus, .. } | Edit::Tab { text, focus, .. } => (text, focus),
        };
        let resp = ui.put(rect, egui::TextEdit::singleline(text).margin(vec2(4.0, 1.0)).vertical_align(egui::Align::Center));
        if *focus {
            resp.request_focus();
            let len = text.chars().count();
            if let Some(mut st) = egui::TextEdit::load_state(ui.ctx(), resp.id) {
                st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(len))));
                st.store(ui.ctx(), resp.id);
            }
            *focus = false;
            self.editing = Some(ed);
            return;
        }
        let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
        if esc {
            return;
        }
        if resp.lost_focus() || enter {
            let commit = enter || !matches!(ed, Edit::Group { .. });
            if commit {
                match ed {
                    // an unchanged title keeps following the program
                    Edit::Title { text, old, .. } | Edit::Tab { text, old, .. } if text == old => {}
                    Edit::Title { id, text, .. } => {
                        if let Some(t) = self.terminals.get_mut(&id) {
                            t.custom_title = sanitize_title(&text);
                        }
                    }
                    Edit::Group { id, text, .. } => self.cmds.push(Cmd::SetGroup(id, sanitize_group(&text))),
                    Edit::Tab { uid, text, .. } => {
                        if let Some(tab) = self.tabs.iter_mut().find(|t| t.uid == uid) {
                            tab.title = sanitize_title(&text);
                        }
                    }
                }
            }
            return;
        }
        self.editing = Some(ed);
    }

    fn panes(&mut self, ui: &mut egui::Ui, cfg: &Config) {
        let full = ui.max_rect();
        self.central = full;
        let Some(tab) = self.tabs.get(self.active) else { return };
        let mut leaves = Vec::new();
        let mut handles: Vec<HandleInfo> = Vec::new();
        match &tab.zoom {
            Some(z) => leaves.push((z.id, full)),
            None => tab.root.layout(full, cfg.global.handle_size.round(), &mut leaves, &mut handles),
        }
        self.leaf_rects = leaves.clone();
        self.grab_rects = handles.iter().map(grab_rect).collect();
        for (id, rect) in leaves {
            self.leaf_ui(ui, cfg, id, rect);
        }
        // last, so the few pixels around a divider belong to it
        for h in handles {
            self.handle_ui(ui, &h);
        }
        if !ui.input(|i| i.pointer.any_down()) {
            self.mouse.report.clear();
            self.mouse.selecting = None;
        }
    }

    fn handle_ui(&mut self, ui: &mut egui::Ui, h: &HandleInfo) {
        let id = Id::new(("handle", self.tabs.get(self.active).map_or(0, |t| t.uid), h.path.clone()));
        let icon = match h.orient {
            Orientation::Vertical => CursorIcon::ResizeHorizontal,
            Orientation::Horizontal => CursorIcon::ResizeVertical,
        };
        let resp = ui.interact(grab_rect(h), id, CLICK_DRAG).on_hover_cursor(icon);
        ui.painter().rect_filled(h.handle, 0.0, self.theme.bg);
        if resp.double_clicked() {
            self.cmds.push(Cmd::Equalize);
        }
        if resp.dragged() {
            if let Some(p) = resp.interact_pointer_pos() {
                let ratio = match h.orient {
                    Orientation::Vertical => (p.x - h.area.min.x) / h.area.width().max(1.0),
                    Orientation::Horizontal => (p.y - h.area.min.y) / h.area.height().max(1.0),
                };
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    if let Some(Node::Split { ratio: r, .. }) = tab.root.get_mut(&h.path) {
                        *r = ratio.clamp(0.05, 0.95);
                    }
                }
            }
        }
    }

    fn title_font(&self, cfg: &Config) -> FontId {
        if cfg.global.title_use_system_font {
            FontId::proportional(self.ui_px)
        } else {
            FontId::proportional(cfg.global.title_font_size)
        }
    }

    fn leaf_ui(&mut self, ui: &mut egui::Ui, cfg: &Config, id: TermId, rect: Rect) {
        let Some(t) = self.terminals.get(&id) else { return };
        let prof = cfg.profile(&t.profile);
        let editing_here = matches!(&self.editing, Some(Edit::Title { id: e, .. }) | Some(Edit::Group { id: e, .. }) if *e == id);
        let show = prof.show_titlebar || t.group.is_some() || editing_here;
        let title_h = if show { self.title_height(cfg) } else { 0.0 };
        let (title_rect, body) = if show {
            (Rect::from_min_size(rect.min, vec2(rect.width(), title_h)), Rect::from_min_max(pos2(rect.min.x, rect.min.y + title_h), rect.max))
        } else {
            (Rect::NOTHING, rect)
        };
        let focused = self.focused() == Some(id);
        self.body_ui(ui, cfg, id, body, focused);
        if show {
            self.titlebar_ui(ui, cfg, id, title_rect);
        }
        if let Some(payload) = egui::DragAndDrop::payload::<DragTerm>(ui.ctx()) {
            let src = payload.0;
            if src != id {
                if let Some(pos) = ui.ctx().pointer_hover_pos().filter(|p| rect.contains(*p)) {
                    let zone = drop_zone(rect, pos);
                    let hl = zone_rect(rect, zone);
                    let c = self.theme.selected;
                    ui.painter().rect_filled(hl, 0.0, Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 70));
                    ui.painter().rect_stroke(hl, 0.0, Stroke::new(2.0_f32, c));
                    if ui.input(|i| i.pointer.any_released()) {
                        self.cmds.push(Cmd::MoveTerm { src, target: id, zone });
                        egui::DragAndDrop::clear_payload(ui.ctx());
                    }
                }
            }
        }
    }

    fn title_colors(&self, cfg: &Config, id: TermId) -> (Color32, Color32, Color32, Color32, GroupIcon) {
        let g = &cfg.global;
        let c = |s: &str| hex_color(s, Color32::GRAY);
        let inactive = (c(&g.title_inactive_fg_color), c(&g.title_inactive_bg_color));
        let receive = (c(&g.title_receive_fg_color), c(&g.title_receive_bg_color));
        let transmit = (c(&g.title_transmit_fg_color), c(&g.title_transmit_bg_color));
        if !self.focused_window {
            return (inactive.0, inactive.1, inactive.0, inactive.1, GroupIcon::ReceiveOff);
        }
        let focused = self.focused();
        if focused == Some(id) {
            let icon = match self.broadcast {
                Broadcast::All => GroupIcon::BroadcastAll,
                Broadcast::Group => GroupIcon::BroadcastGroup,
                Broadcast::Off => GroupIcon::BroadcastOff,
            };
            return (transmit.0, transmit.1, transmit.0, transmit.1, icon);
        }
        let mine = self.terminals.get(&id).and_then(|t| t.group.as_ref());
        let other = focused.and_then(|f| self.terminals.get(&f)).and_then(|t| t.group.as_ref());
        if mine.is_some() && mine == other {
            let (fg, bg, icon) = if self.broadcast == Broadcast::Off {
                (inactive.0, inactive.1, GroupIcon::ReceiveOff)
            } else {
                (receive.0, receive.1, GroupIcon::ReceiveOn)
            };
            return (fg, bg, receive.0, receive.1, icon);
        }
        let (fg, bg, icon) = if self.broadcast == Broadcast::All {
            (receive.0, receive.1, GroupIcon::ReceiveOn)
        } else {
            (inactive.0, inactive.1, GroupIcon::ReceiveOff)
        };
        (fg, bg, inactive.0, inactive.1, icon)
    }

    fn titlebar_ui(&mut self, ui: &mut egui::Ui, cfg: &Config, id: TermId, rect: Rect) {
        let (tfg, tbg, gfg, gbg, icon) = self.title_colors(cfg, id);
        let font = self.title_font(cfg);
        let Some(t) = self.terminals.get(&id) else { return };
        let editing_group = matches!(&self.editing, Some(Edit::Group { id: e, .. }) if *e == id);
        let editing_title = matches!(&self.editing, Some(Edit::Title { id: e, .. }) if *e == id);
        let group = t.group.clone();
        let label_w = if editing_group {
            130.0
        } else {
            group.as_ref().map_or(0.0, |g| ui.fonts(|f| f.layout_no_wrap(g.clone(), font.clone(), gfg).size().x) + 4.0)
        };
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, tbg);
        let ebox = Rect::from_min_size(rect.min, vec2(20.0 + label_w, rect.height()));
        painter.rect_filled(ebox, 0.0, gbg);
        icons::group_icon(&painter, Rect::from_min_size(pos2(ebox.min.x + 2.0, rect.center().y - 8.0), vec2(16.0, 16.0)), icon);
        if let (Some(g), false) = (&group, editing_group) {
            painter.text(pos2(ebox.min.x + 20.0, rect.center().y), Align2::LEFT_CENTER, g, font.clone(), gfg);
        }
        painter.vline(ebox.max.x + 0.5, rect.y_range(), Stroke::new(1.0_f32, Color32::from_black_alpha(45)));
        let bell = t.bell_icon_until.is_some_and(|b| b > Instant::now());
        let label_rect = Rect::from_min_max(pos2(ebox.max.x + 1.0, rect.min.y), pos2(rect.max.x - if bell { 20.0 } else { 0.0 }, rect.max.y));
        if !editing_title {
            let mut text = String::new();
            if t.held {
                text.push_str("[INACTIVE: Right-Click for Relaunch option] ");
            }
            text.push_str(&t.display_title());
            if !cfg.global.title_hide_sizetext {
                text.push_str(&format!(" {}x{}", t.size.cols, t.size.rows));
            }
            let galley = elided(ui, &text, font.clone(), tfg, label_rect.width() - 8.0);
            painter.galley(label_rect.center() - galley.size() / 2.0, galley, tfg);
        }
        if bell {
            icons::bell(&painter, Rect::from_min_size(pos2(rect.max.x - 18.0, rect.center().y - 8.0), vec2(16.0, 16.0)));
        }

        let resp = ui.interact(rect, Id::new(("title", id)), CLICK_DRAG);
        if resp.drag_started() {
            egui::DragAndDrop::set_payload(ui.ctx(), DragTerm(id));
        }
        if egui::DragAndDrop::payload::<DragTerm>(ui.ctx()).is_some_and(|p| p.0 == id) {
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        }
        if resp.clicked() {
            self.cmds.push(Cmd::Focus(id));
        }
        if resp.double_clicked() && resp.interact_pointer_pos().is_some_and(|p| label_rect.contains(p)) {
            self.cmds.push(Cmd::EditTitle(id));
        }
        let gresp = ui.interact(ebox, Id::new(("tgroup", id)), CLICK);
        let popup_id = Id::new(("group_popup", id));
        if gresp.clicked() {
            self.cmds.push(Cmd::Focus(id));
            ui.memory_mut(|m| m.toggle_popup(popup_id));
        }
        let mut picked = None;
        let mut shown = false;
        let theme = self.theme.clone();
        let this: &Self = self;
        egui::popup_below_widget(ui, popup_id, &gresp, egui::PopupCloseBehavior::CloseOnClickOutside, |ui| {
            shown = true;
            let entries = this.group_entries(id);
            picked = menu::show(ui, &theme, &entries);
        });
        self.menu_shown |= shown;
        if let Some(c) = picked {
            ui.memory_mut(|m| m.close_popup());
            self.cmds.push(c);
        }
        if editing_group {
            self.inline_edit(ui, Rect::from_min_size(pos2(ebox.min.x + 20.0, rect.min.y + 1.0), vec2(label_w, rect.height() - 2.0)));
        }
        if editing_title {
            self.inline_edit(ui, label_rect.shrink2(vec2(4.0, 1.0)));
        }
    }

    fn body_ui(&mut self, ui: &mut egui::Ui, cfg: &Config, id: TermId, body: Rect, focused: bool) {
        let Some(t) = self.terminals.get(&id) else { return };
        let prof = cfg.profile(&t.profile);
        let font = self.font_for(cfg, &t.profile, t.font_size);
        let ppp = ui.ctx().pixels_per_point();
        let (cw, ch) = ui.fonts(|f| crate::render::cell_metrics(f, &font, ppp, prof.line_height));
        let search_h = if t.search.is_some() { (self.ui_px + 22.0).round() } else { 0.0 };
        let term_rect = Rect::from_min_max(body.min, pos2(body.max.x, body.max.y - search_h));
        let sb_pos = if t.scrollbar { prof.scrollbar_position } else { ScrollbarPosition::Hidden };
        let (vte_rect, sb_rect) = split_scrollbar(term_rect, sb_pos);
        let grid_rect = inner_grid(vte_rect, prof.padding, ppp);
        let TermSize { cols, rows } = fit_grid(grid_rect, (cw, ch));
        let base_bg = t.colors.map(|c| c.0).unwrap_or(t.palette.colors[257]);
        let bg = t.term.lock().colors()[NamedColor::Background].map_or(base_bg, |c| Color32::from_rgb(c.r, c.g, c.b));
        let alpha = (prof.background_darkness * 255.0).round() as u8;
        let copy_on_sel = prof.copy_on_selection;
        let fg_dim = if focused { 1.0 } else { cfg.global.inactive_color_offset };
        if let Some(t) = self.terminals.get_mut(&id) {
            t.resize(TermSize { cols, rows }, cell_px((cw, ch), ppp));
        }

        let painter = ui.painter_at(vte_rect);
        painter.rect_filled(vte_rect, 0.0, Color32::from_rgba_unmultiplied(bg.r(), bg.g(), bg.b(), alpha));

        let mut resp = ui.interact(vte_rect, Id::new(("term", id)), CLICK_DRAG);
        let geo = Geo { grid: grid_rect, cw, ch, cols, rows };
        let hover_url = self.mouse_ui(ui, cfg, id, vte_rect, term_rect, &geo, copy_on_sel);

        let Some(t) = self.terminals.get(&id) else { return };
        let mode = *t.term.lock().mode();
        let (shift, ctrl) = ui.input(|i| (i.modifiers.shift, i.modifiers.ctrl));
        if resp.context_menu_opened() || (!ctrl && (!mode.intersects(TermMode::MOUSE_MODE) || shift)) {
            if resp.secondary_clicked() {
                self.menu_url = self.url_under_pointer(ui, id, &geo);
            }
            let mut picked = None;
            let mut shown = false;
            let theme = self.theme.clone();
            let this: &Self = self;
            // context_menu would register the widget again as focusable
            resp.sense = Sense::click_and_drag();
            resp.context_menu(|ui| {
                shown = true;
                let entries = this.context_entries(cfg, id, this.menu_url.clone());
                picked = menu::show(ui, &theme, &entries);
            });
            self.menu_shown |= shown;
            if let Some(c) = picked {
                self.cmds.push(c);
            }
        }

        let Some(t) = self.terminals.get(&id) else { return };
        let pal = t.active_palette();
        let (history, offset, cursor_rect, (pre_fg, pre_bg)) = {
            let term = t.term.lock();
            let params = RenderParams {
                origin: grid_rect.min,
                cell_w: cw,
                cell_h: ch,
                font: &font,
                focused: focused && self.focused_window,
                cursor_on: self.cursor_on || !focused,
                url: hover_url.as_ref().map(|u| (u.1, u.2)),
                fg_dim,
            };
            draw_grid(&painter, &term, &pal, &params, self.glyphs.entry(font.family.clone()).or_default());
            let cur = term.grid().cursor.point;
            let vline = cur.line.0 + term.grid().display_offset() as i32;
            let cursor_rect = (vline >= 0 && (vline as usize) < rows)
                .then(|| Rect::from_min_size(pos2(grid_rect.min.x + cur.column.0 as f32 * cw, grid_rect.min.y + vline as f32 * ch), vec2(cw, ch)));
            let colors = (pal.resolve_index(term.colors(), NamedColor::Foreground as usize), pal.resolve_index(term.colors(), NamedColor::Background as usize));
            (term.grid().history_size(), term.grid().display_offset(), cursor_rect, colors)
        };
        if t.bell_until.is_some_and(|b| b > Instant::now()) {
            painter.rect_filled(vte_rect, 0.0, Color32::from_white_alpha(50));
        }
        let searching = t.search.is_some();
        if let (true, Some(r)) = (focused && self.focused_window, cursor_rect) {
            if !ui.ctx().wants_keyboard_input() {
                self.update_ime_area(r, ppp);
            }
            if let Some(text) = &self.preedit {
                let galley = ui.fonts(|f| f.layout_no_wrap(text.clone(), font.clone(), pre_fg));
                let area = Rect::from_min_size(r.min, vec2(galley.size().x.max(cw), ch));
                painter.rect_filled(area, 0.0, pre_bg);
                painter.galley(area.min, galley, pre_fg);
                painter.hline(area.x_range(), area.max.y - 1.0, Stroke::new(1.0_f32, pre_fg));
            }
        }
        if sb_pos != ScrollbarPosition::Hidden {
            self.scrollbar_ui(ui, id, sb_rect, history, offset, rows);
        }
        if searching {
            self.search_ui(ui, id, Rect::from_min_max(pos2(body.min.x, body.max.y - search_h), body.max));
        }
    }

    /// Place the IME candidate window at the terminal cursor.
    fn update_ime_area(&mut self, r: Rect, ppp: f32) {
        let area = (
            (r.min.x * ppp).round() as i32,
            (r.min.y * ppp).round() as i32,
            (r.width() * ppp).round().max(1.0) as u32,
            (r.height() * ppp).round().max(1.0) as u32,
        );
        if self.ime_area != Some(area) {
            self.ime_area = Some(area);
            self.window.set_ime_cursor_area(winit::dpi::PhysicalPosition::new(area.0, area.1), winit::dpi::PhysicalSize::new(area.2, area.3));
        }
    }

    fn scrollbar_ui(&mut self, ui: &mut egui::Ui, id: TermId, rect: Rect, history: usize, offset: usize, rows: usize) {
        let t = self.theme.clone();
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, t.trough);
        let edge = if rect.min.x <= self.central.min.x + 0.5 || self.leaf_rects.iter().any(|(_, r)| (r.min.x - rect.min.x).abs() < 0.5) {
            rect.max.x - 0.5
        } else {
            rect.min.x + 0.5
        };
        painter.vline(edge, rect.y_range(), Stroke::new(1.0_f32, t.borders));
        let resp = ui.interact(rect, Id::new(("sb", id)), CLICK_DRAG);
        let track = rect.shrink2(vec2(3.0, 3.0));
        let total = (history + rows) as f32;
        let h = track.height();
        let thumb_h = (rows as f32 / total * h).clamp(40.0_f32.min(h), h);
        let top_line = (history - offset.min(history)) as f32;
        let frac = if history == 0 { 0.0 } else { top_line / history as f32 };
        let thumb_y = track.min.y + frac * (h - thumb_h);
        let thumb = Rect::from_min_size(pos2(track.center().x - 4.0, thumb_y), vec2(8.0, thumb_h));
        let color = if resp.hovered() || resp.dragged() { t.slider_hover } else { t.slider };
        painter.rect_filled(thumb, 4.0, color);
        if history > 0 && (resp.dragged() || resp.clicked()) {
            if let Some(p) = resp.interact_pointer_pos() {
                let f = ((p.y - track.min.y - thumb_h / 2.0) / (h - thumb_h).max(1.0)).clamp(0.0, 1.0);
                let new_offset = ((1.0 - f) * history as f32).round() as i32;
                let delta = new_offset - offset as i32;
                if delta != 0 {
                    if let Some(t) = self.terminals.get(&id) {
                        t.term.lock().scroll_display(Scroll::Delta(delta));
                    }
                }
            }
        }
    }

    fn search_ui(&mut self, ui: &mut egui::Ui, id: TermId, bar: Rect) {
        let theme = self.theme.clone();
        ui.painter().rect_filled(bar, 0.0, theme.bg);
        let mut close = false;
        let mut go: Option<Direction> = None;
        let close_rect = Rect::from_center_size(pos2(bar.max.x - 12.0, bar.center().y), vec2(24.0, 24.0));
        let tools = Rect::from_min_max(bar.min + vec2(0.0, 3.0), pos2(close_rect.min.x, bar.max.y - 3.0));
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(tools), |ui| {
            ui.set_clip_rect(tools.intersect(ui.clip_rect()));
            ui.horizontal_centered(|ui| {
                let Some(st) = self.terminals.get_mut(&id).and_then(|t| t.search.as_mut()) else { return };
                ui.add_space(10.0);
                ui.label("Search:");
                ui.add_space(5.0);
                let w = (ui.available_width() - st.tools).max(80.0);
                let mut edit = egui::TextEdit::singleline(&mut st.query).desired_width(w);
                if st.error {
                    edit = edit.text_color(theme.error);
                }
                let r = ui.add(edit);
                if st.focus_request {
                    r.request_focus();
                    st.focus_request = false;
                }
                if r.changed() {
                    st.current = None;
                    st.searched = false;
                    st.error = false;
                }
                let (enter, shift, esc) = ui.input(|i| (i.key_pressed(egui::Key::Enter), i.modifiers.shift, i.key_pressed(egui::Key::Escape)));
                if r.lost_focus() && enter {
                    if shift {
                        go = Some(if st.invert { Direction::Right } else { Direction::Left });
                    } else {
                        go = Some(if st.invert { Direction::Left } else { Direction::Right });
                    }
                    r.request_focus();
                }
                if esc && (r.has_focus() || r.lost_focus()) {
                    close = true;
                }
                let ready = st.searched && !st.error;
                let (back, fwd) = if st.invert { (Direction::Right, Direction::Left) } else { (Direction::Left, Direction::Right) };
                let prev = ui.add_enabled(ready, egui::Button::new("Prev"));
                if prev.clicked() {
                    go = Some(back);
                }
                let next = ui.add_enabled(ready, egui::Button::new("Next"));
                if next.clicked() {
                    go = Some(fwd);
                }
                let wrap = ui.checkbox(&mut st.wrap, "Wrap");
                let case = ui.checkbox(&mut st.case_sensitive, "Match Case");
                if case.changed() {
                    st.current = None;
                }
                let invert = ui.checkbox(&mut st.invert, "Invert Search");
                let used = invert.rect.max.x - r.rect.min.x - w + 4.0;
                if (used - st.tools).abs() > 0.5 {
                    st.tools = used;
                    ui.ctx().request_repaint();
                }
                // Enter must repeat the search, not run the shell's command line
                let pressed = ui.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| bar.contains(p)));
                if pressed || [prev, next, wrap, case, invert].iter().any(|b| b.clicked()) {
                    r.request_focus();
                }
            });
        });
        let cresp = ui.interact(close_rect, Id::new(("close search", id)), Sense::click());
        if cresp.hovered() {
            ui.painter().rect_filled(close_rect, 5.0, Color32::from_black_alpha(20));
        }
        icons::close(ui.painter(), Rect::from_center_size(close_rect.center(), vec2(16.0, 16.0)), theme.fg);
        close |= cresp.on_hover_text("Close Search bar").clicked();
        if let Some(dir) = go {
            self.search_step(id, dir);
        }
        if close {
            if let Some(t) = self.terminals.get_mut(&id) {
                t.search = None;
                t.term.lock().selection = None;
            }
        }
    }

    fn search_step(&mut self, id: TermId, dir: Direction) {
        let Some(t) = self.terminals.get_mut(&id) else { return };
        let Some(st) = t.search.as_mut() else { return };
        if st.query.is_empty() || st.query.len() > 1024 {
            return;
        }
        let mut rs = match RegexSearch::new(&search_pattern(&st.query, st.case_sensitive)) {
            Ok(r) => r,
            Err(e) => {
                log::debug!("invalid search regex: {e}");
                st.error = true;
                st.searched = false;
                return;
            }
        };
        st.error = false;
        st.searched = true;
        let mut term = t.term.lock();
        // the selection moves with new output, so continue from it
        let selected = term.selection.as_ref().and_then(|s| s.to_range(&*term));
        st.current = st.current.and(selected).map(|r| (r.start, r.end));
        let origin = match (st.current, dir) {
            (Some((s, _)), Direction::Left) => s.sub(&*term, Boundary::Grid, 1),
            (Some((_, e)), Direction::Right) => e.add(&*term, Boundary::Grid, 1),
            (None, Direction::Left) => {
                let offset = term.grid().display_offset() as i32;
                Point::new(Line(term.screen_lines() as i32 - 1 - offset), term.last_column())
            }
            (None, Direction::Right) => {
                let offset = term.grid().display_offset() as i32;
                Point::new(Line(-offset), Column(0))
            }
        };
        let side = if dir == Direction::Left { Side::Right } else { Side::Left };
        if let Some(m) = term.search_next(&mut rs, origin, dir, side, None) {
            let (s, e) = (*m.start(), *m.end());
            let wrapped = match (st.current, dir) {
                (Some((cs, _)), Direction::Right) => s <= cs,
                (Some((cs, _)), Direction::Left) => s >= cs,
                _ => false,
            };
            if wrapped && !st.wrap {
                return;
            }
            let mut sel = Selection::new(SelectionType::Simple, s, Side::Left);
            sel.update(e, Side::Right);
            term.selection = Some(sel);
            term.scroll_to_point(s);
            st.current = Some((s, e));
        }
    }

    fn context_entries(&self, cfg: &Config, id: TermId, url: Option<String>) -> Vec<Entry<Cmd>> {
        let k = &cfg.keymap;
        let acc = |a: Action| k.menu_accel(a);
        let act = |label: &str, a: Action| Entry::item(label, Cmd::FocusAction(id, a)).accel(acc(a));
        let Some(t) = self.terminals.get(&id) else { return Vec::new() };
        let ti = self.tab_of(id).unwrap_or(self.active);
        let zoomed = self.tabs.get(ti).is_some_and(|t| t.zoom.is_some());
        let has_sel = t.term.lock().selection.as_ref().is_some_and(|s| !s.is_empty());
        let mut m = Vec::new();
        if let Some(u) = url {
            let email = u.starts_with("mailto:");
            m.push(Entry::item(if email { "Send email to..." } else { "Open link" }, Cmd::OpenUrl(u.clone())));
            m.push(Entry::item(if email { "Copy email address" } else { "Copy address" }, Cmd::CopyText(u.trim_start_matches("mailto:").to_string())));
            m.push(Entry::Sep);
        }
        m.push(act("Copy", Action::Copy).enabled(has_sel));
        m.push(act("Paste", Action::Paste));
        m.push(Entry::Sep);
        m.push(act("Set Window Title", Action::EditWindowTitle));
        if !zoomed {
            m.push(act("Split Auto", Action::SplitAuto));
            m.push(Entry::item("Split Horizontally", Cmd::Split(id, Orientation::Horizontal)).accel(acc(Action::SplitHoriz)).icon(Icon::SplitH));
            m.push(Entry::item("Split Vertically", Cmd::Split(id, Orientation::Vertical)).accel(acc(Action::SplitVert)).icon(Icon::SplitV));
            m.push(act("Open Tab", Action::NewTab));
            if self.tabs.len() > 1 {
                m.push(act("Detach Tab", Action::DetachTab));
            }
            m.push(Entry::Sep);
        }
        m.push(Entry::item("Close", Cmd::Close(id)).accel(acc(Action::CloseTerm)));
        m.push(Entry::Sep);
        if !zoomed {
            m.push(Entry::item("Zoom terminal", Cmd::FocusAction(id, Action::Zoom)));
            m.push(Entry::item("Maximize terminal", Cmd::FocusAction(id, Action::Maximise)));
        } else {
            m.push(Entry::item("Restore all terminals", Cmd::FocusAction(id, Action::Unzoom)));
        }
        m.push(Entry::Sep);
        if !cfg.profile(&t.profile).show_titlebar {
            m.push(Entry::Sub { label: "Grouping".into(), items: self.group_entries(id) });
            m.push(Entry::Sep);
        }
        if t.held {
            m.push(Entry::item("Relaunch Command", Cmd::Relaunch(id)));
            m.push(Entry::Sep);
        }
        m.push(Entry::item("Read only", Cmd::ReadOnly(id)).icon(Icon::Check(t.read_only)).accel(acc(Action::ToggleReadonly)));
        m.push(Entry::item("Show scrollbar", Cmd::ToggleScrollbar(id)).icon(Icon::Check(t.scrollbar)).accel(acc(Action::ToggleScrollbar)));
        m.push(act("Preferences", Action::Preferences));
        let mut colors: Vec<Entry<Cmd>> = COLOR_THEMES
            .iter()
            .map(|(n, b, f)| Entry::item(*n, Cmd::SetColors(id, Some((hex_color(b, Color32::BLACK), hex_color(f, Color32::WHITE))))))
            .collect();
        colors.push(Entry::Sep);
        let (cbg, cfg_fg) = t.colors.unwrap_or((t.palette.colors[257], t.palette.colors[256]));
        colors.push(Entry::item("Custom...", Cmd::Dialog(Dialog::CustomColors { id, bg: cbg, fg: cfg_fg })));
        m.push(Entry::Sub { label: "Colors".into(), items: colors });
        let mut profiles = cfg.profile_names();
        profiles.sort_by_key(|p| p.to_lowercase());
        if profiles.len() > 1 {
            let items = profiles
                .iter()
                .map(|p| {
                    let label = if p == "default" { "Default".to_string() } else { p.clone() };
                    Entry::item(label, Cmd::SetProfile(id, p.clone())).icon(Icon::Radio(*p == t.profile))
                })
                .collect();
            m.push(Entry::Sub { label: "Profiles".into(), items });
        }
        let mut layouts: Vec<Entry<Cmd>> = vec![Entry::item("default", Cmd::LaunchLayout("default".into()))];
        layouts.extend(cfg.layouts.keys().filter(|l| *l != "default").map(|l| Entry::item(l.clone(), Cmd::LaunchLayout(l.clone()))));
        m.push(Entry::Sub { label: "Layouts...".into(), items: layouts });
        m.push(Entry::Sep);
        let mut cmds: Vec<Entry<Cmd>> = cfg
            .global
            .custom_commands
            .iter()
            .filter(|c| c.enabled)
            .map(|c| Entry::item(c.name.clone(), Cmd::RunCustom(id, c.command.clone())))
            .collect();
        if !cmds.is_empty() {
            cmds.push(Entry::Sep);
        }
        cmds.push(Entry::item("Preferences", Cmd::FocusAction(id, Action::Preferences)));
        m.push(Entry::Sub { label: "Custom Commands".into(), items: cmds });
        m.push(Entry::item("Watch for activity", Cmd::ToggleWatchActivity(id)).icon(Icon::Check(t.watch_activity)));
        m.push(Entry::item("Watch for silence", Cmd::ToggleWatchSilence(id)).icon(Icon::Check(t.watch_silence)));
        m.push(Entry::item("Save scrollback to file", Cmd::SaveScrollback(id)));
        m
    }

    fn group_entries(&self, id: TermId) -> Vec<Entry<Cmd>> {
        let groups = self.groups();
        let mine = self.terminals.get(&id).and_then(|t| t.group.clone());
        let mut m = vec![Entry::item("New group...", Cmd::NewGroup(id))];
        if !groups.is_empty() {
            m.push(Entry::item("None", Cmd::SetGroup(id, None)).icon(Icon::Radio(mine.is_none())));
            for g in &groups {
                m.push(Entry::item(g.clone(), Cmd::SetGroup(id, Some(g.clone()))).icon(Icon::Radio(mine.as_ref() == Some(g))));
            }
        }
        if mine.is_some() || !groups.is_empty() {
            m.push(Entry::Sep);
        }
        if let Some(g) = &mine {
            m.push(Entry::item(format!("Remove group {g}"), Cmd::RemoveGroup(g.clone())));
        }
        m.push(Entry::item("Group all in window", Cmd::FocusAction(id, Action::GroupWin)));
        if !groups.is_empty() {
            m.push(Entry::item("Ungroup all in window", Cmd::FocusAction(id, Action::UngroupWin)));
        }
        if self.tabs.len() > 1 {
            m.push(Entry::item("Group all in tab", Cmd::FocusAction(id, Action::GroupTab)));
            if !groups.is_empty() {
                m.push(Entry::item("Ungroup all in tab", Cmd::FocusAction(id, Action::UngroupTab)));
            }
        }
        if !groups.is_empty() {
            m.push(Entry::item("Remove all groups", Cmd::RemoveAllGroups));
        }
        if let Some(g) = &mine {
            m.push(Entry::Sep);
            m.push(Entry::item(format!("Close group {g}"), Cmd::CloseGroup(g.clone())));
        }
        m.push(Entry::Sep);
        for (b, label) in [(Broadcast::All, "Broadcast all"), (Broadcast::Group, "Broadcast group"), (Broadcast::Off, "Broadcast off")] {
            m.push(Entry::item(label, Cmd::Broadcast(b)).icon(Icon::Radio(self.broadcast == b)));
        }
        m.push(Entry::Sep);
        m.push(Entry::item("Split to this group", Cmd::ToggleSplitToGroup).icon(Icon::Check(self.split_to_group)));
        m.push(Entry::item("Autoclean groups", Cmd::ToggleAutoclean).icon(Icon::Check(self.autoclean)));
        m.push(Entry::Sep);
        m.push(Entry::item("Insert terminal number", Cmd::FocusAction(id, Action::InsertNumber)));
        m.push(Entry::item("Insert zero padded terminal number", Cmd::FocusAction(id, Action::InsertPadded)));
        m.push(Entry::item("Insert terminal name", Cmd::InsertName(id)));
        m
    }

    fn url_under_pointer(&self, ui: &egui::Ui, id: TermId, geo: &Geo) -> Option<String> {
        let pos = ui.ctx().pointer_latest_pos()?;
        if !geo.grid.contains(pos) {
            return None;
        }
        let (col, vl, _) = geo.cell(pos);
        let t = self.terminals.get(&id)?;
        let term = t.term.lock();
        url_at(&term, vl, col).map(|u| u.0)
    }

    #[allow(clippy::too_many_arguments)]
    fn mouse_ui(&mut self, ui: &mut egui::Ui, cfg: &Config, id: TermId, body: Rect, wheel_area: Rect, geo: &Geo, copy_on_sel: bool) -> Option<UrlMatch> {
        let (events, mods, hover, primary_down) = ui.input(|i| (i.events.clone(), i.modifiers, i.pointer.hover_pos(), i.pointer.primary_down()));
        let layer = ui.layer_id();
        let ctx = ui.ctx().clone();
        let on_top = |p: Pos2| ctx.layer_id_at(p).is_none_or(|l| l == layer);
        let grab = self.grab_rects.clone();
        let free = |p: Pos2| on_top(p) && !grab.iter().any(|r| r.contains(p));
        let send = |t: &Terminal, bytes: Vec<u8>| {
            if !t.read_only && !bytes.is_empty() {
                t.write(bytes);
            }
        };
        let inside = hover.is_some_and(|p| body.contains(p) && free(p));
        let in_wheel = hover.is_some_and(|p| wheel_area.contains(p) && on_top(p));
        if inside && self.pointer_hidden {
            ui.ctx().set_cursor_icon(CursorIcon::None);
        }
        let is_focused = self.focused() == Some(id);
        let follow = cfg.global.focus == FocusMode::Mouse && self.dialog.is_none() && self.editing.is_none() && !primary_down;
        let moved = events.iter().any(|e| matches!(e, egui::Event::PointerMoved(_)));
        if !inside && self.mouse.entered == Some(id) {
            self.mouse.entered = None;
        }
        if follow && inside && moved && self.mouse.entered != Some(id) {
            self.mouse.entered = Some(id);
            if !is_focused {
                self.cmds.push(Cmd::Focus(id));
            }
        }
        let t = self.terminals.get_mut(&id)?;
        let mode = *t.term.lock().mode();
        let mouse_mode = mode.intersects(TermMode::MOUSE_MODE) && !mods.shift;
        let link_mod = mods.ctrl || mods.command || cfg.global.link_single_click;
        let mut hover_url = None;

        if inside && link_mod {
            if let Some(p) = hover {
                if geo.grid.contains(p) {
                    let (col, vl, _) = geo.cell(p);
                    let term = t.term.lock();
                    hover_url = url_at(&term, vl, col);
                    if hover_url.is_some() {
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    }
                }
            }
        } else if inside && !mouse_mode && !self.pointer_hidden {
            ui.ctx().set_cursor_icon(CursorIcon::Text);
        }

        for ev in &events {
            match ev {
                egui::Event::PointerButton { pos, button, pressed, modifiers } => {
                    let code = match button {
                        egui::PointerButton::Primary => 0,
                        egui::PointerButton::Middle => 1,
                        egui::PointerButton::Secondary => 2,
                        _ => continue,
                    };
                    let reported = self.mouse.report.contains(&(id, code));
                    // a release belongs to the terminal that got the press; a press outside a menu only closes it
                    let mine = if *pressed {
                        !self.menu_open && body.contains(*pos) && free(*pos)
                    } else {
                        reported || (code == 0 && self.mouse.selecting == Some(id))
                    };
                    if !mine {
                        continue;
                    }
                    if *pressed && !is_focused {
                        self.cmds.push(Cmd::Focus(id));
                    }
                    let (col, vl, side) = geo.cell(*pos);
                    if *pressed && *button == egui::PointerButton::Primary {
                        if let Some((u, ..)) = &hover_url {
                            self.cmds.push(Cmd::OpenUrl(u.clone()));
                            continue;
                        }
                    }
                    let mouse_mode = mode.intersects(TermMode::MOUSE_MODE);
                    let to_app = if *pressed { mouse_mode && !modifiers.shift } else { reported };
                    if to_app {
                        self.mouse.report.retain(|r| *r != (id, code));
                        if *pressed {
                            self.mouse.report.push((id, code));
                        }
                        if mouse_mode {
                            send(t, mouse_report(mode, code, col, vl, *pressed, false, *modifiers));
                        }
                        continue;
                    }
                    match (button, pressed) {
                        (egui::PointerButton::Primary, true) => {
                            let mut term = t.term.lock();
                            let offset = term.grid().display_offset() as i32;
                            let point = Point::new(Line(vl as i32 - offset), Column(col));
                            let now = Instant::now();
                            let repeat = matches!(self.mouse.last_click, Some((at, tid, p)) if tid == id && p == point && now.duration_since(at) < Duration::from_millis(400));
                            self.mouse.clicks = if repeat { self.mouse.clicks % 3 + 1 } else { 1 };
                            self.mouse.last_click = Some((now, id, point));
                            if modifiers.shift && term.selection.is_some() {
                                if let Some(sel) = term.selection.as_mut() {
                                    sel.update(point, side);
                                }
                            } else {
                                let ty = match self.mouse.clicks {
                                    2 => SelectionType::Semantic,
                                    3 => SelectionType::Lines,
                                    _ if modifiers.alt => SelectionType::Block,
                                    _ => SelectionType::Simple,
                                };
                                term.selection = Some(Selection::new(ty, point, side));
                            }
                            self.mouse.selecting = Some(id);
                        }
                        (egui::PointerButton::Primary, false) => {
                            if self.mouse.selecting == Some(id) {
                                self.mouse.selecting = None;
                                let text = {
                                    let mut term = t.term.lock();
                                    if term.selection.as_ref().is_some_and(|s| s.is_empty()) {
                                        term.selection = None;
                                    }
                                    term.selection_to_string()
                                };
                                if let Some(s) = text.filter(|s| !s.is_empty()) {
                                    self.clip.borrow_mut().set_primary(s.clone());
                                    if copy_on_sel {
                                        self.clip.borrow_mut().set(s);
                                    }
                                }
                            }
                        }
                        (egui::PointerButton::Middle, true) => self.cmds.push(Cmd::PastePrimary(id)),
                        _ => {}
                    }
                }
                egui::Event::PointerMoved(pos) => {
                    if self.mouse.selecting == Some(id) {
                        let mut term = t.term.lock();
                        let (col, vl, side) = geo.cell(*pos);
                        let offset = term.grid().display_offset() as i32;
                        let point = Point::new(Line(vl as i32 - offset), Column(col));
                        if let Some(sel) = term.selection.as_mut() {
                            sel.update(point, side);
                        }
                        continue;
                    }
                    let dragging = self.mouse.report.iter().rev().find(|(r, _)| *r == id).map(|(_, b)| *b);
                    let idle = self.mouse.report.is_empty() && self.mouse.selecting.is_none();
                    if dragging.is_some() || (idle && mouse_mode && body.contains(*pos) && free(*pos)) {
                        let report = mode.contains(TermMode::MOUSE_MOTION) || (mode.contains(TermMode::MOUSE_DRAG) && dragging.is_some());
                        if report {
                            let (col, vl, _) = geo.cell(*pos);
                            if self.mouse.last_cell != Some((id, col, vl)) {
                                self.mouse.last_cell = Some((id, col, vl));
                                send(t, mouse_report(mode, dragging.unwrap_or(3), col, vl, true, true, mods));
                            }
                        }
                    }
                }
                egui::Event::MouseWheel { unit, delta, modifiers } => {
                    if !in_wheel {
                        continue;
                    }
                    if (modifiers.ctrl || modifiers.command) && !mode.intersects(TermMode::MOUSE_MODE) {
                        let notch = match unit {
                            egui::MouseWheelUnit::Point => delta.y / 50.0,
                            _ => delta.y,
                        };
                        t.scroll_accum += notch;
                        let n = t.scroll_accum.trunc() as i32;
                        if n != 0 {
                            t.scroll_accum -= n as f32;
                            let a = if n > 0 { Action::ZoomIn } else { Action::ZoomOut };
                            for _ in 0..n.unsigned_abs().min(10) {
                                self.cmds.push(Cmd::FocusAction(id, a));
                            }
                        }
                        continue;
                    }
                    let mouse_mode = mode.intersects(TermMode::MOUSE_MODE) && !modifiers.shift;
                    let lines = match unit {
                        egui::MouseWheelUnit::Line if mouse_mode => delta.y,
                        egui::MouseWheelUnit::Line => delta.y * 3.0,
                        egui::MouseWheelUnit::Point => delta.y / geo.ch,
                        egui::MouseWheelUnit::Page => delta.y * geo.rows as f32,
                    };
                    t.scroll_accum += lines;
                    let n = t.scroll_accum.trunc() as i32;
                    if n == 0 {
                        continue;
                    }
                    t.scroll_accum -= n as f32;
                    if mouse_mode {
                        let (col, vl, _) = hover.map(|p| geo.cell(p)).unwrap_or((0, 0, Side::Left));
                        let code = if n > 0 { 64 } else { 65 };
                        for _ in 0..n.unsigned_abs().min(20) {
                            send(t, mouse_report(mode, code, col, vl, true, false, *modifiers));
                        }
                    } else if mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) && !modifiers.shift {
                        let app = mode.contains(TermMode::APP_CURSOR);
                        let seq: &[u8] = match (n > 0, app) {
                            (true, true) => b"\x1bOA",
                            (true, false) => b"\x1b[A",
                            (false, true) => b"\x1bOB",
                            (false, false) => b"\x1b[B",
                        };
                        let mut bytes = Vec::new();
                        for _ in 0..n.unsigned_abs().min(50) {
                            bytes.extend_from_slice(seq);
                        }
                        send(t, bytes);
                    } else {
                        t.term.lock().scroll_display(Scroll::Delta(n));
                    }
                }
                _ => {}
            }
        }
        if self.mouse.selecting == Some(id) && primary_down {
            if let Some(p) = ui.ctx().pointer_latest_pos() {
                let dist = if p.y < geo.grid.min.y {
                    geo.grid.min.y - p.y
                } else if p.y > geo.grid.max.y {
                    geo.grid.max.y - p.y
                } else {
                    0.0
                };
                if dist != 0.0 {
                    let now = Instant::now();
                    if self.mouse.next_scroll.is_none_or(|at| now >= at) {
                        self.mouse.next_scroll = Some(now + AUTOSCROLL);
                        let lines = ((dist.abs() / geo.ch) as i32 + 1).min(10) * dist.signum() as i32;
                        let mut term = t.term.lock();
                        term.scroll_display(Scroll::Delta(lines));
                        let (col, vl, side) = geo.cell(p);
                        let offset = term.grid().display_offset() as i32;
                        if let Some(sel) = term.selection.as_mut() {
                            sel.update(Point::new(Line(vl as i32 - offset), Column(col)), side);
                        }
                    }
                    ui.ctx().request_repaint_after(AUTOSCROLL);
                }
            }
        }
        hover_url
    }

    fn dialog_ui(&mut self, ctx: &egui::Context, cfg: &Config, d: &mut Dialog) -> bool {
        let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let mut keep = !esc;
        let frame = self.dialog_frame();
        match d {
            Dialog::RenameWindow { text, focus } => {
                if let Some(res) = text_dialog(ctx, frame, "Rename Window", "Enter a new title for the Terminator window...", text, focus) {
                    if let Some(v) = res {
                        self.title_override = sanitize_title(&v);
                    }
                    keep = false;
                }
            }
            Dialog::LayoutLauncher { selected } => {
                let mut names = vec!["default".to_string()];
                names.extend(cfg.layouts.keys().filter(|l| *l != "default").cloned());
                let mut open = true;
                egui::Window::new("Terminator Layout Launcher")
                    .frame(frame)
                    .open(&mut open)
                    .collapsible(false)
                    .resizable(false)
                    .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ctx, |ui| {
                        egui::Frame::none().fill(self.theme.base).stroke(Stroke::new(1.0_f32, self.theme.borders)).show(ui, |ui| {
                            ui.set_min_size(vec2(260.0, 200.0));
                            egui::ScrollArea::vertical().show(ui, |ui| {
                                for n in &names {
                                    let sel = selected.as_ref() == Some(n);
                                    let r = ui.selectable_label(sel, n);
                                    if r.clicked() {
                                        *selected = Some(n.clone());
                                    }
                                    if r.double_clicked() {
                                        self.cmds.push(Cmd::LaunchLayout(n.clone()));
                                    }
                                }
                            });
                        });
                        ui.add_space(6.0);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.add_enabled(selected.is_some(), egui::Button::new("Launch")).clicked() {
                                if let Some(n) = selected.clone() {
                                    self.cmds.push(Cmd::LaunchLayout(n));
                                }
                            }
                        });
                    });
                keep &= open;
            }
            Dialog::Help => {
                let mut open = true;
                egui::Window::new("Terminator Keybindings").frame(frame).open(&mut open).default_size([560.0, 480.0]).show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        egui::Grid::new("help").striped(true).num_columns(2).spacing([24.0, 4.0]).show(ui, |ui| {
                            for a in Action::ALL {
                                let keys = cfg.keymap.combos_for(*a);
                                if keys.is_empty() {
                                    continue;
                                }
                                ui.label(a.description());
                                ui.label(keys.join(", "));
                                ui.end_row();
                            }
                        });
                    });
                });
                keep &= open;
            }
            Dialog::ConfirmClose { target } => {
                let bold = self.bold_font((self.ui_px * 1.2).round());
                egui::Window::new("Close?")
                    .frame(frame)
                    .title_bar(true)
                    .collapsible(false)
                    .resizable(false)
                    .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ctx, |ui| {
                        let (big, desc) = match target {
                            CloseTarget::Window => (
                                "Close multiple terminals?",
                                "This window has several terminals open. Closing the window will also close all terminals within it.",
                            ),
                            CloseTarget::Tab(_) => (
                                "Close multiple terminals?",
                                "This tab has several terminals open. Closing the tab will also close all terminals within it.",
                            ),
                        };
                        ui.horizontal_top(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(48.0, 48.0), Sense::hover());
                            icons::warning(ui.painter(), r);
                            ui.add_space(6.0);
                            ui.vertical(|ui| {
                                ui.set_max_width(320.0);
                                ui.add_space(6.0);
                                ui.label(RichText::new(big).font(bold.clone()));
                                ui.add_space(6.0);
                                ui.add(egui::Label::new(desc).wrap());
                            });
                        });
                        ui.add_space(12.0);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Close Terminals").clicked() {
                                match target {
                                    CloseTarget::Window => self.should_close = true,
                                    CloseTarget::Tab(uid) => {
                                        if let Some(i) = self.tabs.iter().position(|t| t.uid == *uid) {
                                            self.close_tab(i);
                                        }
                                    }
                                }
                                keep = false;
                            }
                            if ui.button("Cancel").clicked() {
                                keep = false;
                            }
                        });
                    });
            }
            Dialog::CustomColors { id, bg, fg } => {
                egui::Window::new("Pick Terminal Colors")
                    .frame(frame)
                    .collapsible(false)
                    .resizable(false)
                    .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ctx, |ui| {
                        egui::Grid::new("pick").num_columns(2).spacing([18.0, 10.0]).show(ui, |ui| {
                            ui.label("Background:");
                            color_edit_button_srgba(ui, bg, Alpha::Opaque);
                            ui.end_row();
                            ui.label("Text:");
                            color_edit_button_srgba(ui, fg, Alpha::Opaque);
                            ui.end_row();
                        });
                        ui.add_space(8.0);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Apply").clicked() {
                                self.cmds.push(Cmd::SetColors(*id, Some((*bg, *fg))));
                                keep = false;
                            }
                            if ui.button("Cancel").clicked() {
                                keep = false;
                            }
                        });
                    });
            }
            Dialog::Preferences(st) => match prefs_ui(ctx, st, frame) {
                PrefsResult::Keep => {}
                PrefsResult::Close(c) => {
                    self.requests.extend(c.map(AppRequest::SaveConfig));
                    keep = false;
                }
                PrefsResult::Apply(c) => self.requests.push(AppRequest::SaveConfig(c)),
                PrefsResult::SaveLayout(name) => {
                    st.cfg.layouts.insert(name, self.layout_from_tabs());
                }
            },
        }
        keep
    }
}

fn tabs_shown(cfg: &Config, tabs: usize) -> bool {
    cfg.global.tab_position != TabPosition::Hidden && (tabs > 1 || cfg.global.always_show_tabs)
}

/// Split a pane into text area and scrollbar.
fn split_scrollbar(r: Rect, pos: ScrollbarPosition) -> (Rect, Rect) {
    let x = match pos {
        ScrollbarPosition::Right => r.max.x - SCROLLBAR_W,
        ScrollbarPosition::Left => r.min.x + SCROLLBAR_W,
        ScrollbarPosition::Hidden => return (r, Rect::NOTHING),
    };
    let left = Rect::from_min_max(r.min, pos2(x, r.max.y));
    let right = Rect::from_min_max(pos2(x, r.min.y), r.max);
    if pos == ScrollbarPosition::Right { (left, right) } else { (right, left) }
}

fn inner_grid(vte: Rect, padding: f32, ppp: f32) -> Rect {
    let inner = vte.shrink(padding);
    Rect::from_min_max(pos2(crate::render::snap(inner.min.x, ppp), crate::render::snap(inner.min.y, ppp)), inner.max)
}

fn fit_grid(grid: Rect, (cw, ch): (f32, f32)) -> TermSize {
    TermSize { cols: ((grid.width() / cw).floor() as usize).max(2), rows: ((grid.height() / ch).floor() as usize).max(1) }
}

fn cell_px((cw, ch): (f32, f32), ppp: f32) -> (u16, u16) {
    ((cw * ppp) as u16, (ch * ppp) as u16)
}

/// Area that drags a divider, a bit wider than the visible line.
fn grab_rect(h: &HandleInfo) -> Rect {
    h.handle.expand2(match h.orient {
        Orientation::Vertical => vec2(3.0, 0.0),
        Orientation::Horizontal => vec2(0.0, 3.0),
    })
}

/// System font files are loaded once and shared by all windows.
fn face_data(face: &gtk::FontFace) -> Result<egui::FontData, String> {
    static FILES: Mutex<BTreeMap<PathBuf, &'static [u8]>> = Mutex::new(BTreeMap::new());
    let mut files = FILES.lock().unwrap_or_else(|e| e.into_inner());
    let bytes = match files.get(&face.path) {
        Some(b) => *b,
        None => {
            let b: &'static [u8] = read_font(&face.path, face.index)?.leak();
            files.insert(face.path.clone(), b);
            b
        }
    };
    ab_glyph::FontRef::try_from_slice_and_index(bytes, face.index).map_err(|_| "not a usable TTF/OTF font".to_string())?;
    Ok(egui::FontData { index: face.index, ..egui::FontData::from_static(bytes) })
}

fn see_through(cfg: &Config) -> bool {
    cfg.profiles.values().any(|p| p.background_darkness < 1.0)
}

/// Whether tab `from` would still be under the pointer after moving to `to`.
fn stays_under_pointer(rects: &[Rect], from: usize, to: usize, x: f32) -> bool {
    let w = rects[from].width();
    if to > from { x >= rects[to].max.x - w } else { x <= rects[to].min.x + w }
}

struct Geo {
    grid: Rect,
    cw: f32,
    ch: f32,
    cols: usize,
    rows: usize,
}

impl Geo {
    fn cell(&self, p: Pos2) -> (usize, usize, Side) {
        let fx = (p.x - self.grid.min.x) / self.cw;
        let fy = (p.y - self.grid.min.y) / self.ch;
        let col = (fx.floor().max(0.0) as usize).min(self.cols - 1);
        let line = (fy.floor().max(0.0) as usize).min(self.rows - 1);
        let right = fx >= self.cols as f32 || (fx >= 0.0 && fx.fract() >= 0.5);
        let side = if right { Side::Right } else { Side::Left };
        (col, line, side)
    }
}

fn is_modifier_key(k: &Key) -> bool {
    matches!(
        k,
        Key::Named(NamedKey::Shift | NamedKey::Control | NamedKey::Alt | NamedKey::Super | NamedKey::Meta | NamedKey::Hyper | NamedKey::AltGraph | NamedKey::CapsLock)
    )
}

fn zoom_font(cur: f32, a: Action, base: f32) -> f32 {
    match a {
        Action::ZoomIn => (cur + 1.0).min(200.0),
        Action::ZoomOut => (cur - 1.0).max(4.0),
        _ => base,
    }
}

fn expand_home(s: &str) -> PathBuf {
    if s == "~" {
        if let Some(h) = dirs::home_dir() {
            return h;
        }
    }
    if let Some(rest) = s.strip_prefix("~/") {
        if let Some(h) = dirs::home_dir() {
            return h.join(rest);
        }
    }
    PathBuf::from(s)
}

/// Alacritty's search is smart-case, so case mode is forced with an inline flag.
fn search_pattern(query: &str, case_sensitive: bool) -> String {
    if case_sensitive {
        format!("(?-i){query}")
    } else {
        format!("(?i){query}")
    }
}

fn sanitize_title(s: &str) -> Option<String> {
    let t: String = s.chars().filter(|c| !c.is_control()).take(256).collect();
    let t = t.trim().to_string();
    (!t.is_empty()).then_some(t)
}

fn sanitize_group(s: &str) -> Option<String> {
    let t: String = s.chars().filter(|c| !c.is_control()).take(64).collect();
    let t = t.trim().to_string();
    (!t.is_empty()).then_some(t)
}

fn open_url(u: String) {
    if u.len() > 4096 || u.chars().any(|c| c.is_control()) {
        log::warn!("refusing to open malformed url");
        return;
    }
    let target = if u.starts_with("www.") { format!("https://{u}") } else { u };
    let lower = target.to_ascii_lowercase();
    if !["http://", "https://", "ftp://", "file://", "mailto:"].iter().any(|p| lower.starts_with(p)) {
        log::warn!("refusing to open link with unsupported scheme");
        return;
    }
    std::thread::spawn(move || {
        if let Err(e) = open::that_detached(&target) {
            log::error!("failed to open {target}: {e}");
        }
    });
}

/// URL with its first and last cell.
type UrlMatch = (String, Point, Point);

/// URL shown at a screen cell; follows lines wrapped by the terminal.
fn url_at<T>(term: &Term<T>, vline: usize, col: usize) -> Option<UrlMatch> {
    let grid = term.grid();
    let last = term.last_column();
    let at = Point::new(Line(vline as i32 - grid.display_offset() as i32), Column(col.min(last.0)));
    let wraps = |l: i32| grid[Line(l)][last].flags.contains(Flags::WRAPLINE);
    let (mut top, mut bottom) = (at.line.0, at.line.0);
    while top > term.topmost_line().0 && at.line.0 - top < MAX_URL_ROWS && wraps(top - 1) {
        top -= 1;
    }
    while bottom < term.bottommost_line().0 && bottom - at.line.0 < MAX_URL_ROWS && wraps(bottom) {
        bottom += 1;
    }
    let mut text = String::new();
    let mut cells = Vec::new();
    for point in (top..=bottom).flat_map(|l| (0..=last.0).map(move |c| Point::new(Line(l), Column(c)))) {
        let cell = &grid[point];
        if !cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
            text.push(if cell.c == '\0' { ' ' } else { cell.c });
            cells.push(point);
        }
    }
    let idx = cells.partition_point(|p| *p <= at).checked_sub(1)?;
    if let Some(link) = grid[cells[idx]].hyperlink() {
        let same = |i: &usize| grid[cells[*i]].hyperlink().is_some_and(|h| h == link);
        let s = (0..=idx).rev().take_while(same).last()?;
        let e = (idx..cells.len()).take_while(same).last()?;
        return Some((link.uri().to_string(), cells[s], cells[e]));
    }
    let (url, s, e) = url_in_line(&text, idx)?;
    Some((url, cells[s], cells[e]))
}

/// Find a URL covering character `col` in a line.
fn url_in_line(text: &str, col: usize) -> Option<(String, usize, usize)> {
    for m in url_regex().find_iter(text) {
        let s = text[..m.start()].chars().count();
        let url = trim_url(m.as_str());
        let e = s + url.chars().count().saturating_sub(1);
        if col >= s && col <= e {
            return Some((url.to_string(), s, e));
        }
    }
    None
}

/// Drop trailing punctuation, but keep brackets that are opened inside the URL.
fn trim_url(mut url: &str) -> &str {
    while let Some(c) = url.chars().last() {
        let unopened = |open: char| url.matches(c).count() > url.matches(open).count();
        let drop = match c {
            '.' | ',' | ';' | ':' | '!' | '?' | '\'' => true,
            ')' => unopened('('),
            ']' => unopened('['),
            _ => false,
        };
        if !drop {
            break;
        }
        url = &url[..url.len() - c.len_utf8()];
    }
    url
}

fn mouse_report(mode: TermMode, button: u8, col: usize, line: usize, pressed: bool, motion: bool, mods: Modifiers) -> Vec<u8> {
    let mut b = button as u32;
    if motion {
        b += 32;
    }
    if mods.shift {
        b += 4;
    }
    if mods.alt {
        b += 8;
    }
    if mods.ctrl {
        b += 16;
    }
    if mode.contains(TermMode::SGR_MOUSE) {
        return format!("\x1b[<{};{};{}{}", b, col + 1, line + 1, if pressed { 'M' } else { 'm' }).into_bytes();
    }
    if !pressed {
        b = 3 + (b & !3);
    }
    let utf8 = mode.contains(TermMode::UTF8_MOUSE);
    let mut out = b"\x1b[M".to_vec();
    for v in [32 + b, 32 + col as u32 + 1, 32 + line as u32 + 1] {
        if utf8 && v >= 128 {
            match char::from_u32(v) {
                Some(c) => {
                    let mut buf = [0u8; 4];
                    out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
                }
                None => return Vec::new(),
            }
        } else if v > 255 {
            return Vec::new();
        } else {
            out.push(v as u8);
        }
    }
    out
}

fn drop_zone(rect: Rect, p: Pos2) -> Dir {
    let fx = (p.x - rect.min.x) / rect.width().max(1.0);
    let fy = (p.y - rect.min.y) / rect.height().max(1.0);
    let d = [(fx, Dir::Left), (1.0 - fx, Dir::Right), (fy, Dir::Up), (1.0 - fy, Dir::Down)];
    d.iter().min_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal)).map(|x| x.1).unwrap_or(Dir::Right)
}

fn zone_rect(r: Rect, z: Dir) -> Rect {
    let c = r.center();
    match z {
        Dir::Left => Rect::from_min_max(r.min, pos2(c.x, r.max.y)),
        Dir::Right => Rect::from_min_max(pos2(c.x, r.min.y), r.max),
        Dir::Up => Rect::from_min_max(r.min, pos2(r.max.x, c.y)),
        Dir::Down => Rect::from_min_max(pos2(r.min.x, c.y), r.max),
    }
}

const COLOR_THEMES: &[(&str, &str, &str)] = &[
    ("Solarized Light", "#eee8d5", "#586e75"),
    ("Solarized Dark", "#002b36", "#839496"),
    ("Monokai", "#272822", "#f8f8f2"),
    ("Dracula", "#282a36", "#f8f8f2"),
    ("Gruvbox Light", "#fbf1c7", "#3c3836"),
    ("Gruvbox Dark", "#282828", "#ebdbb2"),
    ("Nord", "#2e3440", "#d8dee9"),
    ("One Light", "#fafafa", "#383a42"),
    ("One Dark", "#1d1f21", "#c5c8c6"),
    ("Zenburn", "#3f3f3f", "#dcdccc"),
    ("Nightfox", "#1a1b26", "#c0caf5"),
    ("Taiwanese Blue", "#005695", "#ffffff"),
    ("Solarized Blue", "#073642", "#93a1a1"),
];

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

fn elided(ui: &egui::Ui, text: &str, font: FontId, color: Color32, max_w: f32) -> Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font, color);
    job.wrap = egui::text::TextWrapping { max_width: max_w.max(10.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    ui.fonts(|f| f.layout_job(job))
}

fn text_dialog(ctx: &egui::Context, frame: egui::Frame, title: &str, label: &str, text: &mut String, focus: &mut bool) -> Option<Option<String>> {
    let mut result = None;
    egui::Window::new(title).frame(frame).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
        ui.label(label);
        ui.add_space(4.0);
        let r = ui.add(egui::TextEdit::singleline(text).desired_width(320.0));
        if *focus {
            r.request_focus();
            *focus = false;
        }
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.add_space(8.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("OK").clicked() || enter {
                result = Some(Some(text.clone()));
            }
            if ui.button("Cancel").clicked() {
                result = Some(None);
            }
        });
    });
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_urls() {
        let line = "see https://example.com/a_b?x=1). and www.rust-lang.org, done";
        let (u, s, e) = url_in_line(line, 10).unwrap();
        assert_eq!(u, "https://example.com/a_b?x=1");
        assert_eq!((s, e), (4, 30));
        assert!(url_in_line(line, 31).is_none());
        assert_eq!(url_in_line(line, 45).unwrap().0, "www.rust-lang.org");
        assert!(url_in_line(line, 0).is_none());
    }

    #[test]
    fn url_brackets() {
        let wiki = "https://en.wikipedia.org/wiki/Rust_(language)";
        assert_eq!(trim_url(wiki), wiki);
        assert_eq!(trim_url(&format!("{wiki}).")), wiki);
        assert_eq!(trim_url("https://a.b/c]"), "https://a.b/c");
    }

    fn term_with(cols: usize, rows: usize, bytes: &[u8]) -> Term<alacritty_terminal::event::VoidListener> {
        use alacritty_terminal::vte::ansi::Processor;
        let mut term = Term::new(Default::default(), &TermSize { cols, rows }, alacritty_terminal::event::VoidListener);
        let mut parser: Processor = Processor::new();
        bytes.iter().for_each(|b| parser.advance(&mut term, *b));
        term
    }

    #[test]
    fn urls_follow_wrapped_lines() {
        let url = "https://example.com/a/long/path";
        let at = |l: i32, c: usize| Point::new(Line(l), Column(c));
        let term = term_with(20, 4, format!("x {url} y\r\nhttps://b.c").as_bytes());
        for (row, col) in [(0, 2), (0, 19), (1, 0), (1, 12)] {
            assert_eq!(url_at(&term, row, col), Some((url.to_string(), at(0, 2), at(1, 12))), "cell {row},{col}");
        }
        assert_eq!(url_at(&term, 1, 14), None);
        assert_eq!(url_at(&term, 2, 3).unwrap().0, "https://b.c");
    }

    #[test]
    fn urls_next_to_wide_chars() {
        let term = term_with(40, 2, "\u{4f60}\u{597d} https://a.b/\u{4f60} \x1b]8;;https://link\x07text\x1b]8;;\x07.".as_bytes());
        let (url, s, e) = url_at(&term, 0, 18).unwrap();
        assert_eq!((url.as_str(), s.column.0, e.column.0), ("https://a.b/\u{4f60}", 5, 17));
        let (url, s, e) = url_at(&term, 0, 21).unwrap();
        assert_eq!((url.as_str(), s.column.0, e.column.0), ("https://link", 20, 23));
    }

    #[test]
    fn selection_side_at_the_edges() {
        let geo = Geo { grid: Rect::from_min_size(Pos2::ZERO, vec2(100.0, 100.0)), cw: 10.0, ch: 20.0, cols: 10, rows: 5 };
        assert_eq!(geo.cell(pos2(102.0, 5.0)), (9, 0, Side::Right));
        assert_eq!(geo.cell(pos2(-2.0, 5.0)), (0, 0, Side::Left));
        assert_eq!(geo.cell(pos2(12.0, 5.0)), (1, 0, Side::Left));
        assert_eq!(geo.cell(pos2(18.0, 5.0)), (1, 0, Side::Right));
    }

    #[test]
    fn dragged_tab_does_not_flicker() {
        let rects = [Rect::from_min_size(Pos2::ZERO, vec2(50.0, 20.0)), Rect::from_min_size(pos2(50.0, 0.0), vec2(200.0, 20.0))];
        assert!(!stays_under_pointer(&rects, 0, 1, 60.0));
        assert!(stays_under_pointer(&rects, 0, 1, 210.0));
        assert!(stays_under_pointer(&rects, 1, 0, 40.0));
    }

    #[test]
    fn mouse_encoding() {
        let none = Modifiers::default();
        let sgr = TermMode::SGR_MOUSE | TermMode::MOUSE_REPORT_CLICK;
        assert_eq!(mouse_report(sgr, 0, 4, 9, true, false, none), b"\x1b[<0;5;10M");
        assert_eq!(mouse_report(sgr, 0, 4, 9, false, false, none), b"\x1b[<0;5;10m");
        assert_eq!(mouse_report(sgr, 64, 0, 0, true, false, none), b"\x1b[<64;1;1M");
        let x10 = TermMode::MOUSE_REPORT_CLICK;
        assert_eq!(mouse_report(x10, 0, 0, 0, true, false, none), vec![0x1b, b'[', b'M', 32, 33, 33]);
        assert_eq!(mouse_report(x10, 0, 0, 0, false, false, none), vec![0x1b, b'[', b'M', 35, 33, 33]);
        assert!(mouse_report(x10, 0, 300, 0, true, false, none).is_empty());
    }

    #[test]
    fn search_case_modes() {
        use alacritty_terminal::event::VoidListener;
        use alacritty_terminal::vte::ansi::Processor;
        let mut term = alacritty_terminal::Term::new(alacritty_terminal::term::Config::default(), &TermSize { cols: 20, rows: 2 }, VoidListener);
        let mut parser: Processor = Processor::new();
        for b in b"FOO foo" {
            parser.advance(&mut term, *b);
        }
        let origin = Point::new(Line(0), Column(0));
        let first = |q: &str, cs: bool| {
            let mut rs = RegexSearch::new(&search_pattern(q, cs)).unwrap();
            term.search_next(&mut rs, origin, Direction::Right, Side::Left, None).map(|m| m.start().column.0)
        };
        assert_eq!(first("foo", true), Some(4));
        assert_eq!(first("FOO", true), Some(0));
        assert_eq!(first("foo", false), Some(0));
        assert_eq!(first("Foo", true), None);
    }

    #[test]
    fn home_expansion() {
        if let Some(h) = dirs::home_dir() {
            assert_eq!(expand_home("~"), h);
            assert_eq!(expand_home("~/x"), h.join("x"));
        }
        assert_eq!(expand_home("/tmp"), PathBuf::from("/tmp"));
    }

    #[test]
    fn private_file_is_new_and_owner_only() {
        let path = std::env::temp_dir().join(format!("trs-private-{}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        write_private(&path, b"x").unwrap();
        assert!(write_private(&path, b"y").is_err());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        }
        assert_eq!(std::fs::read(&path).unwrap(), b"x");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn drop_zones() {
        let r = Rect::from_min_size(Pos2::ZERO, vec2(100.0, 100.0));
        assert_eq!(drop_zone(r, pos2(5.0, 50.0)), Dir::Left);
        assert_eq!(drop_zone(r, pos2(95.0, 50.0)), Dir::Right);
        assert_eq!(drop_zone(r, pos2(50.0, 3.0)), Dir::Up);
        assert_eq!(drop_zone(r, pos2(50.0, 97.0)), Dir::Down);
    }
}
