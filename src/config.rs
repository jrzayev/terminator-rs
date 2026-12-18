use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::keys::{default_keybindings, Keymap};

pub const MAX_SCROLLBACK: usize = 100_000;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CursorShapeCfg {
    Block,
    Underline,
    Ibeam,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ExitAction {
    Close,
    Restart,
    Hold,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ScrollbarPosition {
    Right,
    Left,
    Hidden,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TabPosition {
    Top,
    Bottom,
    Hidden,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FocusMode {
    Click,
    Mouse,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    Auto,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WindowState {
    Normal,
    Maximise,
    Fullscreen,
}

/// Horizontal = panes stacked top/bottom, Vertical = panes side by side.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Orientation {
    Horizontal,
    Vertical,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct CustomCommand {
    pub name: String,
    pub command: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

/// Write 0.8 instead of 0.800000011920929.
fn short_f32<S: serde::Serializer>(v: &f32, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_f64(v.to_string().parse().unwrap_or(f64::from(*v)))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct GlobalConfig {
    pub window_width: u32,
    pub window_height: u32,
    pub window_state: WindowState,
    pub theme: ThemeMode,
    pub borderless: bool,
    pub always_on_top: bool,
    pub tab_position: TabPosition,
    pub always_show_tabs: bool,
    pub close_button_on_tab: bool,
    pub homogeneous_tabbar: bool,
    #[serde(serialize_with = "short_f32")]
    pub handle_size: f32,
    pub focus: FocusMode,
    #[serde(serialize_with = "short_f32")]
    pub inactive_color_offset: f32,
    pub title_hide_sizetext: bool,
    pub title_use_system_font: bool,
    #[serde(serialize_with = "short_f32")]
    pub title_font_size: f32,
    pub suppress_multiple_term_dialog: bool,
    pub title_transmit_fg_color: String,
    pub title_transmit_bg_color: String,
    pub title_receive_fg_color: String,
    pub title_receive_bg_color: String,
    pub title_inactive_fg_color: String,
    pub title_inactive_bg_color: String,
    pub case_sensitive: bool,
    pub link_single_click: bool,
    pub fallback_fonts: Vec<String>,
    pub custom_commands: Vec<CustomCommand>,
}

impl Default for GlobalConfig {
    fn default() -> Self {
        Self {
            window_width: 1000,
            window_height: 650,
            window_state: WindowState::Normal,
            theme: ThemeMode::Auto,
            borderless: false,
            always_on_top: false,
            tab_position: TabPosition::Top,
            always_show_tabs: false,
            close_button_on_tab: true,
            homogeneous_tabbar: true,
            handle_size: 1.0,
            focus: FocusMode::Click,
            inactive_color_offset: 0.8,
            title_hide_sizetext: false,
            title_use_system_font: true,
            title_font_size: 12.0,
            suppress_multiple_term_dialog: false,
            title_transmit_fg_color: "#ffffff".into(),
            title_transmit_bg_color: "#c80003".into(),
            title_receive_fg_color: "#ffffff".into(),
            title_receive_bg_color: "#0076c9".into(),
            title_inactive_fg_color: "#000000".into(),
            title_inactive_bg_color: "#c0bebf".into(),
            case_sensitive: true,
            link_single_click: false,
            fallback_fonts: Vec::new(),
            custom_commands: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Profile {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub use_system_font: Option<bool>,
    pub font: String,
    #[serde(serialize_with = "short_f32")]
    pub font_size: f32,
    #[serde(serialize_with = "short_f32")]
    pub line_height: f32,
    #[serde(serialize_with = "short_f32")]
    pub padding: f32,
    pub foreground_color: String,
    pub background_color: String,
    pub cursor_color: String,
    pub selection_color: String,
    pub bold_is_bright: bool,
    pub palette: Vec<String>,
    pub cursor_shape: CursorShapeCfg,
    pub cursor_blink: bool,
    pub scrollback_lines: usize,
    pub scrollback_infinite: bool,
    pub scroll_on_output: bool,
    pub scroll_on_keystroke: bool,
    pub scrollbar_position: ScrollbarPosition,
    pub show_titlebar: bool,
    pub use_custom_command: bool,
    pub custom_command: String,
    pub login_shell: bool,
    pub exit_action: ExitAction,
    pub copy_on_selection: bool,
    pub word_chars: String,
    pub visible_bell: bool,
    pub urgent_bell: bool,
    pub icon_bell: bool,
    #[serde(serialize_with = "short_f32")]
    pub background_darkness: f32,
    pub option_as_meta: bool,
    pub env: BTreeMap<String, String>,
}

pub const DEFAULT_PALETTE: [&str; 16] = [
    "#2e3436", "#cc0000", "#4e9a06", "#c4a000", "#3465a4", "#75507b", "#06989a", "#d3d7cf",
    "#555753", "#ef2929", "#8ae234", "#fce94f", "#729fcf", "#ad7fa8", "#34e2e2", "#eeeeec",
];

impl Default for Profile {
    fn default() -> Self {
        Self {
            use_system_font: None,
            font: String::new(),
            font_size: 13.0,
            line_height: 1.0,
            padding: 1.0,
            foreground_color: "#aaaaaa".into(),
            background_color: "#000000".into(),
            cursor_color: "#aaaaaa".into(),
            selection_color: String::new(),
            bold_is_bright: false,
            palette: DEFAULT_PALETTE.iter().map(|s| s.to_string()).collect(),
            cursor_shape: CursorShapeCfg::Block,
            cursor_blink: true,
            scrollback_lines: 500,
            scrollback_infinite: false,
            scroll_on_output: false,
            scroll_on_keystroke: true,
            scrollbar_position: ScrollbarPosition::Right,
            show_titlebar: true,
            use_custom_command: false,
            custom_command: String::new(),
            login_shell: false,
            exit_action: ExitAction::Close,
            copy_on_selection: false,
            word_chars: "-,./?%&#:_".into(),
            visible_bell: false,
            urgent_bell: false,
            icon_bell: true,
            background_darkness: 1.0,
            option_as_meta: false,
            env: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(untagged, deny_unknown_fields)]
pub enum LayoutNode {
    Split {
        split: Orientation,
        #[serde(default = "half", serialize_with = "short_f32")]
        ratio: f32,
        first: Box<LayoutNode>,
        second: Box<LayoutNode>,
    },
    Terminal {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        command: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        directory: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        profile: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        group: Option<String>,
    },
}

fn half() -> f32 {
    0.5
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct LayoutTab {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub root: LayoutNode,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct LayoutConfig {
    pub tabs: Vec<LayoutTab>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub global: GlobalConfig,
    pub keybindings: BTreeMap<String, String>,
    pub profiles: BTreeMap<String, Profile>,
    pub layouts: BTreeMap<String, LayoutConfig>,
    #[serde(skip)]
    pub keymap: Keymap,
    #[serde(skip)]
    pub path: PathBuf,
    /// File content that can be replaced without losing anything.
    #[serde(skip)]
    pub on_disk: Option<Vec<u8>>,
}

impl Default for Config {
    fn default() -> Self {
        let mut profiles = BTreeMap::new();
        profiles.insert("default".to_string(), Profile::default());
        let keybindings = default_keybindings();
        let keymap = Keymap::build(&keybindings).unwrap_or_default();
        Self {
            global: GlobalConfig::default(),
            keybindings,
            profiles,
            layouts: BTreeMap::new(),
            keymap,
            path: default_config_path(),
            on_disk: None,
        }
    }
}

/// `$XDG_CONFIG_HOME` or `~/.config`; an empty or relative value is ignored.
pub fn config_home() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| dirs::home_dir().unwrap_or_else(|| PathBuf::from(".")).join(".config"))
}

pub fn default_config_path() -> PathBuf {
    config_home().join("terminator-rs").join("config.toml")
}

/// First backup name of `path` that is not taken yet.
fn free_backup(path: &Path) -> PathBuf {
    let first = path.with_extension("toml.bak");
    if !first.exists() {
        return first;
    }
    (2..).map(|n| path.with_extension(format!("toml.bak{n}"))).find(|p| !p.exists()).unwrap_or(first)
}

/// Follow symlinks so saving updates the target instead of replacing the link.
fn resolve_link(path: &Path) -> PathBuf {
    let mut p = path.to_path_buf();
    for _ in 0..16 {
        match std::fs::read_link(&p) {
            Ok(t) if t.is_absolute() => p = t,
            Ok(t) => p = p.parent().map(|d| d.join(&t)).unwrap_or(t),
            Err(_) => break,
        }
    }
    p
}

/// Create a new owner-only file; never overwrites or follows an existing path.
pub fn write_private(path: &Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts.open(path)?.write_all(data)
}

/// Read one face of a font file, rejecting anything the renderer cannot parse.
pub fn read_font(path: &Path, index: u32) -> Result<Vec<u8>, String> {
    if !path.is_file() {
        return Err("file not found".into());
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    ab_glyph::FontRef::try_from_slice_and_index(&bytes, index).map_err(|_| "not a usable TTF/OTF font".to_string())?;
    Ok(bytes)
}

pub fn parse_color(s: &str) -> Option<[u8; 3]> {
    let h = s.trim().strip_prefix('#')?;
    if !h.is_ascii() {
        return None;
    }
    match h.len() {
        6 => Some([
            u8::from_str_radix(&h[0..2], 16).ok()?,
            u8::from_str_radix(&h[2..4], 16).ok()?,
            u8::from_str_radix(&h[4..6], 16).ok()?,
        ]),
        3 => {
            let d = |i: usize| u8::from_str_radix(&h[i..i + 1], 16).ok().map(|v| v * 17);
            Some([d(0)?, d(1)?, d(2)?])
        }
        _ => None,
    }
}

fn check_color(field: &str, v: &str, errs: &mut Vec<String>) {
    if parse_color(v).is_none() {
        errs.push(format!("{field}: invalid color '{v}' (expected #rrggbb)"));
    }
}

fn check_range(field: &str, v: f32, lo: f32, hi: f32, errs: &mut Vec<String>) {
    if !v.is_finite() || v < lo || v > hi {
        errs.push(format!("{field}: {v} out of range [{lo}, {hi}]"));
    }
}

fn check_text(field: &str, v: &str, max: usize, errs: &mut Vec<String>) {
    if v.chars().count() > max {
        errs.push(format!("{field}: longer than {max} characters"));
    }
    if v.chars().any(|c| c == '\0') {
        errs.push(format!("{field}: contains NUL byte"));
    }
}

pub fn valid_name(v: &str) -> bool {
    !v.is_empty() && v.chars().count() <= 64 && !v.chars().any(char::is_control)
}

fn check_name(field: &str, v: &str, errs: &mut Vec<String>) {
    if !valid_name(v) {
        errs.push(format!("{field}: invalid name '{v}'"));
    }
}

impl Profile {
    pub fn system_font(&self) -> bool {
        self.use_system_font.unwrap_or(self.font.is_empty())
    }

    pub fn validate(&self, name: &str, errs: &mut Vec<String>) {
        let p = format!("profiles.{name}");
        check_text(&format!("{p}.font"), &self.font, 4096, errs);
        check_range(&format!("{p}.font_size"), self.font_size, 4.0, 200.0, errs);
        check_range(&format!("{p}.line_height"), self.line_height, 0.8, 3.0, errs);
        check_range(&format!("{p}.padding"), self.padding, 0.0, 100.0, errs);
        check_range(&format!("{p}.background_darkness"), self.background_darkness, 0.0, 1.0, errs);
        check_color(&format!("{p}.foreground_color"), &self.foreground_color, errs);
        check_color(&format!("{p}.background_color"), &self.background_color, errs);
        check_color(&format!("{p}.cursor_color"), &self.cursor_color, errs);
        if !self.selection_color.is_empty() {
            check_color(&format!("{p}.selection_color"), &self.selection_color, errs);
        }
        if self.palette.len() != 16 {
            errs.push(format!("{p}.palette: expected 16 colors, got {}", self.palette.len()));
        }
        for (i, c) in self.palette.iter().enumerate() {
            check_color(&format!("{p}.palette[{i}]"), c, errs);
        }
        if self.scrollback_lines > MAX_SCROLLBACK {
            errs.push(format!("{p}.scrollback_lines: max is {MAX_SCROLLBACK}"));
        }
        check_text(&format!("{p}.custom_command"), &self.custom_command, 4096, errs);
        check_text(&format!("{p}.word_chars"), &self.word_chars, 256, errs);
        for (k, v) in &self.env {
            if k.is_empty() || k.contains('=') || k.contains('\0') {
                errs.push(format!("{p}.env: invalid variable name '{k}'"));
            }
            check_text(&format!("{p}.env.{k}"), v, 4096, errs);
        }
    }
}

impl LayoutNode {
    pub fn drop_unknown_profiles(&mut self, profiles: &BTreeMap<String, Profile>) {
        match self {
            LayoutNode::Terminal { profile, .. } => {
                if profile.as_ref().is_some_and(|p| !profiles.contains_key(p)) {
                    *profile = None;
                }
            }
            LayoutNode::Split { first, second, .. } => {
                first.drop_unknown_profiles(profiles);
                second.drop_unknown_profiles(profiles);
            }
        }
    }

    fn validate(&self, path: &str, profiles: &BTreeMap<String, Profile>, depth: usize, errs: &mut Vec<String>) {
        if depth > 32 {
            errs.push(format!("{path}: layout nested too deeply"));
            return;
        }
        match self {
            LayoutNode::Split { ratio, first, second, .. } => {
                check_range(&format!("{path}.ratio"), *ratio, 0.05, 0.95, errs);
                first.validate(&format!("{path}.first"), profiles, depth + 1, errs);
                second.validate(&format!("{path}.second"), profiles, depth + 1, errs);
            }
            LayoutNode::Terminal { command, directory, profile, title, group } => {
                if let Some(c) = command {
                    check_text(&format!("{path}.command"), c, 4096, errs);
                }
                if let Some(d) = directory {
                    check_text(&format!("{path}.directory"), d, 4096, errs);
                }
                if let Some(p) = profile {
                    if !profiles.contains_key(p) {
                        errs.push(format!("{path}.profile: unknown profile '{p}'"));
                    }
                }
                if let Some(t) = title {
                    check_text(&format!("{path}.title"), t, 256, errs);
                }
                if let Some(g) = group {
                    check_name(&format!("{path}.group"), g, errs);
                }
            }
        }
    }
}

impl Config {
    /// Fonts that `known` does not use yet must load. Others only fall back when their file is gone.
    pub fn check_new_fonts(&self, known: &Config) -> Result<(), Vec<String>> {
        let mut errs = Vec::new();
        for (name, p) in &self.profiles {
            if p.font.is_empty() || known.profiles.values().any(|k| k.font == p.font) {
                continue;
            }
            if let Err(e) = read_font(Path::new(&p.font), 0) {
                errs.push(format!("profiles.{name}.font: '{}': {e}", p.font));
            }
        }
        if errs.is_empty() { Ok(()) } else { Err(errs) }
    }

    /// Remove a profile; layouts that used it fall back to the default one.
    pub fn remove_profile(&mut self, name: &str) {
        self.profiles.remove(name);
        for tab in self.layouts.values_mut().flat_map(|l| &mut l.tabs) {
            tab.root.drop_unknown_profiles(&self.profiles);
        }
    }

    pub fn validate(&self) -> Result<(), Vec<String>> {
        let mut errs = Vec::new();
        let g = &self.global;
        if !(200..=20000).contains(&g.window_width) || !(150..=20000).contains(&g.window_height) {
            errs.push("global.window_width/height out of range".into());
        }
        check_range("global.handle_size", g.handle_size, 0.0, 20.0, &mut errs);
        check_range("global.inactive_color_offset", g.inactive_color_offset, 0.0, 1.0, &mut errs);
        check_range("global.title_font_size", g.title_font_size, 6.0, 48.0, &mut errs);
        for (f, v) in [
            ("title_transmit_fg_color", &g.title_transmit_fg_color),
            ("title_transmit_bg_color", &g.title_transmit_bg_color),
            ("title_receive_fg_color", &g.title_receive_fg_color),
            ("title_receive_bg_color", &g.title_receive_bg_color),
            ("title_inactive_fg_color", &g.title_inactive_fg_color),
            ("title_inactive_bg_color", &g.title_inactive_bg_color),
        ] {
            check_color(&format!("global.{f}"), v, &mut errs);
        }
        for f in &g.fallback_fonts {
            check_text("global.fallback_fonts", f, 4096, &mut errs);
        }
        for (i, c) in g.custom_commands.iter().enumerate() {
            check_name(&format!("global.custom_commands[{i}].name"), &c.name, &mut errs);
            check_text(&format!("global.custom_commands[{i}].command"), &c.command, 4096, &mut errs);
        }
        if !self.profiles.contains_key("default") {
            errs.push("profiles: a 'default' profile is required".into());
        }
        for (name, p) in &self.profiles {
            check_name("profiles", name, &mut errs);
            p.validate(name, &mut errs);
        }
        if let Err(e) = Keymap::build(&self.keybindings) {
            errs.extend(e);
        }
        for (name, l) in &self.layouts {
            check_name("layouts", name, &mut errs);
            if l.tabs.is_empty() || l.tabs.len() > 64 {
                errs.push(format!("layouts.{name}: needs 1..64 tabs"));
            }
            for (i, t) in l.tabs.iter().enumerate() {
                if let Some(title) = &t.title {
                    check_text(&format!("layouts.{name}.tabs[{i}].title"), title, 256, &mut errs);
                }
                t.root.validate(&format!("layouts.{name}.tabs[{i}].root"), &self.profiles, 0, &mut errs);
            }
        }
        if errs.is_empty() {
            Ok(())
        } else {
            Err(errs)
        }
    }

    fn finalize(&mut self) {
        let mut merged = default_keybindings();
        for (k, v) in &self.keybindings {
            merged.insert(k.clone(), v.clone());
        }
        self.keybindings = merged;
        self.keymap = Keymap::build(&self.keybindings).unwrap_or_default();
    }

    pub fn load(path: Option<&Path>) -> Config {
        let path = path.map(Path::to_path_buf).unwrap_or_else(default_config_path);
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                log::info!("config not found at {}, using defaults", path.display());
                return Config { path, ..Config::default() };
            }
            Err(e) => {
                log::error!("failed to read config {}: {e}", path.display());
                return Config { path, ..Config::default() };
            }
        };
        match Self::from_toml(&text) {
            Ok(mut c) => {
                c.path = path;
                // comments and formatting of a hand-written file would be lost
                c.on_disk = toml::to_string_pretty(&c).ok().filter(|t| *t == text).map(String::into_bytes);
                c
            }
            Err(errs) => {
                for e in errs {
                    log::error!("config {}: {e}", path.display());
                }
                log::warn!("falling back to default config");
                Config { path, ..Config::default() }
            }
        }
    }

    pub fn from_toml(text: &str) -> Result<Config, Vec<String>> {
        let mut c: Config = toml::from_str(text).map_err(|e| vec![e.to_string()])?;
        c.finalize();
        c.validate()?;
        Ok(c)
    }

    /// Write the config. Returns the backup made when the file had content this process never saw.
    pub fn save(&mut self) -> anyhow::Result<Option<PathBuf>> {
        if let Err(e) = self.validate() {
            anyhow::bail!("invalid config: {}", e.join("; "));
        }
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = toml::to_string_pretty(self)?;
        let backup = self.backup_unseen(&text)?;
        let dest = resolve_link(&self.path);
        let tmp = dest.with_extension("toml.tmp");
        let _ = std::fs::remove_file(&tmp);
        write_private(&tmp, text.as_bytes())?;
        if let Ok(meta) = std::fs::metadata(&dest) {
            let _ = std::fs::set_permissions(&tmp, meta.permissions());
        }
        std::fs::rename(&tmp, &dest)?;
        self.on_disk = Some(text.into_bytes());
        log::info!("config saved to {}", self.path.display());
        Ok(backup)
    }

    /// Keep a copy of an invalid or hand-written config and of changes made outside this process.
    fn backup_unseen(&mut self, new: &str) -> anyhow::Result<Option<PathBuf>> {
        let bytes = match std::fs::read(&self.path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => anyhow::bail!("cannot read {}: {e}", self.path.display()),
        };
        if bytes.is_empty() || bytes == new.as_bytes() || self.on_disk.as_ref() == Some(&bytes) {
            return Ok(None);
        }
        let backup = free_backup(&self.path);
        if let Err(e) = std::fs::copy(&self.path, &backup) {
            let _ = std::fs::remove_file(&backup);
            anyhow::bail!("cannot back up {}: {e}", self.path.display());
        }
        // one backup is enough when the save itself fails
        self.on_disk = Some(bytes);
        log::warn!("previous config {} kept as {}", self.path.display(), backup.display());
        Ok(Some(backup))
    }

    pub fn profile(&self, name: &str) -> &Profile {
        self.profiles
            .get(name)
            .or_else(|| self.profiles.get("default"))
            .expect("default profile exists")
    }

    pub fn profile_names(&self) -> Vec<String> {
        self.profiles.keys().cloned().collect()
    }

    pub fn reload_keymap(&mut self) {
        self.finalize();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_valid() {
        Config::default().validate().unwrap();
    }

    #[test]
    fn roundtrip() {
        let mut c = Config::default();
        c.layouts.insert(
            "dev".into(),
            LayoutConfig {
                tabs: vec![LayoutTab {
                    title: Some("t".into()),
                    root: LayoutNode::Split {
                        split: Orientation::Vertical,
                        ratio: 0.5,
                        first: Box::new(LayoutNode::Terminal {
                            command: Some("top".into()),
                            directory: None,
                            profile: None,
                            title: None,
                            group: Some("g".into()),
                        }),
                        second: Box::new(LayoutNode::Terminal {
                            command: None,
                            directory: None,
                            profile: None,
                            title: None,
                            group: None,
                        }),
                    },
                }],
            },
        );
        let text = toml::to_string_pretty(&c).unwrap();
        let back = Config::from_toml(&text).unwrap();
        assert_eq!(back.layouts, c.layouts);
        assert_eq!(back.profiles, c.profiles);
    }

    #[test]
    fn rejects_bad_values() {
        let text = "[profiles.default]\nfont_size = 1000.0\nforeground_color = \"red\"\n";
        let errs = Config::from_toml(text).unwrap_err();
        assert!(errs.iter().any(|e| e.contains("font_size")));
        assert!(errs.iter().any(|e| e.contains("foreground_color")));
    }

    #[test]
    fn broken_fonts_do_not_discard_the_config() {
        let path = std::env::temp_dir().join(format!("trs-font-{}", std::process::id()));
        std::fs::write(&path, "not a font").unwrap();
        assert_eq!(read_font(&path, 0).unwrap_err(), "not a usable TTF/OTF font");
        let text = format!("[global]\nwindow_width = 777\nfallback_fonts = [{path:?}]\n[profiles.default]\nfont = \"/gone.ttf\"\n");
        let c = Config::from_toml(&text).unwrap();
        assert_eq!(c.global.window_width, 777);
        assert!(c.check_new_fonts(&c).is_ok());
        let mut changed = c.clone();
        changed.profiles.get_mut("default").unwrap().font = path.to_string_lossy().into_owned();
        assert!(changed.check_new_fonts(&c).unwrap_err()[0].contains("not a usable TTF/OTF font"));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn removing_a_profile_frees_layouts() {
        let text = "[profiles.default]\n[profiles.work]\n[[layouts.l.tabs]]\nroot = { split = \"vertical\", first = { profile = \"work\" }, second = { profile = \"default\" } }\n";
        let mut c = Config::from_toml(text).unwrap();
        c.remove_profile("work");
        c.validate().unwrap();
        let LayoutNode::Split { first, second, .. } = &c.layouts["l"].tabs[0].root else { panic!() };
        assert!(matches!(**first, LayoutNode::Terminal { profile: None, .. }));
        assert!(matches!(&**second, LayoutNode::Terminal { profile: Some(p), .. } if p == "default"));
    }

    #[test]
    fn name_limits_count_characters() {
        assert!(valid_name(&"\u{448}".repeat(64)));
        assert!(!valid_name(&"\u{448}".repeat(65)));
        assert!(!valid_name(""));
        let mut errs = Vec::new();
        check_text("title", &"\u{448}".repeat(256), 256, &mut errs);
        assert!(errs.is_empty());
        check_text("title", &"\u{448}".repeat(257), 256, &mut errs);
        assert_eq!(errs.len(), 1);
    }

    #[test]
    fn floats_are_written_short() {
        let text = toml::to_string_pretty(&Config::default()).unwrap();
        assert!(text.contains("inactive_color_offset = 0.8\n"), "{text}");
    }

    #[cfg(unix)]
    #[test]
    fn save_keeps_file_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("trs-perm-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("config.toml");
        let mut c = Config { path: path.clone(), ..Config::default() };
        let mode = || std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        c.save().unwrap();
        assert_eq!(mode(), 0o600);
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640)).unwrap();
        c.save().unwrap();
        assert_eq!(mode(), 0o640);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_unknown_field() {
        assert!(Config::from_toml("[global]\nnope = 1\n").is_err());
    }

    #[test]
    fn layout_rejects_typos() {
        let ok = "[layouts.dev]\n[[layouts.dev.tabs]]\n[layouts.dev.tabs.root]\nsplit = \"vertical\"\n[layouts.dev.tabs.root.first]\ncommand = \"top\"\n[layouts.dev.tabs.root.second]\n";
        assert!(Config::from_toml(ok).is_ok());
        assert!(Config::from_toml(&ok.replace("split =", "splt =")).is_err());
        assert!(Config::from_toml(&ok.replace("command =", "comand =")).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn save_updates_symlink_target() {
        let dir = std::env::temp_dir().join(format!("trs-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let real = dir.join("real.toml");
        let link = dir.join("config.toml");
        std::fs::write(&real, "").unwrap();
        std::os::unix::fs::symlink("real.toml", &link).unwrap();
        let mut c = Config { path: link.clone(), ..Config::default() };
        c.global.window_width = 1234;
        c.save().unwrap();
        assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert_eq!(Config::from_toml(&std::fs::read_to_string(&real).unwrap()).unwrap().global.window_width, 1234);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn failing_save_keeps_one_backup() {
        let dir = std::env::temp_dir().join(format!("trs-fail-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("c.toml.tmp")).unwrap();
        let path = dir.join("c.toml");
        std::fs::write(&path, b"# \xff\n").unwrap();
        let mut c = Config { path, ..Config::default() };
        for _ in 0..3 {
            assert!(c.save().is_err());
        }
        assert!(dir.join("c.toml.bak").exists());
        assert!(!dir.join("c.toml.bak2").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_backs_up_unseen_content() {
        let dir = std::env::temp_dir().join(format!("trs-cfg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        let bad = "[global]\nnope = 1\n";
        std::fs::write(&path, bad).unwrap();
        let mut c = Config::load(Some(&path));
        assert_eq!(c.save().unwrap(), Some(dir.join("config.toml.bak")));
        assert_eq!(std::fs::read_to_string(dir.join("config.toml.bak")).unwrap(), bad);
        let mut c = Config::load(Some(&path));
        c.global.window_width = 1001;
        assert_eq!(c.save().unwrap(), None);
        c.global.window_width = 1002;
        assert_eq!(c.save().unwrap(), None);
        let edited = "# by hand\n[global]\nwindow_width = 900\n";
        std::fs::write(&path, edited).unwrap();
        assert_eq!(c.save().unwrap(), Some(dir.join("config.toml.bak2")));
        assert_eq!(std::fs::read_to_string(dir.join("config.toml.bak2")).unwrap(), edited);
        assert_eq!(std::fs::read_to_string(dir.join("config.toml.bak")).unwrap(), bad);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
