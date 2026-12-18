use std::collections::BTreeMap;

use alacritty_terminal::term::TermMode;
use winit::event::KeyEvent;
use winit::keyboard::{Key, KeyCode, ModifiersState, NamedKey, PhysicalKey};
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux", target_os = "freebsd", target_os = "netbsd", target_os = "openbsd", target_os = "dragonfly"))]
use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;

macro_rules! actions {
    ($($variant:ident => $name:literal, $desc:literal;)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum Action { $($variant,)* }

        impl Action {
            pub const ALL: &'static [Action] = &[$(Action::$variant,)*];

            pub fn name(self) -> &'static str {
                match self { $(Action::$variant => $name,)* }
            }

            pub fn description(self) -> &'static str {
                match self { $(Action::$variant => $desc,)* }
            }

            pub fn from_name(s: &str) -> Option<Action> {
                match s { $($name => Some(Action::$variant),)* _ => None }
            }
        }
    };
}

actions! {
    ZoomIn => "zoom_in", "Increase font size";
    ZoomOut => "zoom_out", "Decrease font size";
    ZoomNormal => "zoom_normal", "Restore original font size";
    ZoomInAll => "zoom_in_all", "Increase font size on all terminals";
    ZoomOutAll => "zoom_out_all", "Decrease font size on all terminals";
    ZoomNormalAll => "zoom_normal_all", "Restore font size on all terminals";
    NewTab => "new_tab", "Create a new tab";
    CycleNext => "cycle_next", "Focus the next terminal";
    CyclePrev => "cycle_prev", "Focus the previous terminal";
    GoNext => "go_next", "Focus the next terminal";
    GoPrev => "go_prev", "Focus the previous terminal";
    GoUp => "go_up", "Focus the terminal above";
    GoDown => "go_down", "Focus the terminal below";
    GoLeft => "go_left", "Focus the terminal left";
    GoRight => "go_right", "Focus the terminal right";
    RotateCw => "rotate_cw", "Rotate terminals clockwise";
    RotateCcw => "rotate_ccw", "Rotate terminals counter-clockwise";
    SplitAuto => "split_auto", "Split automatically along the longer side";
    SplitHoriz => "split_horiz", "Split horizontally";
    SplitVert => "split_vert", "Split vertically";
    CloseTerm => "close_term", "Close terminal";
    Copy => "copy", "Copy selected text";
    Paste => "paste", "Paste clipboard";
    PasteSelection => "paste_selection", "Paste primary selection";
    ToggleScrollbar => "toggle_scrollbar", "Show/Hide the scrollbar";
    Search => "search", "Search terminal scrollback";
    PageUp => "page_up", "Scroll upwards one page";
    PageDown => "page_down", "Scroll downwards one page";
    PageUpHalf => "page_up_half", "Scroll upwards half a page";
    PageDownHalf => "page_down_half", "Scroll downwards half a page";
    LineUp => "line_up", "Scroll upwards one line";
    LineDown => "line_down", "Scroll downwards one line";
    CloseWindow => "close_window", "Close window";
    ResizeUp => "resize_up", "Resize the terminal up";
    ResizeDown => "resize_down", "Resize the terminal down";
    ResizeLeft => "resize_left", "Resize the terminal left";
    ResizeRight => "resize_right", "Resize the terminal right";
    MoveTabRight => "move_tab_right", "Move the tab right";
    MoveTabLeft => "move_tab_left", "Move the tab left";
    ToggleZoom => "toggle_zoom", "Maximize terminal";
    ScaledZoom => "scaled_zoom", "Zoom terminal";
    NextTab => "next_tab", "Switch to the next tab";
    PrevTab => "prev_tab", "Switch to the previous tab";
    SwitchToTab1 => "switch_to_tab_1", "Switch to the first tab";
    SwitchToTab2 => "switch_to_tab_2", "Switch to the second tab";
    SwitchToTab3 => "switch_to_tab_3", "Switch to the third tab";
    SwitchToTab4 => "switch_to_tab_4", "Switch to the fourth tab";
    SwitchToTab5 => "switch_to_tab_5", "Switch to the fifth tab";
    SwitchToTab6 => "switch_to_tab_6", "Switch to the sixth tab";
    SwitchToTab7 => "switch_to_tab_7", "Switch to the seventh tab";
    SwitchToTab8 => "switch_to_tab_8", "Switch to the eighth tab";
    SwitchToTab9 => "switch_to_tab_9", "Switch to the ninth tab";
    SwitchToTab10 => "switch_to_tab_10", "Switch to the tenth tab";
    FullScreen => "full_screen", "Toggle fullscreen";
    Reset => "reset", "Reset the terminal";
    ResetClear => "reset_clear", "Reset and clear the terminal";
    HideWindow => "hide_window", "Toggle window visibility";
    CreateGroup => "create_group", "Create new group";
    GroupAll => "group_all", "Group all terminals";
    GroupAllToggle => "group_all_toggle", "Group/Ungroup all terminals";
    UngroupAll => "ungroup_all", "Ungroup all terminals";
    GroupWin => "group_win", "Group terminals in window";
    GroupTab => "group_tab", "Group terminals in tab";
    GroupTabToggle => "group_tab_toggle", "Group/Ungroup terminals in tab";
    UngroupTab => "ungroup_tab", "Ungroup terminals in tab";
    NewWindow => "new_window", "Create a new window";
    NewTerminator => "new_terminator", "Spawn a new Terminator process";
    BroadcastOff => "broadcast_off", "Don't broadcast key presses";
    BroadcastGroup => "broadcast_group", "Broadcast key presses to group";
    BroadcastAll => "broadcast_all", "Broadcast key presses to all";
    InsertNumber => "insert_number", "Insert terminal number";
    InsertPadded => "insert_padded", "Insert padded terminal number";
    EditWindowTitle => "edit_window_title", "Edit window title";
    EditTabTitle => "edit_tab_title", "Edit tab title";
    EditTerminalTitle => "edit_terminal_title", "Edit terminal title";
    LayoutLauncher => "layout_launcher", "Open layout launcher window";
    NextProfile => "next_profile", "Switch to next profile";
    PreviousProfile => "previous_profile", "Switch to previous profile";
    Preferences => "preferences", "Open the Preferences window";
    PreferencesKeybindings => "preferences_keybindings", "Open the keybinding preferences";
    Help => "help", "Open the manual";
    ToggleReadonly => "toggle_readonly", "Toggle read only";
    DetachTab => "detach_tab", "Detach tab into a new window";
    UngroupWin => "ungroup_win", "Ungroup terminals in window";
    GroupWinToggle => "group_win_toggle", "Group/Ungroup terminals in window";
    SendNewline => "send_newline", "Send a newline";
    Zoom => "zoom", "Zoom terminal";
    Unzoom => "unzoom", "Restore all terminals";
    Maximise => "maximise", "Maximize terminal";
}

pub fn default_keybindings() -> BTreeMap<String, String> {
    let copy = if cfg!(target_os = "macos") { "<Shift><Control>c,<Super>c" } else { "<Shift><Control>c" };
    let paste = if cfg!(target_os = "macos") { "<Shift><Control>v,<Super>v" } else { "<Shift><Control>v" };
    // Option+L types a letter on some macOS layouts, @ on the German one
    let launcher = if cfg!(target_os = "macos") { "<Super>l" } else { "<Alt>l" };
    let pairs: &[(&str, &str)] = &[
        ("zoom_in", "<Control>plus"),
        ("zoom_out", "<Control>minus"),
        ("zoom_normal", "<Control>0"),
        ("zoom_in_all", ""),
        ("zoom_out_all", ""),
        ("zoom_normal_all", ""),
        ("new_tab", "<Shift><Control>t"),
        ("cycle_next", "<Control>Tab"),
        ("cycle_prev", "<Shift><Control>Tab"),
        ("go_next", "<Shift><Control>n"),
        ("go_prev", "<Shift><Control>p"),
        ("go_up", "<Alt>Up"),
        ("go_down", "<Alt>Down"),
        ("go_left", "<Alt>Left"),
        ("go_right", "<Alt>Right"),
        ("rotate_cw", "<Super>r"),
        ("rotate_ccw", "<Super><Shift>r"),
        ("split_auto", "<Shift><Control>a"),
        ("split_horiz", "<Shift><Control>o"),
        ("split_vert", "<Shift><Control>e"),
        ("close_term", "<Shift><Control>w"),
        ("copy", copy),
        ("paste", paste),
        ("paste_selection", ""),
        ("toggle_scrollbar", "<Shift><Control>s"),
        ("search", "<Shift><Control>f"),
        ("page_up", ""),
        ("page_down", ""),
        ("page_up_half", ""),
        ("page_down_half", ""),
        ("line_up", ""),
        ("line_down", ""),
        ("close_window", "<Shift><Control>q"),
        ("resize_up", "<Shift><Control>Up"),
        ("resize_down", "<Shift><Control>Down"),
        ("resize_left", "<Shift><Control>Left"),
        ("resize_right", "<Shift><Control>Right"),
        ("move_tab_right", "<Shift><Control>Page_Down"),
        ("move_tab_left", "<Shift><Control>Page_Up"),
        ("toggle_zoom", "<Shift><Control>x"),
        ("scaled_zoom", "<Shift><Control>z"),
        ("next_tab", "<Control>Page_Down"),
        ("prev_tab", "<Control>Page_Up"),
        ("switch_to_tab_1", ""),
        ("switch_to_tab_2", ""),
        ("switch_to_tab_3", ""),
        ("switch_to_tab_4", ""),
        ("switch_to_tab_5", ""),
        ("switch_to_tab_6", ""),
        ("switch_to_tab_7", ""),
        ("switch_to_tab_8", ""),
        ("switch_to_tab_9", ""),
        ("switch_to_tab_10", ""),
        ("full_screen", "F11"),
        ("reset", "<Shift><Control>r"),
        ("reset_clear", "<Shift><Control>g"),
        ("hide_window", "<Shift><Control><Alt>a"),
        ("create_group", ""),
        ("group_all", "<Super>g"),
        ("group_all_toggle", ""),
        ("ungroup_all", "<Shift><Super>g"),
        ("group_win", ""),
        ("group_tab", "<Super>t"),
        ("group_tab_toggle", ""),
        ("ungroup_tab", "<Shift><Super>t"),
        ("new_window", "<Shift><Control>i"),
        ("new_terminator", "<Super>i"),
        ("broadcast_off", ""),
        ("broadcast_group", ""),
        ("broadcast_all", ""),
        ("insert_number", "<Super>1"),
        ("insert_padded", "<Super>0"),
        ("edit_window_title", "<Control><Alt>w"),
        ("edit_tab_title", "<Control><Alt>a"),
        ("edit_terminal_title", "<Control><Alt>x"),
        ("layout_launcher", launcher),
        ("next_profile", ""),
        ("previous_profile", ""),
        ("preferences", ""),
        ("preferences_keybindings", "<Shift><Control>k"),
        ("help", "F1"),
        ("toggle_readonly", ""),
        ("detach_tab", "<Shift><Control>d"),
        ("ungroup_win", "<Shift><Super>w"),
        ("group_win_toggle", ""),
        ("send_newline", "<Shift>Return"),
        ("zoom", ""),
        ("unzoom", ""),
        ("maximise", ""),
    ];
    pairs.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyName {
    Char(char),
    Named(NamedKey),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyCombo {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub sup: bool,
    pub key: KeyName,
}

/// GDK names of punctuation keys.
fn symbol_from_str(s: &str) -> Option<char> {
    Some(match s {
        "space" => ' ', "plus" | "kp_add" => '+', "minus" | "kp_subtract" => '-', "equal" | "kp_equal" => '=',
        "comma" => ',', "period" | "kp_decimal" => '.', "slash" | "kp_divide" => '/', "backslash" => '\\',
        "semicolon" => ';', "apostrophe" => '\'', "grave" => '`', "bracketleft" => '[', "bracketright" => ']',
        "exclam" => '!', "at" => '@', "numbersign" => '#', "dollar" => '$', "percent" => '%', "asciicircum" => '^',
        "ampersand" => '&', "asterisk" | "kp_multiply" => '*', "parenleft" => '(', "parenright" => ')',
        "underscore" => '_', "braceleft" => '{', "braceright" => '}', "bar" => '|', "colon" => ':',
        "quotedbl" => '"', "less" => '<', "greater" => '>', "question" => '?', "asciitilde" => '~',
        _ => {
            let digit = s.strip_prefix("kp_")?;
            return digit.parse::<u8>().ok().filter(|d| *d < 10).map(|d| (b'0' + d) as char);
        }
    })
}

fn named_from_str(s: &str) -> Option<KeyName> {
    let s = s.to_ascii_lowercase();
    if let Some(c) = symbol_from_str(&s) {
        return Some(KeyName::Char(c));
    }
    let n = match s.strip_prefix("kp_").unwrap_or(&s) {
        "up" => NamedKey::ArrowUp,
        "down" => NamedKey::ArrowDown,
        "left" => NamedKey::ArrowLeft,
        "right" => NamedKey::ArrowRight,
        "page_up" | "prior" => NamedKey::PageUp,
        "page_down" | "next" => NamedKey::PageDown,
        "home" => NamedKey::Home,
        "end" => NamedKey::End,
        "insert" => NamedKey::Insert,
        "delete" => NamedKey::Delete,
        "tab" | "iso_left_tab" => NamedKey::Tab,
        "return" | "enter" => NamedKey::Enter,
        "escape" => NamedKey::Escape,
        "backspace" => NamedKey::Backspace,
        f if f.starts_with('f') && f.len() <= 3 => match f[1..].parse::<u8>().ok()? {
            1 => NamedKey::F1,
            2 => NamedKey::F2,
            3 => NamedKey::F3,
            4 => NamedKey::F4,
            5 => NamedKey::F5,
            6 => NamedKey::F6,
            7 => NamedKey::F7,
            8 => NamedKey::F8,
            9 => NamedKey::F9,
            10 => NamedKey::F10,
            11 => NamedKey::F11,
            12 => NamedKey::F12,
            _ => return None,
        },
        _ => return None,
    };
    Some(KeyName::Named(n))
}

impl KeyCombo {
    pub fn parse(s: &str) -> Result<KeyCombo, String> {
        let mut rest = s.trim();
        let (mut ctrl, mut shift, mut alt, mut sup) = (false, false, false, false);
        while let Some(stripped) = rest.strip_prefix('<') {
            let end = stripped.find('>').ok_or_else(|| format!("unterminated modifier in '{s}'"))?;
            match stripped[..end].to_ascii_lowercase().as_str() {
                "control" | "ctrl" | "primary" => ctrl = true,
                "shift" => shift = true,
                "alt" | "mod1" | "meta" => alt = true,
                "super" | "cmd" | "mod4" => sup = true,
                // GTK on macOS calls the Cmd key Mod2
                "mod2" if cfg!(target_os = "macos") => sup = true,
                m => return Err(format!("unknown modifier '<{m}>' in '{s}'")),
            }
            rest = &stripped[end + 1..];
        }
        if rest.is_empty() {
            return Err(format!("missing key in '{s}'"));
        }
        let key = if rest.chars().count() == 1 {
            KeyName::Char(rest.chars().next().unwrap().to_ascii_lowercase())
        } else {
            named_from_str(rest).ok_or_else(|| format!("unknown key '{rest}' in '{s}'"))?
        };
        Ok(KeyCombo { ctrl, shift, alt, sup, key })
    }

    /// Accelerator label as GTK renders it, e.g. "Shift+Ctrl+C".
    pub fn gtk_label(&self) -> String {
        let mut s = String::new();
        if self.shift {
            s.push_str("Shift+");
        }
        if self.ctrl {
            s.push_str("Ctrl+");
        }
        if self.alt {
            s.push_str("Alt+");
        }
        if self.sup {
            s.push_str("Super+");
        }
        match &self.key {
            KeyName::Char(' ') => s.push_str("Space"),
            KeyName::Char(c) => s.push(c.to_ascii_uppercase()),
            KeyName::Named(NamedKey::PageUp) => s.push_str("Page Up"),
            KeyName::Named(NamedKey::PageDown) => s.push_str("Page Down"),
            KeyName::Named(n) => s.push_str(&format!("{n:?}")),
        }
        s
    }

    pub fn display(&self) -> String {
        let mut s = String::new();
        if self.ctrl {
            s.push_str("Ctrl+");
        }
        if self.alt {
            s.push_str("Alt+");
        }
        if self.shift {
            s.push_str("Shift+");
        }
        if self.sup {
            s.push_str(if cfg!(target_os = "macos") { "Cmd+" } else { "Super+" });
        }
        match &self.key {
            KeyName::Char(' ') => s.push_str("Space"),
            KeyName::Char(c) => s.push(c.to_ascii_uppercase()),
            KeyName::Named(n) => s.push_str(&format!("{n:?}")),
        }
        s
    }
}

#[derive(Debug, Clone, Default)]
pub struct Keymap {
    pub bindings: Vec<(KeyCombo, Action)>,
}

impl Keymap {
    pub fn build(map: &BTreeMap<String, String>) -> Result<Keymap, Vec<String>> {
        let mut bindings = Vec::new();
        let mut errs = Vec::new();
        // the first match wins, so changed bindings go before the defaults
        let defaults = default_keybindings();
        let (changed, unchanged): (Vec<_>, Vec<_>) = map.iter().partition(|(name, spec)| defaults.get(*name) != Some(*spec));
        for (name, spec) in changed.into_iter().chain(unchanged) {
            let Some(action) = Action::from_name(name) else {
                errs.push(format!("keybindings: unknown action '{name}'"));
                continue;
            };
            for part in spec.split(',').map(str::trim).filter(|p| !p.is_empty()) {
                match KeyCombo::parse(part) {
                    Ok(c) => bindings.push((c, action)),
                    Err(e) => errs.push(format!("keybindings.{name}: {e}")),
                }
            }
        }
        if errs.is_empty() {
            Ok(Keymap { bindings })
        } else {
            Err(errs)
        }
    }

    pub fn lookup(&self, event: &KeyEvent, mods: ModifiersState) -> Option<Action> {
        let physical = physical_fallback(event, mods).map(KeyName::Char);
        self.lookup_names(&key_candidates(event, mods), physical, mods)
    }

    /// Match layout keys first; the physical key is only a fallback for non-Latin layouts.
    fn lookup_names(&self, logical: &[KeyName], physical: Option<KeyName>, mods: ModifiersState) -> Option<Action> {
        let physical: Vec<KeyName> = physical.into_iter().collect();
        // Shift that only selects the symbol, as in Ctrl+|, is not part of the shortcut
        let symbol = match logical {
            [plain, typed @ KeyName::Char(_)] if mods.shift_key() && plain != typed => Some(typed),
            _ => None,
        };
        for candidates in [logical, physical.as_slice()] {
            if candidates.is_empty() {
                continue;
            }
            for (combo, action) in &self.bindings {
                if combo.ctrl != mods.control_key() || combo.alt != mods.alt_key() || combo.sup != mods.super_key() {
                    continue;
                }
                let shift_free = matches!(combo.key, KeyName::Char('+')) || symbol == Some(&combo.key);
                if !shift_free && combo.shift != mods.shift_key() {
                    continue;
                }
                if candidates.iter().any(|k| key_matches(&combo.key, k)) {
                    return Some(*action);
                }
            }
        }
        None
    }

    /// Menu accelerator text, shown only for modifier + character bindings like Terminator.
    pub fn menu_accel(&self, action: Action) -> Option<String> {
        self.bindings
            .iter()
            .find(|(c, a)| *a == action && (c.ctrl || c.shift || c.alt) && matches!(c.key, KeyName::Char(_)))
            .map(|(c, _)| c.gtk_label())
    }

    pub fn combos_for(&self, action: Action) -> Vec<String> {
        self.bindings.iter().filter(|(_, a)| *a == action).map(|(c, _)| c.display()).collect()
    }
}

fn key_matches(want: &KeyName, got: &KeyName) -> bool {
    match (want, got) {
        (KeyName::Char('+'), KeyName::Char(c)) => *c == '+' || *c == '=',
        (KeyName::Named(NamedKey::Tab), KeyName::Named(NamedKey::Tab)) => true,
        (a, b) => a == b,
    }
}

fn base_key(event: &KeyEvent, mods: ModifiersState) -> Key {
    let plain = plain_key(event);
    if by_altgr(&plain, &event.logical_key, mods) { event.logical_key.clone() } else { plain }
}

/// AltGr is not reported as a modifier, it only selects another symbol of the key.
fn by_altgr(plain: &Key, typed: &Key, mods: ModifiersState) -> bool {
    match (plain, typed) {
        (Key::Character(p), Key::Character(t)) => !mods.shift_key() && !mods.alt_key() && p.to_lowercase() != t.to_lowercase(),
        _ => false,
    }
}

fn plain_key(event: &KeyEvent) -> Key {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux", target_os = "freebsd", target_os = "netbsd", target_os = "openbsd", target_os = "dragonfly"))]
    {
        event.key_without_modifiers()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux", target_os = "freebsd", target_os = "netbsd", target_os = "openbsd", target_os = "dragonfly")))]
    {
        event.logical_key.clone()
    }
}

fn physical_char(code: KeyCode) -> Option<char> {
    let c = match code {
        KeyCode::KeyA => 'a', KeyCode::KeyB => 'b', KeyCode::KeyC => 'c', KeyCode::KeyD => 'd',
        KeyCode::KeyE => 'e', KeyCode::KeyF => 'f', KeyCode::KeyG => 'g', KeyCode::KeyH => 'h',
        KeyCode::KeyI => 'i', KeyCode::KeyJ => 'j', KeyCode::KeyK => 'k', KeyCode::KeyL => 'l',
        KeyCode::KeyM => 'm', KeyCode::KeyN => 'n', KeyCode::KeyO => 'o', KeyCode::KeyP => 'p',
        KeyCode::KeyQ => 'q', KeyCode::KeyR => 'r', KeyCode::KeyS => 's', KeyCode::KeyT => 't',
        KeyCode::KeyU => 'u', KeyCode::KeyV => 'v', KeyCode::KeyW => 'w', KeyCode::KeyX => 'x',
        KeyCode::KeyY => 'y', KeyCode::KeyZ => 'z',
        KeyCode::Digit0 => '0', KeyCode::Digit1 => '1', KeyCode::Digit2 => '2', KeyCode::Digit3 => '3',
        KeyCode::Digit4 => '4', KeyCode::Digit5 => '5', KeyCode::Digit6 => '6', KeyCode::Digit7 => '7',
        KeyCode::Digit8 => '8', KeyCode::Digit9 => '9',
        KeyCode::Minus => '-', KeyCode::Equal => '=', KeyCode::BracketLeft => '[', KeyCode::BracketRight => ']',
        KeyCode::Backslash => '\\', KeyCode::Semicolon => ';', KeyCode::Quote => '\'', KeyCode::Backquote => '`',
        KeyCode::Comma => ',', KeyCode::Period => '.', KeyCode::Slash => '/', KeyCode::Space => ' ',
        KeyCode::NumpadAdd => '+', KeyCode::NumpadSubtract => '-',
        _ => return None,
    };
    Some(c)
}

fn key_candidates(event: &KeyEvent, mods: ModifiersState) -> Vec<KeyName> {
    let mut out = Vec::with_capacity(2);
    for key in [base_key(event, mods), event.logical_key.clone()] {
        match key {
            Key::Named(NamedKey::Space) => out.push(KeyName::Char(' ')),
            Key::Named(n) => out.push(KeyName::Named(n)),
            Key::Character(s) => {
                let mut it = s.chars();
                if let (Some(c), None) = (it.next(), it.next()) {
                    out.push(KeyName::Char(c.to_lowercase().next().unwrap_or(c)));
                }
            }
            _ => {}
        }
    }
    out
}

fn physical_fallback(event: &KeyEvent, mods: ModifiersState) -> Option<char> {
    let plain = plain_key(event);
    if by_altgr(&plain, &event.logical_key, mods) { None } else { fallback_char(&plain, event.physical_key) }
}

/// US-position character, used only when the layout key is not ASCII (e.g. Cyrillic).
fn fallback_char(base: &Key, physical: PhysicalKey) -> Option<char> {
    let latin = match base {
        Key::Character(s) => s.chars().next().is_some_and(|c| c.is_ascii()),
        Key::Named(_) => true,
        _ => false,
    };
    match physical {
        PhysicalKey::Code(code) if !latin => physical_char(code),
        _ => None,
    }
}

fn modifier_param(mods: ModifiersState) -> u8 {
    1 + mods.shift_key() as u8 + 2 * mods.alt_key() as u8 + 4 * mods.control_key() as u8
}

fn csi_key(final_byte: char, ss3: bool, mods: ModifiersState) -> Vec<u8> {
    let m = modifier_param(mods);
    if m > 1 {
        format!("\x1b[1;{m}{final_byte}").into_bytes()
    } else if ss3 {
        format!("\x1bO{final_byte}").into_bytes()
    } else {
        format!("\x1b[{final_byte}").into_bytes()
    }
}

fn tilde_key(num: u8, mods: ModifiersState) -> Vec<u8> {
    let m = modifier_param(mods);
    if m > 1 {
        format!("\x1b[{num};{m}~").into_bytes()
    } else {
        format!("\x1b[{num}~").into_bytes()
    }
}

fn ctrl_byte(c: char) -> Option<u8> {
    match c {
        '@'..='~' => Some(c as u8 & 0x1f),
        ' ' | '2' => Some(0),
        '3'..='7' => Some(c as u8 - b'3' + 0x1b),
        '-' | '/' => Some(0x1f),
        '8' | '?' => Some(0x7f),
        _ => None,
    }
}

/// Character that decides the control code: the typed one, or the US position on non-Latin layouts.
fn ctrl_char(plain: &Key, typed: &Key, physical: Option<char>) -> Option<char> {
    let Key::Character(p) = plain else { return None };
    let c = if let Key::Character(t) = typed { t } else { p }.chars().flat_map(char::to_lowercase).next()?;
    if c > '\u{24f}' { physical.or(Some(c)) } else { Some(c) }
}

/// Translate a key press into bytes for the PTY.
pub fn key_to_bytes(event: &KeyEvent, mods: ModifiersState, mode: TermMode, option_as_meta: bool) -> Option<Vec<u8>> {
    let app_cursor = mode.contains(TermMode::APP_CURSOR);
    let alt_is_meta = !cfg!(target_os = "macos") || option_as_meta;
    let esc_prefix = |mut v: Vec<u8>| {
        if mods.alt_key() && alt_is_meta {
            v.insert(0, 0x1b);
        }
        v
    };

    if let Key::Named(named) = &event.logical_key {
        let bytes = match named {
            NamedKey::Enter => esc_prefix(vec![b'\r']),
            NamedKey::Backspace => {
                if mods.control_key() {
                    esc_prefix(vec![0x08])
                } else {
                    esc_prefix(vec![0x7f])
                }
            }
            NamedKey::Tab => {
                if mods.shift_key() {
                    b"\x1b[Z".to_vec()
                } else {
                    esc_prefix(vec![b'\t'])
                }
            }
            NamedKey::Escape => esc_prefix(vec![0x1b]),
            NamedKey::Space => {
                if mods.control_key() {
                    esc_prefix(vec![0])
                } else {
                    esc_prefix(vec![b' '])
                }
            }
            NamedKey::ArrowUp => csi_key('A', app_cursor, mods),
            NamedKey::ArrowDown => csi_key('B', app_cursor, mods),
            NamedKey::ArrowRight => csi_key('C', app_cursor, mods),
            NamedKey::ArrowLeft => csi_key('D', app_cursor, mods),
            NamedKey::Home => csi_key('H', app_cursor, mods),
            NamedKey::End => csi_key('F', app_cursor, mods),
            NamedKey::PageUp => tilde_key(5, mods),
            NamedKey::PageDown => tilde_key(6, mods),
            NamedKey::Insert => tilde_key(2, mods),
            NamedKey::Delete => tilde_key(3, mods),
            NamedKey::F1 => csi_key('P', true, mods),
            NamedKey::F2 => csi_key('Q', true, mods),
            NamedKey::F3 => csi_key('R', true, mods),
            NamedKey::F4 => csi_key('S', true, mods),
            NamedKey::F5 => tilde_key(15, mods),
            NamedKey::F6 => tilde_key(17, mods),
            NamedKey::F7 => tilde_key(18, mods),
            NamedKey::F8 => tilde_key(19, mods),
            NamedKey::F9 => tilde_key(20, mods),
            NamedKey::F10 => tilde_key(21, mods),
            NamedKey::F11 => tilde_key(23, mods),
            NamedKey::F12 => tilde_key(24, mods),
            _ => return event.text.as_ref().map(|t| t.as_bytes().to_vec()),
        };
        return Some(bytes);
    }

    if mods.control_key() {
        let c = ctrl_char(&plain_key(event), &event.logical_key, physical_fallback(event, mods));
        if let Some(b) = c.and_then(ctrl_byte) {
            return Some(esc_prefix(vec![b]));
        }
    }

    if mods.alt_key() && alt_is_meta {
        if let Key::Character(s) = &event.logical_key {
            let mut v = vec![0x1b];
            v.extend_from_slice(s.as_bytes());
            return Some(v);
        }
    }

    event.text.as_ref().filter(|t| !t.is_empty()).map(|t| t.as_bytes().to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_parse() {
        Keymap::build(&default_keybindings()).unwrap();
    }

    #[test]
    fn parse_combo() {
        let c = KeyCombo::parse("<Shift><Control>o").unwrap();
        assert!(c.ctrl && c.shift && !c.alt && !c.sup);
        assert_eq!(c.key, KeyName::Char('o'));
        let c = KeyCombo::parse("<Control>Page_Down").unwrap();
        assert_eq!(c.key, KeyName::Named(NamedKey::PageDown));
        assert!(KeyCombo::parse("<Hyper>x").is_err());
        assert!(KeyCombo::parse("<Control>").is_err());
    }

    #[test]
    fn gdk_key_names() {
        let key = |s: &str| KeyCombo::parse(s).unwrap().key;
        assert_eq!(key("<Primary>bar"), KeyName::Char('|'));
        assert_eq!(key("<Primary>less"), KeyName::Char('<'));
        assert_eq!(key("<Primary>KP_Add"), KeyName::Char('+'));
        assert_eq!(key("<Primary>KP_0"), KeyName::Char('0'));
        assert_eq!(key("<Primary>KP_Page_Up"), KeyName::Named(NamedKey::PageUp));
        assert_eq!(key("F5"), KeyName::Named(NamedKey::F5));
        assert!(KeyCombo::parse("<Primary>KP_10").is_err());
    }

    #[test]
    fn changed_bindings_win_over_defaults() {
        let mut map = default_keybindings();
        map.insert("split_horiz".into(), "<Primary><Shift>d".into());
        let km = Keymap::build(&map).unwrap();
        let cs = ModifiersState::CONTROL | ModifiersState::SHIFT;
        assert_eq!(km.lookup_names(&[KeyName::Char('d')], None, cs), Some(Action::SplitHoriz));
    }

    #[test]
    fn shift_that_selects_a_symbol_is_ignored() {
        let mut map = default_keybindings();
        map.insert("split_vert".into(), "<Control>bar".into());
        let km = Keymap::build(&map).unwrap();
        let (ctrl, shift, sup) = (ModifiersState::CONTROL, ModifiersState::SHIFT, ModifiersState::SUPER);
        let press = |plain, typed, mods| km.lookup_names(&[KeyName::Char(plain), KeyName::Char(typed)], None, mods);
        assert_eq!(press('\\', '|', ctrl | shift), Some(Action::SplitVert));
        assert_eq!(press('&', '1', sup | shift), Some(Action::InsertNumber));
        assert_eq!(press('-', '_', ctrl | shift), None);
        assert_eq!(press('g', 'g', sup | shift), Some(Action::UngroupAll));
    }

    #[test]
    fn every_action_has_default_entry() {
        let d = default_keybindings();
        for a in Action::ALL {
            assert!(d.contains_key(a.name()), "{}", a.name());
        }
    }

    #[test]
    fn ctrl_bytes() {
        for (c, b) in [('c', 3), ('C', 3), ('[', 0x1b), ('\\', 0x1c), (']', 0x1d), ('~', 0x1e), ('/', 0x1f), ('?', 0x7f), ('@', 0), ('`', 0), ('6', 0x1e)] {
            assert_eq!(ctrl_byte(c), Some(b), "{c}");
        }
        assert_eq!(ctrl_byte('$'), None);
    }

    #[test]
    fn ctrl_uses_the_typed_symbol() {
        let key = |c: &str| Key::Character(c.into());
        let none = ModifiersState::CONTROL;
        assert!(by_altgr(&key("8"), &key("["), none));
        assert!(!by_altgr(&key("a"), &key("A"), none));
        assert!(!by_altgr(&key("8"), &key("("), none | ModifiersState::SHIFT));
        assert_eq!(ctrl_char(&key("ß"), &key("\\"), None), Some('\\'));
        assert_eq!(ctrl_char(&key("4"), &key("$"), None), Some('$'));
        assert_eq!(ctrl_char(&key("с"), &key("с"), Some('c')), Some('c'));
        assert_eq!(ctrl_char(&key("ü"), &key("ü"), Some('[')), Some('ü'));
        assert_eq!(ctrl_char(&key("6"), &Key::Dead(Some('^')), None), Some('6'));
        assert_eq!(ctrl_char(&key("i"), &key("İ"), None), Some('i'));
        assert_eq!(ctrl_char(&Key::Named(NamedKey::End), &key("1"), None), None);
    }

    #[test]
    fn physical_key_only_for_non_latin_layouts() {
        let km = Keymap::build(&default_keybindings()).unwrap();
        let cs = ModifiersState::CONTROL | ModifiersState::SHIFT;
        let azerty = fallback_char(&Key::Character("a".into()), PhysicalKey::Code(KeyCode::KeyQ));
        assert_eq!(azerty, None);
        assert_eq!(km.lookup_names(&[KeyName::Char('a')], azerty.map(KeyName::Char), cs), Some(Action::SplitAuto));
        let cyrillic = fallback_char(&Key::Character("ф".into()), PhysicalKey::Code(KeyCode::KeyA));
        assert_eq!(cyrillic, Some('a'));
        assert_eq!(km.lookup_names(&[KeyName::Char('ф')], cyrillic.map(KeyName::Char), cs), Some(Action::SplitAuto));
        assert_eq!(fallback_char(&Key::Named(NamedKey::Enter), PhysicalKey::Code(KeyCode::KeyA)), None);
    }
}
