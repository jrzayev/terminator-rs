use std::borrow::Cow;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::{Duration, Instant};

use alacritty_terminal::event::{Event, EventListener, Notify, OnResize, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, Msg, Notifier};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::Point;
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::color::COUNT as COLOR_COUNT;
use alacritty_terminal::term::{Config as TermConfig, Term, SEMANTIC_ESCAPE_CHARS};
use alacritty_terminal::tty::{self, Options as PtyOptions, Shell};
use alacritty_terminal::vte::ansi::{
    Attr, CharsetIndex, CursorShape, CursorStyle, Handler, NamedMode, NamedPrivateMode, Rgb, StandardCharset, TabulationClearMode,
};
use egui::Color32;
use winit::event_loop::EventLoopProxy;

use crate::config::{parse_color, CursorShapeCfg, Profile, MAX_SCROLLBACK};

pub type TermId = u64;

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// Terminals whose shell may still be saving its history.
static OPEN: AtomicUsize = AtomicUsize::new(0);

/// Start login shells even if the profile does not ask for it.
pub static LOGIN_SHELLS: AtomicBool = AtomicBool::new(false);

const HANGUP_WAIT: Duration = Duration::from_millis(500);

pub fn next_id() -> TermId {
    NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

#[derive(Debug, Clone)]
pub enum UserEvent {
    Wakeup,
    #[cfg(target_os = "macos")]
    Quit,
}

pub type Waker = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone)]
pub struct Spawner {
    pub tx: Sender<(TermId, Event)>,
    pub waker: Waker,
}

impl Spawner {
    pub fn new(tx: Sender<(TermId, Event)>, proxy: EventLoopProxy<UserEvent>) -> Spawner {
        let proxy = std::sync::Mutex::new(proxy);
        let waker: Waker = Arc::new(move || {
            if let Ok(p) = proxy.lock() {
                let _ = p.send_event(UserEvent::Wakeup);
            }
        });
        Spawner { tx, waker }
    }
}

#[derive(Clone)]
pub struct EventProxy {
    id: TermId,
    spawner: Spawner,
}

impl EventListener for EventProxy {
    fn send_event(&self, event: Event) {
        if self.spawner.tx.send((self.id, event)).is_ok() {
            (self.spawner.waker)();
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct TermSize {
    pub cols: usize,
    pub rows: usize,
}

impl Dimensions for TermSize {
    fn total_lines(&self) -> usize {
        self.rows
    }
    fn screen_lines(&self) -> usize {
        self.rows
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

#[derive(Default, Clone)]
pub struct SpawnOptions {
    pub command: Option<String>,
    pub cwd: Option<PathBuf>,
    pub profile: String,
    pub title: Option<String>,
    pub group: Option<String>,
}

#[derive(Default)]
pub struct SearchState {
    pub query: String,
    pub wrap: bool,
    pub invert: bool,
    pub error: bool,
    pub searched: bool,
    pub case_sensitive: bool,
    pub focus_request: bool,
    pub current: Option<(Point, Point)>,
    /// Width of the buttons next to the text field.
    pub tools: f32,
}

pub struct Terminal {
    pub id: TermId,
    pub term: Arc<FairMutex<Term<EventProxy>>>,
    notifier: Notifier,
    pub child_pid: u32,
    pub opts: SpawnOptions,
    pub title: String,
    pub default_title: String,
    pub started: Instant,
    pub custom_title: Option<String>,
    pub group: Option<String>,
    pub profile: String,
    pub font_size: f32,
    pub size: TermSize,
    pub cell_px: (u16, u16),
    pub exited: Option<i32>,
    pub bell_until: Option<Instant>,
    pub bell_icon_until: Option<Instant>,
    pub read_only: bool,
    pub held: bool,
    pub colors: Option<(Color32, Color32)>,
    pub scrollbar: bool,
    pub watch_activity: bool,
    pub watch_silence: bool,
    pub activity: bool,
    pub silence: bool,
    pub last_output: Instant,
    pub search: Option<SearchState>,
    pub scroll_accum: f32,
    pub palette: Palette,
}

pub fn term_config(p: &Profile) -> TermConfig {
    let shape = match p.cursor_shape {
        CursorShapeCfg::Block => CursorShape::Block,
        CursorShapeCfg::Underline => CursorShape::Underline,
        CursorShapeCfg::Ibeam => CursorShape::Beam,
    };
    let escape: String = ('\t'..='~')
        .chain(SEMANTIC_ESCAPE_CHARS.chars().filter(|c| !c.is_ascii()))
        .filter(|c| !c.is_ascii_alphanumeric() && !p.word_chars.contains(*c))
        .collect();
    let history = if p.scrollback_infinite { MAX_SCROLLBACK } else { p.scrollback_lines.min(MAX_SCROLLBACK) };
    TermConfig {
        scrolling_history: history,
        default_cursor_style: CursorStyle { shape, blinking: p.cursor_blink },
        semantic_escape_chars: escape,
        ..TermConfig::default()
    }
}

/// Restore default modes, charsets, tab stops and colors; screen and scrollback stay.
pub fn soft_reset<T: EventListener>(term: &mut Term<T>) {
    use NamedPrivateMode as Mode;
    for mode in [
        Mode::SwapScreenAndSetRestoreCursor,
        Mode::CursorKeys,
        Mode::Origin,
        Mode::ReportMouseClicks,
        Mode::ReportCellMouseMotion,
        Mode::ReportAllMouseMotion,
        Mode::ReportFocusInOut,
        Mode::Utf8Mouse,
        Mode::SgrMouse,
        Mode::BracketedPaste,
    ] {
        term.unset_private_mode(mode.into());
    }
    for mode in [Mode::LineWrap, Mode::ShowCursor, Mode::AlternateScroll, Mode::UrgencyHints] {
        term.set_private_mode(mode.into());
    }
    term.unset_mode(NamedMode::Insert.into());
    term.unset_mode(NamedMode::LineFeedNewLine.into());
    term.unset_keypad_application_mode();
    term.terminal_attribute(Attr::Reset);
    for set in [CharsetIndex::G0, CharsetIndex::G1, CharsetIndex::G2, CharsetIndex::G3] {
        term.configure_charset(set, StandardCharset::Ascii);
    }
    term.set_active_charset(CharsetIndex::G0);
    term.set_cursor_style(None);
    (0..COLOR_COUNT).for_each(|i| term.reset_color(i));
    let cursor = term.grid().cursor.point;
    term.set_scrolling_region(1, None);
    term.clear_tabs(TabulationClearMode::All);
    for col in (0..term.columns()).step_by(8) {
        term.goto_col(col);
        term.set_horizontal_tabstop();
    }
    term.goto(cursor.line.0, cursor.column.0);
}

/// Hang up a closed terminal: the shell first, then everything else that still uses the PTY.
#[cfg(unix)]
fn hang_up(pid: u32, master: std::os::fd::RawFd) {
    use std::os::fd::AsRawFd;
    let running = || unsafe {
        let mut info: libc::siginfo_t = std::mem::zeroed();
        let flags = libc::WEXITED | libc::WNOHANG | libc::WNOWAIT;
        libc::waitid(libc::P_PID, pid as libc::id_t, &mut info, flags) == 0 && info.si_pid() == 0
    };
    if !running() {
        return;
    }
    unsafe { libc::kill(pid as libc::pid_t, libc::SIGHUP) };
    // a second hang-up makes bash exit before its history is written
    let end = Instant::now() + HANGUP_WAIT;
    let mut buf = [0u8; 4096];
    while running() && Instant::now() < end {
        // unread output keeps the shell from exiting on macOS
        if unsafe { libc::read(master, buf.as_mut_ptr().cast(), buf.len()) } <= 0 {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    if let Ok(null) = std::fs::File::open("/dev/null") {
        unsafe { libc::dup2(null.as_raw_fd(), master) };
    }
}

/// Wait briefly for the shells of closed terminals before the process ends.
pub fn wait_for_shells() {
    let end = Instant::now() + HANGUP_WAIT + Duration::from_millis(100);
    while OPEN.load(Ordering::Acquire) > 0 && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn user_shell() -> String {
    if let Ok(s) = std::env::var("SHELL") {
        if !s.is_empty() {
            return s;
        }
    }
    #[cfg(unix)]
    unsafe {
        let pw = libc::getpwuid(libc::getuid());
        if !pw.is_null() && !(*pw).pw_shell.is_null() {
            if let Ok(s) = std::ffi::CStr::from_ptr((*pw).pw_shell).to_str() {
                return s.to_string();
            }
        }
    }
    "/bin/sh".to_string()
}

impl Terminal {
    pub fn spawn(opts: SpawnOptions, profile: &Profile, spawner: &Spawner, size: TermSize, cell_px: (u16, u16)) -> anyhow::Result<Terminal> {
        let id = next_id();
        let shell_prog = user_shell();
        let mut args: Vec<String> = Vec::new();
        if profile.login_shell || LOGIN_SHELLS.load(Ordering::Relaxed) {
            args.push("-l".into());
        }
        let command = opts.command.clone().or_else(|| {
            (profile.use_custom_command && !profile.custom_command.trim().is_empty()).then(|| profile.custom_command.clone())
        });
        if let Some(cmd) = &command {
            args.push("-c".into());
            args.push(cmd.clone());
        }
        let mut env: HashMap<String, String> = profile.env.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        env.insert("TERM".into(), "xterm-256color".into());
        env.insert("COLORTERM".into(), "truecolor".into());
        env.insert("TERMINATOR_RS_ID".into(), id.to_string());
        let cwd = opts.cwd.clone().filter(|p| p.is_dir());
        let pty_opts = PtyOptions {
            shell: Some(Shell::new(shell_prog, args)),
            working_directory: cwd,
            hold: false,
            env,
        };
        let ws = WindowSize { num_lines: size.rows as u16, num_cols: size.cols as u16, cell_width: cell_px.0, cell_height: cell_px.1 };
        let pty = tty::new(&pty_opts, ws, id)?;
        #[cfg(unix)]
        let child_pid = pty.child().id();
        #[cfg(not(unix))]
        let child_pid = 0;
        #[cfg(unix)]
        let master = std::os::fd::AsRawFd::as_raw_fd(pty.file());
        let proxy = EventProxy { id, spawner: spawner.clone() };
        let term = Arc::new(FairMutex::new(Term::new(term_config(profile), &size, proxy.clone())));
        let event_loop = EventLoop::new(term.clone(), proxy.clone(), pty, true, false)?;
        let notifier = Notifier(event_loop.channel());
        let io = event_loop.spawn();
        OPEN.fetch_add(1, Ordering::AcqRel);
        let watcher = std::thread::Builder::new().name(format!("pty-watch-{id}")).stack_size(64 * 1024).spawn(move || {
            let pty = io.join();
            proxy.send_event(Event::Exit);
            #[cfg(unix)]
            if pty.is_ok() {
                hang_up(child_pid, master);
            }
            OPEN.fetch_sub(1, Ordering::AcqRel);
            drop(pty);
        });
        if let Err(e) = watcher {
            OPEN.fetch_sub(1, Ordering::AcqRel);
            let _ = notifier.0.send(Msg::Shutdown);
            return Err(e.into());
        }
        log::info!("spawned terminal {id} pid={child_pid}");
        let default_title = command.unwrap_or_else(user_shell);
        Ok(Terminal {
            id,
            term,
            notifier,
            child_pid,
            title: default_title.clone(),
            default_title,
            started: Instant::now(),
            custom_title: opts.title.clone(),
            group: opts.group.clone(),
            profile: opts.profile.clone(),
            font_size: profile.font_size,
            size,
            cell_px,
            exited: None,
            bell_until: None,
            bell_icon_until: None,
            read_only: false,
            held: false,
            colors: None,
            scrollbar: true,
            watch_activity: false,
            watch_silence: false,
            activity: false,
            silence: false,
            last_output: Instant::now(),
            search: None,
            scroll_accum: 0.0,
            palette: Palette::from_profile(profile),
            opts,
        })
    }

    pub fn write(&self, bytes: impl Into<Cow<'static, [u8]>>) {
        if self.exited.is_none() {
            self.notifier.notify(bytes);
        }
    }

    pub fn resize(&mut self, size: TermSize, cell_px: (u16, u16)) {
        if size.cols == self.size.cols && size.rows == self.size.rows && cell_px == self.cell_px {
            return;
        }
        self.size = size;
        self.cell_px = cell_px;
        self.term.lock().resize(size);
        self.notifier.on_resize(WindowSize {
            num_lines: size.rows as u16,
            num_cols: size.cols as u16,
            cell_width: cell_px.0,
            cell_height: cell_px.1,
        });
    }

    pub fn window_size(&self) -> WindowSize {
        WindowSize {
            num_lines: self.size.rows as u16,
            num_cols: self.size.cols as u16,
            cell_width: self.cell_px.0,
            cell_height: self.cell_px.1,
        }
    }

    pub fn display_title(&self) -> String {
        self.custom_title.clone().unwrap_or_else(|| self.title.clone())
    }

    /// Profile palette with the colors picked from the context menu.
    pub fn active_palette(&self) -> Cow<'_, Palette> {
        let Some((bg, fg)) = self.colors else { return Cow::Borrowed(&self.palette) };
        let mut p = self.palette.clone();
        p.colors[256] = fg;
        p.colors[257] = bg;
        p.colors[267] = fg;
        Cow::Owned(p)
    }

    pub fn apply_profile(&mut self, name: &str, profile: &Profile) {
        self.profile = name.to_string();
        self.font_size = profile.font_size;
        self.palette = Palette::from_profile(profile);
        self.term.lock().set_options(term_config(profile));
    }

    pub fn cwd(&self) -> Option<PathBuf> {
        if self.child_pid == 0 {
            return None;
        }
        process_cwd(self.child_pid)
    }

    pub fn shutdown(&self) {
        let _ = self.notifier.0.send(Msg::Shutdown);
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        self.shutdown();
        log::info!("terminal {} closed", self.id);
    }
}

#[cfg(target_os = "linux")]
fn process_cwd(pid: u32) -> Option<PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/cwd")).ok()
}

#[cfg(target_os = "macos")]
fn process_cwd(pid: u32) -> Option<PathBuf> {
    use std::ffi::CStr;
    use std::mem::{size_of, MaybeUninit};
    unsafe {
        let mut info = MaybeUninit::<libc::proc_vnodepathinfo>::zeroed();
        let size = size_of::<libc::proc_vnodepathinfo>() as libc::c_int;
        let r = libc::proc_pidinfo(pid as libc::c_int, libc::PROC_PIDVNODEPATHINFO, 0, info.as_mut_ptr() as *mut libc::c_void, size);
        if r != size {
            return None;
        }
        let info = info.assume_init();
        let cstr = CStr::from_ptr(info.pvi_cdir.vip_path.as_ptr() as *const libc::c_char);
        cstr.to_str().ok().filter(|s| !s.is_empty()).map(PathBuf::from)
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn process_cwd(_pid: u32) -> Option<PathBuf> {
    None
}

pub fn rgb_to_color(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

pub fn hex_color(s: &str, fallback: Color32) -> Color32 {
    parse_color(s).map(rgb_to_color).unwrap_or(fallback)
}

#[derive(Clone)]
pub struct Palette {
    pub colors: [Color32; 269],
    pub selection: Option<Color32>,
    pub bold_is_bright: bool,
}

impl Palette {
    pub fn from_profile(p: &Profile) -> Palette {
        let mut colors = [Color32::BLACK; 269];
        for (i, c) in p.palette.iter().take(16).enumerate() {
            colors[i] = hex_color(c, Color32::GRAY);
        }
        let steps = [0u8, 95, 135, 175, 215, 255];
        for r in 0..6 {
            for g in 0..6 {
                for b in 0..6 {
                    colors[16 + r * 36 + g * 6 + b] = Color32::from_rgb(steps[r], steps[g], steps[b]);
                }
            }
        }
        for i in 0..24 {
            let v = (8 + i * 10) as u8;
            colors[232 + i] = Color32::from_rgb(v, v, v);
        }
        let fg = hex_color(&p.foreground_color, Color32::WHITE);
        let bg = hex_color(&p.background_color, Color32::BLACK);
        colors[256] = fg;
        colors[257] = bg;
        colors[258] = hex_color(&p.cursor_color, fg);
        for i in 0..8 {
            colors[259 + i] = dim(colors[i]);
        }
        colors[267] = fg;
        colors[268] = dim(fg);
        Palette { colors, selection: parse_color(&p.selection_color).map(rgb_to_color), bold_is_bright: p.bold_is_bright }
    }

    pub fn resolve_index(&self, overrides: &alacritty_terminal::term::color::Colors, idx: usize) -> Color32 {
        match overrides[idx] {
            Some(rgb) => Color32::from_rgb(rgb.r, rgb.g, rgb.b),
            None => self.colors[idx],
        }
    }

    pub fn rgb(&self, overrides: &alacritty_terminal::term::color::Colors, idx: usize) -> Rgb {
        let c = self.resolve_index(overrides, idx);
        Rgb { r: c.r(), g: c.g(), b: c.b() }
    }
}

pub fn dim(c: Color32) -> Color32 {
    Color32::from_rgb((c.r() as f32 * 0.66) as u8, (c.g() as f32 * 0.66) as u8, (c.b() as f32 * 0.66) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn pty_roundtrip() {
        let (tx, rx) = std::sync::mpsc::channel();
        let spawner = Spawner { tx, waker: Arc::new(|| {}) };
        let profile = Profile::default();
        let opts = SpawnOptions { command: Some("printf 'hello-%s\\n' trs; sleep 5".into()), profile: "default".into(), ..Default::default() };
        let t = Terminal::spawn(opts, &profile, &spawner, TermSize { cols: 40, rows: 5 }, (8, 16)).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut found = false;
        while Instant::now() < deadline && !found {
            let _ = rx.recv_timeout(Duration::from_millis(100));
            let term = t.term.lock();
            let row: String = (0..40).map(|c| term.grid()[alacritty_terminal::index::Line(0)][alacritty_terminal::index::Column(c)].c).collect();
            found = row.contains("hello-trs");
        }
        assert!(found, "pty output not rendered into grid");
        assert!(t.child_pid > 0);
    }

    fn feed(term: &mut Term<alacritty_terminal::event::VoidListener>, bytes: &[u8]) {
        let mut parser: alacritty_terminal::vte::ansi::Processor = Default::default();
        bytes.iter().for_each(|b| parser.advance(term, *b));
    }

    #[test]
    fn soft_reset_keeps_text() {
        use alacritty_terminal::grid::Scroll;
        use alacritty_terminal::index::{Column, Line};
        use alacritty_terminal::term::TermMode;
        let mut term = Term::new(term_config(&Profile::default()), &TermSize { cols: 20, rows: 3 }, alacritty_terminal::event::VoidListener);
        feed(&mut term, b"one\r\ntwo\r\nthree\r\nfour\x1b[3g\x1b[31m\x1b(0\x1b[4h\x1b=");
        feed(&mut term, b"\x1b[?1h\x1b[?1000h\x1b[?1006h\x1b[?2004h\x1b[?1004h\x1b[?25l\x1b[?7l\x1b]11;#ff0000\x07\x1b[1;2r\x1b[3;5H\x1b[?1049hjunk");
        soft_reset(&mut term);
        assert_eq!(*term.mode(), TermMode::default());
        assert!(term.colors()[257].is_none());
        assert_eq!(term.grid().history_size(), 1);
        assert_eq!(term.grid()[Line(-1)][Column(0)].c, 'o');
        assert_eq!(term.grid()[Line(2)][Column(0)].c, 'f');
        assert_eq!(term.grid().cursor.point, Point::new(Line(2), Column(4)));
        feed(&mut term, b"\rq\tz\r\n\n");
        assert_eq!(term.grid()[Line(0)][Column(8)].c, 'z');
        assert_eq!(term.grid()[Line(0)][Column(0)].c, 'q');
        assert_eq!(term.grid().history_size(), 3);
        term.scroll_display(Scroll::Top);
    }

    #[test]
    fn word_chars_define_words() {
        use alacritty_terminal::index::{Column, Line};
        let word = |chars: &str, col: usize| {
            let p = Profile { word_chars: chars.into(), ..Profile::default() };
            let mut term = Term::new(term_config(&p), &TermSize { cols: 40, rows: 2 }, alacritty_terminal::event::VoidListener);
            feed(&mut term, b"foo-bar user@host a=b");
            let at = Point::new(Line(0), Column(col));
            (term.semantic_search_left(at).column.0, term.semantic_search_right(at).column.0)
        };
        let default = Profile::default().word_chars;
        assert_eq!(word(&default, 1), (0, 6));
        assert_eq!(word(&default, 9), (8, 11));
        assert_eq!(word("", 1), (0, 2));
        assert_eq!(word("@", 9), (8, 16));
    }

    fn run_until_exit(command: &str) -> (Terminal, Vec<Event>) {
        let (tx, rx) = std::sync::mpsc::channel();
        let spawner = Spawner { tx, waker: Arc::new(|| {}) };
        let opts = SpawnOptions { command: Some(command.into()), profile: "default".into(), ..Default::default() };
        let t = Terminal::spawn(opts, &Profile::default(), &spawner, TermSize { cols: 40, rows: 5 }, (8, 16)).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut events = Vec::new();
        while Instant::now() < deadline {
            if let Ok((_, ev)) = rx.recv_timeout(Duration::from_millis(100)) {
                let done = matches!(ev, Event::Exit);
                events.push(ev);
                if done {
                    break;
                }
            }
        }
        (t, events)
    }

    #[test]
    fn exit_keeps_final_output() {
        for _ in 0..5 {
            let (t, events) = run_until_exit("printf 'bye-%s' trs");
            assert!(matches!(events.last(), Some(Event::Exit)), "no exit event");
            assert!(events.iter().any(|e| matches!(e, Event::ChildExit(0))));
            let term = t.term.lock();
            let row: String = (0..40).map(|c| term.grid()[alacritty_terminal::index::Line(0)][alacritty_terminal::index::Column(c)].c).collect();
            assert!(row.contains("bye-trs"), "final output lost: {row:?}");
        }
    }

    #[test]
    fn exit_reported_when_killed_by_signal() {
        let (_t, events) = run_until_exit("kill -9 $$");
        assert!(matches!(events.last(), Some(Event::Exit)), "no exit event");
        assert!(!events.iter().any(|e| matches!(e, Event::ChildExit(_))));
    }
}
