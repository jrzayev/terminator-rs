mod config;
#[cfg(target_os = "macos")]
mod finder;
mod gtk;
mod icons;
mod menu;
mod import;
mod keys;
mod prefs;
#[cfg(target_os = "macos")]
mod quit;
mod render;
mod terminal;
mod tree;
mod window;

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::Instant;

use alacritty_terminal::event::Event;
use clap::Parser;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Fullscreen, Window, WindowId, WindowLevel};

use crate::config::{Config, LayoutNode, WindowState};
use crate::terminal::{SpawnOptions, Spawner, TermId, UserEvent};
use crate::window::{AppRequest, Clip, TermWindow};

#[derive(Parser, Debug, Clone)]
#[command(name = "terminator-rs", version, about = "Multiple terminals in one window (Terminator in Rust)")]
struct Cli {
    /// Use a different config file
    #[arg(short = 'g', long = "config")]
    config: Option<PathBuf>,
    /// Launch with the given layout
    #[arg(short = 'l', long)]
    layout: Option<String>,
    /// Open the layout launcher on start
    #[arg(short = 's', long = "select-layout")]
    select_layout: bool,
    /// Use a different profile as the default
    #[arg(short = 'p', long)]
    profile: Option<String>,
    /// Run a command inside the terminal
    #[arg(short = 'e', long)]
    command: Option<String>,
    /// Run the rest of the command line inside the terminal
    #[arg(short = 'x', long, num_args = 1.., allow_hyphen_values = true, trailing_var_arg = true)]
    execute: Vec<String>,
    /// Set the working directory
    #[arg(long = "working-directory")]
    working_directory: Option<PathBuf>,
    /// Maximise the window
    #[arg(short = 'm', long)]
    maximise: bool,
    /// Make the window fill the screen
    #[arg(short = 'f', long)]
    fullscreen: bool,
    /// Disable window borders
    #[arg(short = 'b', long)]
    borderless: bool,
    /// Start with the window minimised
    #[arg(short = 'H', long)]
    hidden: bool,
    /// Specify a title for the window
    #[arg(short = 'T', long)]
    title: Option<String>,
    /// Set the preferred size and position: WxH[+X+Y]
    #[arg(long)]
    geometry: Option<String>,
    /// Print the default configuration and exit
    #[arg(long = "print-default-config")]
    print_default_config: bool,
    /// Import settings from a Terminator config (default ~/.config/terminator/config) and exit
    #[arg(long = "import-terminator", value_name = "PATH", num_args = 0..=1)]
    import_terminator: Option<Option<PathBuf>>,
}

#[derive(Debug, Clone, Copy)]
struct Geometry {
    w: u32,
    h: u32,
    pos: Option<(i32, i32)>,
}

fn parse_geometry(s: &str) -> Result<Geometry, String> {
    let err = || format!("invalid geometry '{s}', expected WxH[+X+Y]");
    let (size, pos) = match s.find(['+', '-']) {
        Some(i) => (&s[..i], Some(&s[i..])),
        None => (s, None),
    };
    let (w, h) = size.split_once('x').ok_or_else(err)?;
    let w: u32 = w.parse().map_err(|_| err())?;
    let h: u32 = h.parse().map_err(|_| err())?;
    if !(100..=20000).contains(&w) || !(100..=20000).contains(&h) {
        return Err(err());
    }
    let pos = match pos {
        None => None,
        Some(p) => {
            let split = p[1..].find(['+', '-']).map(|i| i + 1).ok_or_else(err)?;
            let x: i32 = p[..split].parse().map_err(|_| err())?;
            let y: i32 = p[split..].parse().map_err(|_| err())?;
            Some((x, y))
        }
    };
    Ok(Geometry { w, h, pos })
}

fn shell_quote(a: &str) -> String {
    if !a.is_empty() && a.chars().all(|c| c.is_ascii_alphanumeric() || "-_./=:,@%+".contains(c)) {
        a.to_string()
    } else {
        format!("'{}'", a.replace('\'', "'\\''"))
    }
}

/// Command of the first terminal in a layout.
fn first_command(node: &mut LayoutNode) -> &mut Option<String> {
    match node {
        LayoutNode::Split { first, .. } => first_command(first),
        LayoutNode::Terminal { command, .. } => command,
    }
}

struct Startup {
    command: Option<String>,
    geometry: Option<Geometry>,
}

fn validate_cli(cli: &Cli, cfg: &Config) -> Result<Startup, String> {
    if let Some(p) = &cli.profile {
        if !cfg.profiles.contains_key(p) {
            return Err(format!("unknown profile '{p}'"));
        }
    }
    if let Some(l) = &cli.layout {
        if l != "default" && !cfg.layouts.contains_key(l) {
            return Err(format!("unknown layout '{l}'"));
        }
    }
    if let Some(d) = &cli.working_directory {
        if !d.is_dir() {
            return Err(format!("working directory '{}' does not exist", d.display()));
        }
    }
    if let Some(t) = &cli.title {
        if t.chars().count() > 256 || t.chars().any(|c| c.is_control()) {
            return Err("invalid title".into());
        }
    }
    if cli.command.is_some() && !cli.execute.is_empty() {
        return Err("use either -e or -x, not both".into());
    }
    let command = if !cli.execute.is_empty() {
        Some(cli.execute.iter().map(|a| shell_quote(a)).collect::<Vec<_>>().join(" "))
    } else {
        cli.command.clone()
    };
    if let Some(c) = &command {
        if c.len() > 8192 || c.contains('\0') {
            return Err("invalid command".into());
        }
    }
    let geometry = cli.geometry.as_deref().map(parse_geometry).transpose()?;
    Ok(Startup { command, geometry })
}

struct App {
    cfg: Config,
    cli: Cli,
    startup: Startup,
    windows: HashMap<WindowId, TermWindow>,
    spawner: Spawner,
    rx: Receiver<(TermId, Event)>,
    started: bool,
    /// Shared by all windows and gone with the last one, before the display connection closes.
    clip: Weak<RefCell<Clip>>,
    /// Windows that were asked for a confirmation by Cmd+Q.
    #[cfg(target_os = "macos")]
    quitting: Option<Vec<WindowId>>,
}

impl App {
    /// Cmd+Q closes windows that need no confirmation only after the others were confirmed.
    #[cfg(target_os = "macos")]
    fn quit_step(&mut self) {
        let Some(ids) = &self.quitting else { return };
        let asked = || ids.iter().filter_map(|id| self.windows.get(id));
        if asked().any(|w| w.confirming_close()) {
            return;
        }
        let confirmed = asked().all(|w| w.should_close);
        self.quitting = None;
        if confirmed {
            self.windows.values_mut().for_each(|w| w.request_close(&self.cfg));
        }
    }

    /// Returns the detached tab back when the window could not be created.
    fn create_window(&mut self, el: &ActiveEventLoop, layout: Option<String>, cwd: Option<PathBuf>, first: bool, adopt: Option<Box<window::Detached>>) -> Option<Box<window::Detached>> {
        let g = &self.cfg.global;
        let geometry = if first { self.startup.geometry } else { None };
        let (w, h) = geometry.map(|g| (g.w, g.h)).unwrap_or((g.window_width, g.window_height));
        let borderless = g.borderless || (first && self.cli.borderless);
        let maximise = g.window_state == WindowState::Maximise || (first && self.cli.maximise);
        let fullscreen = g.window_state == WindowState::Fullscreen || (first && self.cli.fullscreen);
        let mut attrs = Window::default_attributes()
            .with_title("Terminator")
            .with_inner_size(LogicalSize::new(w, h))
            .with_transparent(true)
            .with_decorations(!borderless)
            .with_maximized(maximise)
            .with_window_level(if g.always_on_top { WindowLevel::AlwaysOnTop } else { WindowLevel::Normal });
        if fullscreen {
            attrs = attrs.with_fullscreen(Some(Fullscreen::Borderless(None)));
        }
        #[cfg(any(target_os = "linux", target_os = "freebsd", target_os = "netbsd", target_os = "openbsd", target_os = "dragonfly"))]
        {
            attrs = winit::platform::wayland::WindowAttributesExtWayland::with_name(attrs, "terminator-rs", "terminator-rs");
        }
        if let Some((x, y)) = geometry.and_then(|g| g.pos) {
            attrs = attrs.with_position(PhysicalPosition::new(x, y));
        }
        let window = match el.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                log::error!("failed to create window: {e}");
                return adopt;
            }
        };
        let title = if first { self.cli.title.clone() } else { None };
        let clip = self.clip.upgrade().unwrap_or_else(|| Rc::new(RefCell::new(Clip::new(&window))));
        self.clip = Rc::downgrade(&clip);
        let mut tw = match TermWindow::new(window.clone(), &self.cfg, self.spawner.clone(), title, clip) {
            Ok(t) => t,
            Err(e) => {
                log::error!("failed to initialise renderer: {e}");
                return adopt;
            }
        };
        let layout_cfg = layout.as_ref().and_then(|l| self.cfg.layouts.get(l)).cloned();
        let profile = self.cli.profile.clone().unwrap_or_else(|| "default".into());
        if let Some(d) = adopt {
            tw.adopt(*d);
        } else {
        match layout_cfg {
            Some(mut l) => {
                if let (true, Some(c), Some(tab)) = (first, &self.startup.command, l.tabs.first_mut()) {
                    *first_command(&mut tab.root) = Some(c.clone());
                }
                tw.open_layout(&self.cfg, &l, cwd.clone(), &profile)
            }
            None => {
                let opts = SpawnOptions {
                    command: if first { self.startup.command.clone() } else { None },
                    cwd: cwd.clone(),
                    profile,
                    ..Default::default()
                };
                tw.open_tab(&self.cfg, opts);
            }
        }
        }
        if tw.tabs.is_empty() {
            log::error!("no terminal could be started");
            return None;
        }
        if first && self.cli.hidden {
            tw.minimize_on_start();
        }
        log::info!("window {:?} created", window.id());
        window.request_redraw();
        self.windows.insert(window.id(), tw);
        None
    }

    fn process(&mut self, el: &ActiveEventLoop) {
        let mut reqs = Vec::new();
        for (id, w) in self.windows.iter_mut() {
            reqs.extend(w.requests.drain(..).map(|r| (*id, r)));
        }
        for (src, r) in reqs {
            match r {
                AppRequest::NewWindow { layout, cwd } => {
                    self.create_window(el, layout, cwd, false, None);
                }
                AppRequest::Detach(d) => {
                    if let Some(d) = self.create_window(el, None, None, false, Some(d)) {
                        match self.windows.get_mut(&src) {
                            Some(w) => {
                                w.adopt(*d);
                                w.set_status("Could not open a new window for the tab".into());
                            }
                            None => log::error!("detached tab dropped: source window is gone"),
                        }
                    }
                }
                AppRequest::SaveConfig(c) => {
                    let mut c = *c;
                    c.path = self.cfg.path.clone();
                    c.on_disk = self.cfg.on_disk.take();
                    c.reload_keymap();
                    let status = match c.save() {
                        Ok(backup) => backup.map(|b| format!("Previous config kept as {}", b.display())),
                        Err(e) => {
                            log::error!("failed to save config: {e}");
                            Some(format!("Failed to save config: {e}"))
                        }
                    };
                    self.cfg = c;
                    for w in self.windows.values_mut() {
                        w.apply_config(&self.cfg);
                        if let Some(s) = &status {
                            w.set_status(s.clone());
                        }
                    }
                }
            }
        }
        #[cfg(target_os = "macos")]
        self.quit_step();
        self.windows.retain(|id, w| {
            if w.should_close {
                log::info!("window {id:?} closed");
            }
            !w.should_close
        });
        if self.windows.is_empty() && self.started {
            el.exit();
        }
    }
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.started {
            return;
        }
        let use_default = self.startup.command.is_none() && self.cfg.layouts.contains_key("default");
        let layout = self.cli.layout.clone().or_else(|| use_default.then(|| "default".to_string()));
        let cwd = self.cli.working_directory.clone();
        self.create_window(el, layout, cwd, true, None);
        self.started = true;
        if self.cli.select_layout {
            if let Some(w) = self.windows.values_mut().next() {
                w.open_launcher();
            }
        }
        if self.windows.is_empty() {
            el.exit();
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if let Some(w) = self.windows.get_mut(&id) {
            w.handle_window_event(&event, &self.cfg);
        }
        self.process(el);
    }

    fn user_event(&mut self, el: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::Wakeup => {}
            #[cfg(target_os = "macos")]
            UserEvent::Quit => {
                let mut asked = Vec::new();
                for (id, w) in self.windows.iter_mut().filter(|(_, w)| w.asks_before_closing(&self.cfg)) {
                    w.request_close(&self.cfg);
                    w.show();
                    asked.push(*id);
                }
                self.quitting = Some(asked);
            }
        }
        while let Ok((tid, ev)) = self.rx.try_recv() {
            if let Some(w) = self.windows.values_mut().find(|w| w.terminals.contains_key(&tid)) {
                w.handle_term_event(tid, ev, &self.cfg);
            }
        }
        self.process(el);
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        #[cfg(target_os = "macos")]
        quit::set_ask(self.windows.values().any(|w| w.asks_before_closing(&self.cfg)));
        let mut next: Option<Instant> = None;
        for w in self.windows.values_mut() {
            if let Some(t) = w.tick(&self.cfg) {
                next = Some(next.map_or(t, |n| n.min(t)));
            }
        }
        el.set_control_flow(match next {
            Some(t) => ControlFlow::WaitUntil(t),
            None => ControlFlow::Wait,
        });
    }
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    let cli = Cli::parse();
    if cli.print_default_config {
        match toml::to_string_pretty(&Config::default()) {
            Ok(s) => println!("{s}"),
            Err(e) => eprintln!("error: {e}"),
        }
        return;
    }
    if let Some(source) = &cli.import_terminator {
        let target = cli.config.clone().unwrap_or_else(config::default_config_path);
        if let Err(e) = import::run_import(source.as_deref(), &target) {
            eprintln!("terminator-rs: import failed: {e}");
            std::process::exit(1);
        }
        return;
    }
    #[cfg(target_os = "macos")]
    finder::prepare();
    let cfg = Config::load(cli.config.as_deref());
    let startup = match validate_cli(&cli, &cfg) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("terminator-rs: {e}");
            std::process::exit(2);
        }
    };
    let event_loop = match EventLoop::<UserEvent>::with_user_event().build() {
        Ok(el) => el,
        Err(e) => {
            eprintln!("terminator-rs: cannot create event loop: {e}");
            std::process::exit(1);
        }
    };
    #[cfg(target_os = "macos")]
    {
        let proxy = std::sync::Mutex::new(event_loop.create_proxy());
        quit::install(move || {
            if let Ok(p) = proxy.lock() {
                let _ = p.send_event(UserEvent::Quit);
            }
        });
    }
    let (tx, rx) = mpsc::channel();
    let spawner = Spawner::new(tx, event_loop.create_proxy());
    let mut app = App { cfg, cli, startup, windows: HashMap::new(), spawner, rx, started: false, clip: Weak::new(), #[cfg(target_os = "macos")] quitting: None };
    if let Err(e) = event_loop.run_app(&mut app) {
        eprintln!("terminator-rs: {e}");
        std::process::exit(1);
    }
    if app.windows.is_empty() {
        terminal::wait_for_shells();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn geometry() {
        let g = parse_geometry("800x600+10-20").unwrap();
        assert_eq!((g.w, g.h, g.pos), (800, 600, Some((10, -20))));
        assert!(parse_geometry("800x600").unwrap().pos.is_none());
        assert!(parse_geometry("abc").is_err());
        assert!(parse_geometry("10x10").is_err());
    }

    #[test]
    fn import_path_is_optional() {
        let parse = |args: &[&str]| Cli::try_parse_from(args).unwrap().import_terminator;
        assert_eq!(parse(&["trs"]), None);
        assert_eq!(parse(&["trs", "--import-terminator"]), Some(None));
        assert_eq!(parse(&["trs", "--import-terminator", "/x"]), Some(Some(PathBuf::from("/x"))));
    }

    #[test]
    fn quoting() {
        assert_eq!(shell_quote("ls"), "ls");
        assert_eq!(shell_quote("a b"), "'a b'");
        assert_eq!(shell_quote("it's"), "'it'\\''s'");
    }
}
