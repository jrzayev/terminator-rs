use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::config::{
    config_home,
    read_font, valid_name, Config, CursorShapeCfg, CustomCommand, ExitAction, FocusMode, LayoutConfig, LayoutNode, LayoutTab, Orientation,
    Profile, ScrollbarPosition, TabPosition, WindowState, MAX_SCROLLBACK,
};
use crate::gtk::{mono_font_file, split_pango};
use crate::keys::{Action, KeyCombo};

/// One ConfigObj section: ordered values and child sections.
#[derive(Debug, Default, Clone)]
pub struct Section {
    pub values: BTreeMap<String, String>,
    pub lists: BTreeMap<String, Vec<String>>,
    pub children: Vec<(String, Section)>,
}

impl Section {
    fn child(&self, name: &str) -> Option<&Section> {
        self.children.iter().find(|(n, _)| n == name).map(|(_, s)| s)
    }

    fn get(&self, key: &str) -> Option<&str> {
        self.values.get(key).map(String::as_str)
    }
}

fn unquote(v: &str) -> String {
    let v = v.trim();
    if v.len() >= 2 && ((v.starts_with('"') && v.ends_with('"')) || (v.starts_with('\'') && v.ends_with('\''))) {
        v[1..v.len() - 1].to_string()
    } else {
        v.to_string()
    }
}

/// Offset of the first `end` whose following text is accepted by `tail`.
fn find_end(s: &str, end: &str, tail: impl Fn(&str) -> bool) -> Option<usize> {
    s.char_indices().map(|(i, _)| i).find(|&i| s[i..].strip_prefix(end).is_some_and(|t| tail(t.trim_start())))
}

fn ends_line(tail: &str) -> bool {
    tail.is_empty() || tail.starts_with('#')
}

/// Split a value into unquoted list items, dropping a trailing comment.
fn parse_items(raw: &str) -> Vec<String> {
    let mut items = Vec::new();
    let mut rest = raw.trim();
    while !ends_line(rest) {
        let quote = ["\"", "'"].into_iter().find(|q| rest.starts_with(q));
        let close = quote.and_then(|q| find_end(&rest[1..], q, |t| ends_line(t) || t.starts_with(',')));
        let (item, after) = match close {
            Some(e) => (&rest[1..=e], &rest[e + 2..]),
            None => rest.split_at(rest.find([',', '#']).unwrap_or(rest.len())),
        };
        items.push(if close.is_some() { item } else { item.trim_end() }.to_string());
        match after.trim_start().strip_prefix(',') {
            Some(next) => rest = next.trim_start(),
            None => break,
        }
    }
    items
}

/// Parse Terminator's ConfigObj file format.
pub fn parse_configobj(text: &str) -> Result<Section, String> {
    let mut root = Section::default();
    let mut path: Vec<usize> = Vec::new();
    let mut lines = text.lines().enumerate();
    while let Some((no, raw)) = lines.next() {
        let line = raw.trim();
        if ends_line(line) {
            continue;
        }
        if line.starts_with('[') {
            let body = line.trim_start_matches('[');
            let depth = line.len() - body.len();
            let end = find_end(body, &"]".repeat(depth), ends_line);
            let Some(name) = end.map(|e| unquote(&body[..e])).filter(|n| !n.is_empty()) else {
                return Err(format!("line {}: malformed section header", no + 1));
            };
            if depth > path.len() + 1 {
                return Err(format!("line {}: section nested too deeply", no + 1));
            }
            path.truncate(depth - 1);
            let parent = section_at(&mut root, &path);
            parent.children.push((name, Section::default()));
            path.push(parent.children.len() - 1);
            continue;
        }
        let section = section_at(&mut root, &path);
        let Some((key, value)) = raw.split_once('=') else {
            section.values.insert(line.to_string(), "True".to_string());
            continue;
        };
        let (key, value) = (unquote(key), value.trim_start());
        if let Some(q) = ["\"\"\"", "'''"].into_iter().find(|q| value.starts_with(q)) {
            let mut text = String::new();
            let mut part = &value[q.len()..];
            while find_end(part, q, ends_line).is_none() {
                text.push_str(part);
                text.push('\n');
                part = lines.next().ok_or(format!("line {}: unterminated quotes", no + 1))?.1;
            }
            text.push_str(&part[..find_end(part, q, ends_line).unwrap_or(0)]);
            section.values.insert(key, text);
            continue;
        }
        let items = parse_items(value);
        section.values.insert(key.clone(), items.join(", "));
        section.lists.insert(key, items);
    }
    Ok(root)
}

fn section_at<'a>(root: &'a mut Section, path: &[usize]) -> &'a mut Section {
    let mut s = root;
    for &i in path {
        s = &mut s.children[i].1;
    }
    s
}

fn to_bool(v: &str) -> Option<bool> {
    match v.to_ascii_lowercase().as_str() {
        "true" | "yes" | "on" | "1" => Some(true),
        "false" | "no" | "off" | "0" => Some(false),
        _ => None,
    }
}

fn to_color(v: &str) -> Option<String> {
    let h = v.trim().strip_prefix('#')?;
    if !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    match h.len() {
        6 => Some(format!("#{}", h.to_ascii_lowercase())),
        3 => Some(format!("#{}", h.chars().flat_map(|c| [c, c]).collect::<String>().to_ascii_lowercase())),
        12 => Some(format!("#{}{}{}", &h[0..2], &h[4..6], &h[8..10]).to_ascii_lowercase()),
        _ => None,
    }
}

struct Ctx {
    warnings: Vec<String>,
}

impl Ctx {
    fn warn(&mut self, s: String) {
        log::debug!("import: {s}");
        self.warnings.push(s);
    }

    /// Report settings that have no equivalent.
    fn unsupported(&mut self, place: &str, sec: &Section, known: &[&str]) {
        for k in sec.values.keys().filter(|k| !known.contains(&k.as_str())) {
            self.warn(format!("{place}: '{k}' has no equivalent, skipped"));
        }
    }

    fn bool(&mut self, sec: &Section, key: &str, target: &mut bool) {
        if let Some(v) = sec.get(key) {
            match to_bool(v) {
                Some(b) => *target = b,
                None => self.warn(format!("{key}: invalid boolean '{v}'")),
            }
        }
    }

    fn color(&mut self, sec: &Section, key: &str, target: &mut String) {
        if let Some(v) = sec.get(key) {
            match to_color(v) {
                Some(c) => *target = c,
                None => self.warn(format!("{key}: unsupported color '{v}'")),
            }
        }
    }

    fn num<T: std::str::FromStr + PartialOrd + Copy>(&mut self, sec: &Section, key: &str, lo: T, hi: T, target: &mut T) {
        if let Some(v) = sec.get(key) {
            match v.trim().parse::<T>() {
                Ok(n) if n >= lo && n <= hi => *target = n,
                _ => self.warn(format!("{key}: value '{v}' ignored")),
            }
        }
    }
}

const GLOBAL_KEYS: [&str; 24] = [
    "always_on_top", "ask_before_closing", "borderless", "case_sensitive", "cell_height", "close_button_on_tab", "dbus",
    "enabled_plugins", "focus", "handle_size", "homogeneous_tabbar", "inactive_color_offset", "link_single_click",
    "suppress_multiple_term_dialog", "tab_position", "title_font", "title_hide_sizetext", "title_use_system_font",
    "title_inactive_bg_color", "title_inactive_fg_color", "title_receive_bg_color", "title_receive_fg_color",
    "title_transmit_bg_color", "title_transmit_fg_color",
];

const PROFILE_KEYS: [&str; 31] = [
    "allow_bold", "background_color", "background_darkness", "background_type", "bold_is_bright", "copy_on_selection",
    "cursor_bg_color", "cursor_blink", "cursor_color", "cursor_color_default", "cursor_shape", "custom_command",
    "exit_action", "font", "foreground_color", "icon_bell", "login_shell", "palette", "scroll_on_keystroke",
    "scroll_on_output", "scrollback_infinite", "scrollback_lines", "scrollbar_position", "show_titlebar", "urgent_bell",
    "use_custom_command", "use_system_font", "visible_bell", "word_chars", "cell_height", "cell_width",
];

const PLUGINS: [&str; 3] = ["CustomCommandsMenu", "ActivityWatch", "InactivityWatch"];

fn terminator_profile_base() -> Profile {
    Profile { foreground_color: "#aaaaaa".into(), scrollback_lines: 500, ..Profile::default() }
}

fn convert_profile(name: &str, sec: &Section, base: &Profile, cx: &mut Ctx) -> Profile {
    let mut p = base.clone();
    cx.color(sec, "foreground_color", &mut p.foreground_color);
    cx.color(sec, "background_color", &mut p.background_color);
    p.cursor_color = p.foreground_color.clone();
    match sec.get("cursor_color_default").and_then(to_bool) {
        Some(true) => {}
        Some(false) if sec.get("cursor_bg_color").is_some_and(|c| !c.is_empty()) => cx.color(sec, "cursor_bg_color", &mut p.cursor_color),
        _ => cx.color(sec, "cursor_color", &mut p.cursor_color),
    }
    if let Some(pal) = sec.get("palette") {
        let colors: Vec<Option<String>> = pal.split(':').map(to_color).collect();
        if colors.len() == 16 && colors.iter().all(Option::is_some) {
            p.palette = colors.into_iter().flatten().collect();
        } else {
            cx.warn(format!("profile {name}: palette must have 16 colors, ignored"));
        }
    }
    cx.bool(sec, "bold_is_bright", &mut p.bold_is_bright);
    match sec.get("cursor_shape") {
        Some("block") | None => {}
        Some("underline") => p.cursor_shape = CursorShapeCfg::Underline,
        Some("ibeam") => p.cursor_shape = CursorShapeCfg::Ibeam,
        Some(v) => cx.warn(format!("profile {name}: unknown cursor_shape '{v}'")),
    }
    cx.bool(sec, "cursor_blink", &mut p.cursor_blink);
    cx.num(sec, "scrollback_lines", 0, usize::MAX, &mut p.scrollback_lines);
    if p.scrollback_lines > MAX_SCROLLBACK {
        cx.warn(format!("profile {name}: scrollback_lines {} limited to {MAX_SCROLLBACK}", p.scrollback_lines));
        p.scrollback_lines = MAX_SCROLLBACK;
    }
    cx.bool(sec, "scrollback_infinite", &mut p.scrollback_infinite);
    cx.bool(sec, "scroll_on_output", &mut p.scroll_on_output);
    cx.bool(sec, "scroll_on_keystroke", &mut p.scroll_on_keystroke);
    match sec.get("scrollbar_position") {
        Some("right") | None => {}
        Some("left") => p.scrollbar_position = ScrollbarPosition::Left,
        Some("hidden") | Some("disabled") => p.scrollbar_position = ScrollbarPosition::Hidden,
        Some(v) => cx.warn(format!("profile {name}: unknown scrollbar_position '{v}'")),
    }
    cx.bool(sec, "show_titlebar", &mut p.show_titlebar);
    cx.bool(sec, "use_custom_command", &mut p.use_custom_command);
    if let Some(c) = sec.get("custom_command") {
        p.custom_command = c.to_string();
    }
    cx.bool(sec, "login_shell", &mut p.login_shell);
    match sec.get("exit_action") {
        Some("close") | None => {}
        Some("restart") => p.exit_action = ExitAction::Restart,
        Some("hold") => p.exit_action = ExitAction::Hold,
        Some(v) => cx.warn(format!("profile {name}: unknown exit_action '{v}'")),
    }
    cx.bool(sec, "copy_on_selection", &mut p.copy_on_selection);
    if let Some(w) = sec.get("word_chars") {
        p.word_chars = w.to_string();
    }
    cx.bool(sec, "visible_bell", &mut p.visible_bell);
    cx.bool(sec, "urgent_bell", &mut p.urgent_bell);
    cx.bool(sec, "icon_bell", &mut p.icon_bell);
    let background = sec.get("background_type");
    if matches!(background, Some("transparent" | "image")) {
        p.background_darkness = 0.5;
        cx.num(sec, "background_darkness", 0.0, 1.0, &mut p.background_darkness);
    }
    if background == Some("image") {
        cx.warn(format!("profile {name}: background image has no equivalent, skipped"));
    }
    let use_system = sec.get("use_system_font").and_then(to_bool).unwrap_or(true);
    p.use_system_font = Some(use_system);
    if !use_system {
        let (family, size) = split_pango(sec.get("font").unwrap_or("Mono 10"));
        if let Some(pt) = size {
            p.font_size = (pt * 4.0 / 3.0).round().clamp(4.0, 200.0);
        }
        match mono_font_file(&family).filter(|f| f.index == 0 && read_font(&f.path, 0).is_ok()) {
            Some(f) => p.font = f.path.to_string_lossy().into_owned(),
            None => cx.warn(format!("profile {name}: font '{family}' not found as a file, using built-in font")),
        }
    }
    p
}

fn convert_global(sec: &Section, cfg: &mut Config, cx: &mut Ctx) {
    let g = &mut cfg.global;
    cx.bool(sec, "close_button_on_tab", &mut g.close_button_on_tab);
    cx.bool(sec, "homogeneous_tabbar", &mut g.homogeneous_tabbar);
    cx.bool(sec, "title_use_system_font", &mut g.title_use_system_font);
    cx.bool(sec, "borderless", &mut g.borderless);
    cx.bool(sec, "always_on_top", &mut g.always_on_top);
    cx.bool(sec, "title_hide_sizetext", &mut g.title_hide_sizetext);
    cx.bool(sec, "suppress_multiple_term_dialog", &mut g.suppress_multiple_term_dialog);
    match sec.get("ask_before_closing") {
        Some("never") => g.suppress_multiple_term_dialog = true,
        Some("multiple_terminals") => g.suppress_multiple_term_dialog = false,
        Some("always") => {
            g.suppress_multiple_term_dialog = false;
            cx.warn("ask_before_closing 'always' not supported, asking only for several terminals".into());
        }
        Some(v) => cx.warn(format!("ask_before_closing: unknown value '{v}'")),
        None => {}
    }
    cx.bool(sec, "case_sensitive", &mut g.case_sensitive);
    cx.bool(sec, "link_single_click", &mut g.link_single_click);
    cx.num(sec, "inactive_color_offset", 0.0, 1.0, &mut g.inactive_color_offset);
    if let Some(v) = sec.get("handle_size") {
        match v.trim().parse::<f32>() {
            Ok(n) if (0.0..=20.0).contains(&n) => g.handle_size = n,
            Ok(_) => {}
            Err(_) => cx.warn(format!("handle_size: value '{v}' ignored")),
        }
    }
    for key in [
        "title_transmit_fg_color",
        "title_transmit_bg_color",
        "title_receive_fg_color",
        "title_receive_bg_color",
        "title_inactive_fg_color",
        "title_inactive_bg_color",
    ] {
        let target = match key {
            "title_transmit_fg_color" => &mut g.title_transmit_fg_color,
            "title_transmit_bg_color" => &mut g.title_transmit_bg_color,
            "title_receive_fg_color" => &mut g.title_receive_fg_color,
            "title_receive_bg_color" => &mut g.title_receive_bg_color,
            "title_inactive_fg_color" => &mut g.title_inactive_fg_color,
            _ => &mut g.title_inactive_bg_color,
        };
        cx.color(sec, key, target);
    }
    match sec.get("focus") {
        Some("mouse") | Some("sloppy") => g.focus = FocusMode::Mouse,
        Some("click") | Some("system") | None => {}
        Some(v) => cx.warn(format!("focus: unknown value '{v}'")),
    }
    match sec.get("tab_position") {
        Some("top") | None => {}
        Some("bottom") => g.tab_position = TabPosition::Bottom,
        Some("hidden") => g.tab_position = TabPosition::Hidden,
        Some(v) => {
            cx.warn(format!("tab_position '{v}' not supported, using top"));
        }
    }
    match sec.get("window_state") {
        Some("normal") | None => {}
        Some("maximise") => g.window_state = WindowState::Maximise,
        Some("fullscreen") => g.window_state = WindowState::Fullscreen,
        Some(v) => cx.warn(format!("window_state '{v}' not supported")),
    }
    if let Some(t) = sec.get("title_font") {
        if let (_, Some(pt)) = split_pango(t) {
            g.title_font_size = (pt * 4.0 / 3.0).round().clamp(6.0, 48.0);
        }
    }
}

fn convert_keybindings(sec: &Section, cfg: &mut Config, cx: &mut Ctx) {
    for (k, v) in &sec.values {
        let Some(action) = Action::from_name(k) else {
            cx.warn(format!("keybinding '{k}' has no equivalent, skipped"));
            continue;
        };
        let spec = if v.eq_ignore_ascii_case("none") { String::new() } else { v.clone() };
        let parts: Vec<&str> = spec.split(',').map(str::trim).filter(|p| !p.is_empty()).collect();
        let bad: Vec<&str> = parts.iter().copied().filter(|p| KeyCombo::parse(p).is_err()).collect();
        if !bad.is_empty() {
            cx.warn(format!("keybinding {k} = '{v}' not understood, keeping default"));
            continue;
        }
        cfg.keybindings.insert(action.name().to_string(), parts.join(","));
    }
}

fn sorted_children<'a>(items: &'a [(String, Section)], parent: &str) -> Vec<&'a (String, Section)> {
    let mut v: Vec<&(String, Section)> = items.iter().filter(|(_, s)| s.get("parent").unwrap_or("") == parent).collect();
    v.sort_by_key(|(_, s)| s.get("order").and_then(|o| o.trim().parse::<i32>().ok()).unwrap_or(0));
    v
}

fn convert_node(items: &[(String, Section)], name: &str, sec: &Section, depth: usize, cx: &mut Ctx) -> Option<LayoutNode> {
    if depth > 32 {
        return None;
    }
    match sec.get("type").unwrap_or("") {
        "Terminal" => {
            let opt = |k: &str| sec.get(k).map(str::to_string).filter(|v| !v.is_empty() && v != "None");
            Some(LayoutNode::Terminal {
                command: opt("command"),
                directory: opt("directory"),
                profile: opt("profile"),
                title: opt("title"),
                group: opt("group"),
            })
        }
        t @ ("HPaned" | "VPaned") => {
            let kids = sorted_children(items, name);
            if kids.len() != 2 {
                cx.warn(format!("layout pane '{name}' has {} children, expected 2", kids.len()));
            }
            let mut nodes = kids.iter().filter_map(|(n, s)| convert_node(items, n, s, depth + 1, cx));
            let first = nodes.next()?;
            let Some(second) = nodes.next() else { return Some(first) };
            let ratio = sec.get("ratio").and_then(|r| r.trim().parse::<f32>().ok()).unwrap_or(0.5).clamp(0.05, 0.95);
            let split = if t == "HPaned" { Orientation::Vertical } else { Orientation::Horizontal };
            Some(LayoutNode::Split { split, ratio, first: Box::new(first), second: Box::new(second) })
        }
        other => {
            cx.warn(format!("layout item '{name}' of type '{other}' not supported"));
            None
        }
    }
}

/// Layout and window size.
type ConvertedLayout = (LayoutConfig, Option<(u32, u32)>);

fn convert_layout(lname: &str, sec: &Section, cx: &mut Ctx) -> Option<ConvertedLayout> {
    let items = &sec.children;
    let windows: Vec<&(String, Section)> = items.iter().filter(|(_, s)| s.get("type") == Some("Window")).collect();
    let (wname, wsec) = windows.first()?;
    if windows.len() > 1 {
        cx.warn(format!("layout {lname}: {} windows found, only the first is imported", windows.len()));
    }
    for key in ["maximised", "fullscreen"] {
        if wsec.get(key).and_then(to_bool) == Some(true) {
            cx.warn(format!("layout {lname}: {key} window has no equivalent, skipped"));
        }
    }
    let size = wsec.get("size").and_then(|s| {
        let (w, h) = s.split_once(',')?;
        Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
    });
    let mut tabs = Vec::new();
    for (cname, csec) in sorted_children(items, wname) {
        if csec.get("type") == Some("Notebook") {
            let labels = csec.lists.get("labels").cloned().unwrap_or_default();
            for (i, (tname, tsec)) in sorted_children(items, cname).into_iter().enumerate() {
                if let Some(root) = convert_node(items, tname, tsec, 0, cx) {
                    let title = labels.get(i).cloned().filter(|l| !l.is_empty() && l != "None");
                    tabs.push(LayoutTab { title, root });
                }
            }
        } else if let Some(root) = convert_node(items, cname, csec, 0, cx) {
            tabs.push(LayoutTab { title: None, root });
        }
    }
    if tabs.is_empty() {
        return None;
    }
    Some((LayoutConfig { tabs }, size))
}

/// A single terminal without any settings, same as starting without a layout.
fn is_plain(l: &LayoutConfig) -> bool {
    matches!(
        &l.tabs[..],
        [LayoutTab { title: None, root: LayoutNode::Terminal { command: None, directory: None, profile, title: None, group: None } }]
            if profile.as_deref().is_none_or(|p| p == "default")
    )
}

fn convert_plugins(sec: &Section, cfg: &mut Config, cx: &mut Ctx) {
    let Some(menu) = sec.child("CustomCommandsMenu") else { return };
    let mut cmds: Vec<(i32, CustomCommand)> = menu
        .children
        .iter()
        .filter_map(|(_, s)| {
            let name = s.get("name")?.to_string();
            let command = s.get("command")?.to_string();
            let enabled = s.get("enabled").and_then(to_bool).unwrap_or(true);
            let pos = s.get("position").and_then(|p| p.parse().ok()).unwrap_or(0);
            Some((pos, CustomCommand { name, command, enabled }))
        })
        .collect();
    cmds.sort_by_key(|(p, _)| *p);
    cmds.retain(|(_, c)| {
        let ok = valid_name(&c.name);
        if !ok {
            cx.warn(format!("custom command name '{}' invalid, skipped", c.name));
        }
        ok
    });
    cfg.global.custom_commands = cmds.into_iter().map(|(_, c)| c).collect();
}

/// Convert a Terminator config into this program's config.
pub fn convert(text: &str) -> Result<(Config, Vec<String>), String> {
    let root = parse_configobj(text)?;
    let mut cfg = Config::default();
    let mut cx = Ctx { warnings: Vec::new() };
    let mut base = terminator_profile_base();
    if let Some(g) = root.child("global_config") {
        convert_global(g, &mut cfg, &mut cx);
        cx.num(g, "cell_height", 0.8, 3.0, &mut base.line_height);
        cx.unsupported("global_config", g, &GLOBAL_KEYS);
        let plugins = g.lists.get("enabled_plugins").into_iter().flatten().filter(|p| !PLUGINS.contains(&p.as_str()));
        let plugins: Vec<&str> = plugins.map(String::as_str).collect();
        if !plugins.is_empty() {
            cx.warn(format!("plugins without an equivalent, skipped: {}", plugins.join(", ")));
        }
    }
    if let Some(k) = root.child("keybindings") {
        convert_keybindings(k, &mut cfg, &mut cx);
    }
    if let Some(profiles) = root.child("profiles") {
        for (name, sec) in &profiles.children {
            if !valid_name(name) {
                cx.warn(format!("profile name '{name}' invalid, skipped"));
                continue;
            }
            let p = convert_profile(name, sec, &base, &mut cx);
            let mut rest = sec.clone();
            rest.values.retain(|k, _| name != "default" || !k.starts_with("title_"));
            cx.unsupported(&format!("profile {name}"), &rest, &PROFILE_KEYS);
            cfg.profiles.insert(name.clone(), p);
        }
    }
    if !cfg.profiles.contains_key("default") {
        cfg.profiles.insert("default".into(), base);
    }
    if let Some(d) = root.child("profiles").and_then(|p| p.child("default")) {
        let mut title = Section::default();
        for (k, v) in &d.values {
            if k.starts_with("title_") {
                title.values.insert(k.clone(), v.clone());
            }
        }
        if !title.values.is_empty() {
            convert_global(&title, &mut cfg, &mut cx);
        }
    }
    if let Some(layouts) = root.child("layouts") {
        for (name, sec) in &layouts.children {
            if !valid_name(name) {
                cx.warn(format!("layout name '{name}' invalid, skipped"));
                continue;
            }
            match convert_layout(name, sec, &mut cx) {
                Some((layout, size)) => {
                    if name == "default" {
                        if let Some((w, h)) = size {
                            if (200..=20000).contains(&w) && (150..=20000).contains(&h) {
                                cfg.global.window_width = w;
                                cfg.global.window_height = h;
                            }
                        }
                        if is_plain(&layout) {
                            continue;
                        }
                    }
                    cfg.layouts.insert(name.clone(), layout);
                }
                None => cx.warn(format!("layout '{name}' could not be converted")),
            }
        }
    }
    if let Some(p) = root.child("plugins") {
        convert_plugins(p, &mut cfg, &mut cx);
    }
    cfg.reload_keymap();
    for tab in cfg.layouts.values_mut().flat_map(|l| &mut l.tabs) {
        tab.root.drop_unknown_profiles(&cfg.profiles);
    }
    cfg.validate().map_err(|e| e.join("; "))?;
    Ok((cfg, cx.warnings))
}

pub fn default_terminator_path() -> PathBuf {
    config_home().join("terminator").join("config")
}

/// Import a Terminator config file and save it to `target`.
pub fn run_import(source: Option<&Path>, target: &Path) -> Result<(), String> {
    let source = source.map(Path::to_path_buf).unwrap_or_else(default_terminator_path);
    let meta = std::fs::metadata(&source).map_err(|e| format!("cannot read {}: {e}", source.display()))?;
    if meta.len() > 4 * 1024 * 1024 {
        return Err(format!("{} is too large", source.display()));
    }
    let text = std::fs::read_to_string(&source).map_err(|e| format!("cannot read {}: {e}", source.display()))?;
    let (mut cfg, warnings) = convert(&text)?;
    cfg.path = target.to_path_buf();
    if let Some(backup) = cfg.save().map_err(|e| e.to_string())? {
        println!("Existing config backed up to {}", backup.display());
    }
    for w in &warnings {
        println!("warning: {w}");
    }
    println!(
        "Imported {} profile(s), {} layout(s), {} custom command(s) from {}",
        cfg.profiles.len(),
        cfg.layouts.len(),
        cfg.global.custom_commands.len(),
        source.display()
    );
    println!("Saved to {}", target.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r##"
[global_config]
  focus = mouse
  handle_size = 2
  inactive_color_offset = 0.75
  suppress_multiple_term_dialog = True
  tab_position = bottom
  title_transmit_bg_color = "#d30102"
  window_state = maximise
[keybindings]
  split_horiz = <Primary><Shift>h
  hide_window = None
  some_plugin_key = <Alt>z
[profiles]
  [[default]]
    background_color = "#002b36"
    background_darkness = 0.85
    background_type = transparent
    cursor_shape = ibeam
    font = Monospace 12
    foreground_color = "#839496"
    palette = "#073642:#dc322f:#859900:#b58900:#268bd2:#d33682:#2aa198:#eee8d5:#002b36:#cb4b16:#586e75:#657b83:#839496:#6c71c4:#93a1a1:#fdf6e3"
    scrollback_infinite = True
    show_titlebar = False
    use_system_font = False
    exit_action = hold
  [[light]]
    background_color = "#ffffffffffff"
    foreground_color = "#000000"
[layouts]
  [[default]]
    [[[child1]]]
      parent = window0
      type = Terminal
    [[[window0]]]
      parent = ""
      size = 1400, 900
      type = Window
  [[dev]]
    [[[root]]]
      parent = ""
      type = Window
    [[[nb]]]
      labels = code, logs
      parent = root
      type = Notebook
    [[[pane]]]
      order = 0
      parent = nb
      ratio = 0.3
      type = HPaned
    [[[t1]]]
      order = 0
      parent = pane
      type = Terminal
      command = vim
      profile = light
    [[[t2]]]
      order = 1
      parent = pane
      type = Terminal
      group = g1
    [[[t3]]]
      order = 1
      parent = nb
      type = Terminal
      directory = /tmp
[plugins]
  [[CustomCommandsMenu]]
    [[[c1]]]
      command = htop
      enabled = True
      name = Top
      position = 0
"##;

    #[test]
    fn converts_everything() {
        let (cfg, warnings) = convert(SAMPLE).unwrap();
        let g = &cfg.global;
        assert_eq!(g.focus, FocusMode::Mouse);
        assert_eq!(g.handle_size, 2.0);
        assert_eq!(g.tab_position, TabPosition::Bottom);
        assert_eq!(g.window_state, WindowState::Maximise);
        assert_eq!(g.title_transmit_bg_color, "#d30102");
        assert_eq!((g.window_width, g.window_height), (1400, 900));
        assert!(g.suppress_multiple_term_dialog);

        let d = &cfg.profiles["default"];
        assert_eq!(d.background_color, "#002b36");
        assert_eq!(d.background_darkness, 0.85);
        assert_eq!(d.cursor_shape, CursorShapeCfg::Ibeam);
        assert_eq!(d.font_size, 16.0);
        assert_eq!(d.palette[1], "#dc322f");
        assert!(d.scrollback_infinite && !d.show_titlebar);
        assert_eq!(d.exit_action, ExitAction::Hold);
        assert_eq!(cfg.profiles["light"].background_color, "#ffffff");

        assert_eq!(cfg.keybindings["split_horiz"], "<Primary><Shift>h");
        assert_eq!(cfg.keybindings["hide_window"], "");
        assert!(warnings.iter().any(|w| w.contains("some_plugin_key")));

        assert!(!cfg.layouts.contains_key("default"));
        let dev = &cfg.layouts["dev"];
        assert_eq!(dev.tabs.len(), 2);
        assert_eq!(dev.tabs[0].title.as_deref(), Some("code"));
        match &dev.tabs[0].root {
            LayoutNode::Split { split, ratio, first, .. } => {
                assert_eq!(*split, Orientation::Vertical);
                assert!((ratio - 0.3).abs() < 1e-6);
                assert!(matches!(&**first, LayoutNode::Terminal { command: Some(c), profile: Some(p), .. } if c == "vim" && p == "light"));
            }
            _ => panic!("expected split"),
        }
        assert_eq!(cfg.global.custom_commands[0].command, "htop");
    }

    #[test]
    fn rejects_garbage_header() {
        assert!(parse_configobj("[[broken]\n").is_err());
        assert!(parse_configobj("[[]]\n").is_err());
        assert!(parse_configobj("a = '''open\n").is_err());
    }

    #[test]
    fn quoting_and_comments() {
        let text = r##"
[it's] # note
  plain = echo it's # note
  hash = "a # b" # note
  triple = """bash -c "echo 'a # b'"""" # note
  multi = '''one
  two''' # note
  labels = "my, tab", 'it is "x"', None, ""
  one = code,
"##;
        let root = parse_configobj(text).unwrap();
        let s = root.child("it's").unwrap();
        assert_eq!(s.get("plain"), Some("echo it's"));
        assert_eq!(s.get("hash"), Some("a # b"));
        assert_eq!(s.get("triple"), Some("bash -c \"echo 'a # b'\""));
        assert_eq!(s.get("multi"), Some("one\n  two"));
        assert_eq!(s.lists["labels"], ["my, tab", "it is \"x\"", "None", ""]);
        assert_eq!(s.lists["one"], ["code"]);
    }

    #[test]
    fn follows_terminator_defaults() {
        let text = "[global_config]\nask_before_closing = never\ncell_height = 1.2\nsmart_copy = False\n[profiles]\n[[default]]\nforeground_color = \"#839496\"\nbackground_type = transparent\ncursor_bg_color = \"#ff0000\"\nscrollback_lines = 1000000\n[[red]]\ncursor_color_default = False\ncursor_bg_color = \"#ff0000\"\naudible_bell = True\n";
        let (cfg, warnings) = convert(text).unwrap();
        assert!(cfg.global.suppress_multiple_term_dialog);
        let d = &cfg.profiles["default"];
        assert_eq!((d.background_darkness, d.line_height, d.scrollback_lines), (0.5, 1.2, MAX_SCROLLBACK));
        assert_eq!(d.cursor_color, "#839496");
        assert_eq!(cfg.profiles["red"].cursor_color, "#ff0000");
        for key in ["smart_copy", "audible_bell", "scrollback_lines"] {
            assert!(warnings.iter().any(|w| w.contains(key)), "no warning for {key}: {warnings:?}");
        }
        assert_eq!(warnings.len(), 3, "{warnings:?}");
    }

    #[test]
    fn keeps_single_terminal_default_layout_with_settings() {
        let layout = |extra: &str| format!("[layouts]\n[[default]]\n[[[w]]]\ntype = Window\nparent = \"\"\n[[[t]]]\ntype = Terminal\nparent = w\nprofile = default\n{extra}");
        assert!(convert(&layout("")).unwrap().0.layouts.is_empty());
        assert!(convert(&layout("command = htop\n")).unwrap().0.layouts.contains_key("default"));
    }
}
