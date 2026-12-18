use egui::color_picker::{color_edit_button_srgba, Alpha};
use egui::{Color32, ComboBox, RichText, ScrollArea};

use crate::config::{
    parse_color, Config, CursorShapeCfg, CustomCommand, ExitAction, FocusMode, ScrollbarPosition, TabPosition,
    ThemeMode, WindowState,
};
use crate::keys::{Action, KeyCombo};

#[derive(PartialEq, Eq, Clone, Copy)]
pub enum PrefsTab {
    Global,
    Profiles,
    Layouts,
    Keybindings,
    Plugins,
    About,
}

#[derive(PartialEq, Eq, Clone, Copy)]
pub enum ProfileTab {
    General,
    Command,
    Colors,
    Background,
    Scrolling,
    Titlebar,
}

#[derive(Clone)]
pub struct PrefsState {
    pub cfg: Config,
    pub original: Config,
    pub tab: PrefsTab,
    pub ptab: ProfileTab,
    pub profile: String,
    pub new_profile: String,
    pub new_layout: String,
    pub errors: Vec<String>,
    pub filter: String,
    pub checked: String,
    pub closing: bool,
}

pub enum PrefsResult {
    Keep,
    /// Closed, with the last changes if they are valid.
    Close(Option<Box<Config>>),
    Apply(Box<Config>),
    SaveLayout(String),
}

fn snapshot(c: &Config) -> String {
    toml::to_string(c).unwrap_or_default()
}

impl PrefsState {
    pub fn new(cfg: &Config, tab: PrefsTab, profile: &str) -> Self {
        Self {
            cfg: cfg.clone(),
            original: cfg.clone(),
            tab,
            ptab: ProfileTab::General,
            profile: profile.to_string(),
            new_profile: String::new(),
            new_layout: String::new(),
            errors: Vec::new(),
            filter: String::new(),
            checked: snapshot(cfg),
            closing: false,
        }
    }

    /// Take over settings saved from another window.
    pub fn sync(&mut self, cfg: &Config) {
        let snap = snapshot(cfg);
        if snap != self.checked {
            self.cfg = cfg.clone();
            self.original = cfg.clone();
            self.checked = snap;
        }
    }

    /// Changes since the last check, if they are valid.
    fn pending(&mut self) -> Option<Box<Config>> {
        let snap = snapshot(&self.cfg);
        if snap == self.checked {
            return None;
        }
        self.checked = snap;
        let mut c = self.cfg.clone();
        c.reload_keymap();
        match c.validate().and_then(|()| c.check_new_fonts(&self.original)) {
            Ok(()) => {
                self.errors.clear();
                Some(Box::new(c))
            }
            Err(e) => {
                self.errors = e;
                None
            }
        }
    }
}

fn color_button(ui: &mut egui::Ui, s: &mut String) {
    let mut c = parse_color(s).map(|c| Color32::from_rgb(c[0], c[1], c[2])).unwrap_or(Color32::BLACK);
    if color_edit_button_srgba(ui, &mut c, Alpha::Opaque).changed() {
        *s = format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b());
    }
}

fn row_color(ui: &mut egui::Ui, label: &str, s: &mut String) {
    ui.label(label);
    color_button(ui, s);
    ui.end_row();
}

fn combo<T: PartialEq + Copy>(ui: &mut egui::Ui, id: &str, value: &mut T, options: &[(T, &str)]) {
    let current = options.iter().find(|(v, _)| v == value).map(|(_, n)| *n).unwrap_or("?");
    ComboBox::from_id_salt(id).selected_text(current).show_ui(ui, |ui| {
        for (v, n) in options {
            ui.selectable_value(value, *v, *n);
        }
    });
}

fn row_combo<T: PartialEq + Copy>(ui: &mut egui::Ui, label: &str, value: &mut T, options: &[(T, &str)]) {
    ui.label(label);
    combo(ui, label, value, options);
    ui.end_row();
}

fn heading(ui: &mut egui::Ui, s: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(s).strong());
}

fn global_tab(ui: &mut egui::Ui, cfg: &mut Config) {
    let g = &mut cfg.global;
    heading(ui, "Behavior");
    egui::Grid::new("g_beh").num_columns(2).spacing([18.0, 8.0]).show(ui, |ui| {
        row_combo(ui, "Window state:", &mut g.window_state, &[
            (WindowState::Normal, "Normal"),
            (WindowState::Maximise, "Maximised"),
            (WindowState::Fullscreen, "Fullscreen"),
        ]);
        ui.label("");
        ui.checkbox(&mut g.always_on_top, "Always on top");
        ui.end_row();
        ui.label("Ask Before Closing:");
        let mut ask = !g.suppress_multiple_term_dialog;
        combo(ui, "ask", &mut ask, &[(true, "Multiple Terminals"), (false, "Never")]);
        g.suppress_multiple_term_dialog = !ask;
        ui.end_row();
        row_combo(ui, "Mouse focus:", &mut g.focus, &[(FocusMode::Click, "Click"), (FocusMode::Mouse, "Mouse")]);
        ui.label("");
        ui.checkbox(&mut g.link_single_click, "Open links with a single click (instead of Ctrl-left click)");
        ui.end_row();
        ui.label("");
        ui.checkbox(&mut g.case_sensitive, "Case sensitive search");
        ui.end_row();
    });
    heading(ui, "Appearance");
    egui::Grid::new("g_app").num_columns(2).spacing([18.0, 8.0]).show(ui, |ui| {
        ui.label("");
        let mut borders = !g.borderless;
        ui.checkbox(&mut borders, "Window borders");
        g.borderless = !borders;
        ui.end_row();
        ui.label("Unfocused terminal font brightness:");
        let mut pct = (g.inactive_color_offset * 100.0).round();
        if ui.add(egui::Slider::new(&mut pct, 0.0..=100.0).suffix("%")).changed() {
            g.inactive_color_offset = pct / 100.0;
        }
        ui.end_row();
        ui.label("Terminal separator size:");
        ui.add(egui::Slider::new(&mut g.handle_size, 0.0..=20.0).step_by(1.0).clamping(egui::SliderClamping::Edits));
        ui.end_row();
        row_combo(ui, "Tab position:", &mut g.tab_position, &[
            (TabPosition::Top, "Top"),
            (TabPosition::Bottom, "Bottom"),
            (TabPosition::Hidden, "Hidden"),
        ]);
        ui.label("");
        ui.checkbox(&mut g.homogeneous_tabbar, "Tabs homogeneous");
        ui.end_row();
        ui.label("");
        ui.checkbox(&mut g.close_button_on_tab, "Close button on tabs");
        ui.end_row();
        row_combo(ui, "Theme:", &mut g.theme, &[
            (ThemeMode::Auto, "System"),
            (ThemeMode::Light, "Light"),
            (ThemeMode::Dark, "Dark"),
        ]);
    });
}

const FG_BG_SCHEMES: &[(&str, &str, &str)] = &[
    ("Grey on black", "#aaaaaa", "#000000"),
    ("Black on yellow", "#000000", "#ffffdd"),
    ("Black on white", "#000000", "#ffffff"),
    ("White on black", "#ffffff", "#000000"),
    ("Green on black", "#00ff00", "#000000"),
    ("Orange on black", "#e53c00", "#000000"),
    ("Ambience", "#ffffff", "#300a24"),
    ("Solarized light", "#657b83", "#fdf6e3"),
    ("Solarized dark", "#839496", "#002b36"),
    ("Gruvbox light", "#3c3836", "#fbf1c7"),
    ("Gruvbox dark", "#ebdbb2", "#282828"),
];

const PALETTES: &[(&str, [&str; 16])] = &[
    ("Tango", crate::config::DEFAULT_PALETTE),
    ("Linux", [
        "#000000", "#aa0000", "#00aa00", "#aa5500", "#0000aa", "#aa00aa", "#00aaaa", "#aaaaaa",
        "#555555", "#ff5555", "#55ff55", "#ffff55", "#5555ff", "#ff55ff", "#55ffff", "#ffffff",
    ]),
    ("XTerm", [
        "#000000", "#cd0000", "#00cd00", "#cdcd00", "#0000ee", "#cd00cd", "#00cdcd", "#e5e5e5",
        "#7f7f7f", "#ff0000", "#00ff00", "#ffff00", "#5c5cff", "#ff00ff", "#00ffff", "#ffffff",
    ]),
    ("Rxvt", [
        "#000000", "#cd0000", "#00cd00", "#cdcd00", "#0000cd", "#cd00cd", "#00cdcd", "#faebd7",
        "#404040", "#ff0000", "#00ff00", "#ffff00", "#0000ff", "#ff00ff", "#00ffff", "#ffffff",
    ]),
    ("Solarized", [
        "#073642", "#dc322f", "#859900", "#b58900", "#268bd2", "#d33682", "#2aa198", "#eee8d5",
        "#002b36", "#cb4b16", "#586e75", "#657b83", "#839496", "#6c71c4", "#93a1a1", "#fdf6e3",
    ]),
    ("Gruvbox light", [
        "#fbf1c7", "#cc241d", "#98971a", "#d79921", "#458588", "#b16286", "#689d6a", "#7c6f64",
        "#928374", "#9d0006", "#79740e", "#b57614", "#076678", "#8f3f71", "#427b58", "#3c3836",
    ]),
    ("Gruvbox dark", [
        "#282828", "#cc241d", "#98971a", "#d79921", "#458588", "#b16286", "#689d6a", "#a89984",
        "#928374", "#fb4934", "#b8bb26", "#fabd2f", "#83a598", "#d3869b", "#8ec07c", "#ebdbb2",
    ]),
];

fn profile_tab(ui: &mut egui::Ui, st: &mut PrefsState) {
    let mut names = st.cfg.profile_names();
    names.sort_by_key(|n| n.to_lowercase());
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(150.0);
            egui::Frame::none().stroke(ui.visuals().widgets.inactive.bg_stroke).fill(ui.visuals().extreme_bg_color).show(ui, |ui| {
                ui.set_min_height(300.0);
                ui.set_width(150.0);
                for n in &names {
                    ui.selectable_value(&mut st.profile, n.clone(), n);
                }
            });
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut st.new_profile).hint_text("name").desired_width(80.0));
                let name = st.new_profile.trim().to_string();
                if ui.button("➕").on_hover_text("Add").clicked() && crate::config::valid_name(&name) && !st.cfg.profiles.contains_key(&name) {
                    let base = st.cfg.profile(&st.profile).clone();
                    st.cfg.profiles.insert(name.clone(), base);
                    st.profile = name;
                    st.new_profile.clear();
                }
                if st.profile != "default" && ui.button("➖").on_hover_text("Remove").clicked() {
                    st.cfg.remove_profile(&st.profile);
                    st.profile = "default".into();
                }
            });
        });
        ui.separator();
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                for (t, n) in [
                    (ProfileTab::General, "General"),
                    (ProfileTab::Command, "Command"),
                    (ProfileTab::Colors, "Colors"),
                    (ProfileTab::Background, "Background"),
                    (ProfileTab::Scrolling, "Scrolling"),
                    (ProfileTab::Titlebar, "Titlebar"),
                ] {
                    ui.selectable_value(&mut st.ptab, t, n);
                }
            });
            ui.separator();
            let ptab = st.ptab;
            if ptab == ProfileTab::Titlebar {
                titlebar_tab(ui, &mut st.cfg);
                return;
            }
            let Some(p) = st.cfg.profiles.get_mut(&st.profile) else { return };
            match ptab {
                ProfileTab::General => {
                    egui::Grid::new("p_gen").num_columns(2).spacing([18.0, 8.0]).show(ui, |ui| {
                        ui.label("");
                        let mut sys = p.system_font();
                        if ui.checkbox(&mut sys, "Use the system fixed width font").changed() {
                            p.use_system_font = Some(sys);
                        }
                        ui.end_row();
                        ui.label("Font file:");
                        ui.add_enabled(!p.system_font(), egui::TextEdit::singleline(&mut p.font).desired_width(240.0));
                        ui.end_row();
                        ui.label("Font size:");
                        ui.add_enabled(!p.system_font(), egui::DragValue::new(&mut p.font_size).range(4.0..=200.0).update_while_editing(false));
                        ui.end_row();
                        ui.label("");
                        ui.checkbox(&mut p.show_titlebar, "Show titlebar");
                        ui.end_row();
                        ui.label("");
                        ui.checkbox(&mut p.copy_on_selection, "Copy on selection");
                        ui.end_row();
                        ui.label("Select-by-word characters:");
                        ui.text_edit_singleline(&mut p.word_chars);
                        ui.end_row();
                    });
                    heading(ui, "Cursor");
                    egui::Grid::new("p_cur").num_columns(2).spacing([18.0, 8.0]).show(ui, |ui| {
                        row_combo(ui, "Shape:", &mut p.cursor_shape, &[
                            (CursorShapeCfg::Block, "Block"),
                            (CursorShapeCfg::Underline, "Underline"),
                            (CursorShapeCfg::Ibeam, "I-Beam"),
                        ]);
                        ui.label("");
                        ui.checkbox(&mut p.cursor_blink, "Blink");
                        ui.end_row();
                        row_color(ui, "Color:", &mut p.cursor_color);
                    });
                    heading(ui, "Terminal bell");
                    ui.checkbox(&mut p.icon_bell, "Titlebar icon");
                    ui.checkbox(&mut p.visible_bell, "Visual flash");
                    ui.checkbox(&mut p.urgent_bell, "Window list flash");
                }
                ProfileTab::Command => {
                    ui.checkbox(&mut p.login_shell, "Run command as a login shell");
                    ui.checkbox(&mut p.use_custom_command, "Run a custom command instead of my shell");
                    egui::Grid::new("p_cmd").num_columns(2).spacing([18.0, 8.0]).show(ui, |ui| {
                        ui.label("Custom command:");
                        ui.add_enabled(p.use_custom_command, egui::TextEdit::singleline(&mut p.custom_command).desired_width(260.0));
                        ui.end_row();
                        row_combo(ui, "When command exits:", &mut p.exit_action, &[
                            (ExitAction::Close, "Exit the terminal"),
                            (ExitAction::Restart, "Restart the command"),
                            (ExitAction::Hold, "Hold the terminal open"),
                        ]);
                    });
                    ui.checkbox(&mut p.option_as_meta, "Option key acts as Meta (macOS)");
                }
                ProfileTab::Colors => {
                    heading(ui, "Foreground and Background");
                    egui::Grid::new("p_col").num_columns(2).spacing([18.0, 8.0]).show(ui, |ui| {
                        ui.label("Built-in schemes:");
                        let cur = FG_BG_SCHEMES.iter().find(|(_, f, b)| *f == p.foreground_color && *b == p.background_color).map(|s| s.0).unwrap_or("Custom");
                        ComboBox::from_id_salt("fgbg").selected_text(cur).show_ui(ui, |ui| {
                            for (n, f, b) in FG_BG_SCHEMES {
                                if ui.selectable_label(cur == *n, *n).clicked() {
                                    p.foreground_color = f.to_string();
                                    p.background_color = b.to_string();
                                }
                            }
                        });
                        ui.end_row();
                        row_color(ui, "Foreground:", &mut p.foreground_color);
                        row_color(ui, "Background:", &mut p.background_color);
                        ui.label("Selection:");
                        ui.horizontal(|ui| {
                            let mut reverse = p.selection_color.is_empty();
                            if ui.checkbox(&mut reverse, "Reverse video").changed() {
                                p.selection_color = if reverse { String::new() } else { "#4a6984".into() };
                            }
                            if !reverse {
                                color_button(ui, &mut p.selection_color);
                            }
                        });
                        ui.end_row();
                    });
                    heading(ui, "Palette");
                    egui::Grid::new("p_pal").num_columns(2).spacing([18.0, 8.0]).show(ui, |ui| {
                        ui.label("Built-in schemes:");
                        let cur = PALETTES.iter().find(|(_, pal)| pal.iter().zip(&p.palette).all(|(a, b)| a == b)).map(|s| s.0).unwrap_or("Custom");
                        ComboBox::from_id_salt("pal").selected_text(cur).show_ui(ui, |ui| {
                            for (n, pal) in PALETTES {
                                if ui.selectable_label(cur == *n, *n).clicked() {
                                    p.palette = pal.iter().map(|s| s.to_string()).collect();
                                }
                            }
                        });
                        ui.end_row();
                        ui.label("Color palette:");
                        ui.vertical(|ui| {
                            for row in 0..2 {
                                ui.horizontal(|ui| {
                                    for c in p.palette.iter_mut().skip(row * 8).take(8) {
                                        color_button(ui, c);
                                    }
                                });
                            }
                        });
                        ui.end_row();
                        ui.label("");
                        ui.checkbox(&mut p.bold_is_bright, "Show bold text in bright colors");
                        ui.end_row();
                    });
                }
                ProfileTab::Background => {
                    let mut transparent = p.background_darkness < 1.0;
                    ui.radio_value(&mut transparent, false, "Solid color");
                    ui.radio_value(&mut transparent, true, "Transparent background");
                    if !transparent {
                        p.background_darkness = 1.0;
                    } else if p.background_darkness >= 1.0 {
                        p.background_darkness = 0.5;
                    }
                    ui.add_enabled_ui(transparent, |ui| {
                        ui.horizontal(|ui| {
                            ui.label("Shade background:");
                            let range = egui::Slider::new(&mut p.background_darkness, 0.0..=0.99);
                            ui.add(range.clamping(egui::SliderClamping::Edits).show_value(false));
                        });
                    });
                }
                ProfileTab::Scrolling => {
                    egui::Grid::new("p_scr").num_columns(2).spacing([18.0, 8.0]).show(ui, |ui| {
                        row_combo(ui, "Scrollbar is:", &mut p.scrollbar_position, &[
                            (ScrollbarPosition::Left, "On the left side"),
                            (ScrollbarPosition::Right, "On the right side"),
                            (ScrollbarPosition::Hidden, "Disabled"),
                        ]);
                        ui.label("");
                        ui.checkbox(&mut p.scroll_on_output, "Scroll on output");
                        ui.end_row();
                        ui.label("");
                        ui.checkbox(&mut p.scroll_on_keystroke, "Scroll on keystroke");
                        ui.end_row();
                        ui.label("");
                        ui.checkbox(&mut p.scrollback_infinite, "Infinite Scrollback");
                        ui.end_row();
                        ui.label("Scrollback:");
                        ui.horizontal(|ui| {
                            // a half-typed number must not cut the scrollback
                            let lines = egui::DragValue::new(&mut p.scrollback_lines).range(0..=crate::config::MAX_SCROLLBACK);
                            ui.add_enabled(!p.scrollback_infinite, lines.update_while_editing(false));
                            ui.label("lines");
                        });
                        ui.end_row();
                    });
                }
                ProfileTab::Titlebar => {}
            }
        });
    });
}

fn titlebar_tab(ui: &mut egui::Ui, cfg: &mut Config) {
    let g = &mut cfg.global;
    egui::Grid::new("p_tb").num_columns(3).spacing([18.0, 8.0]).show(ui, |ui| {
        ui.label("");
        ui.label("Foreground:");
        ui.label("Background:");
        ui.end_row();
        ui.label("Focused");
        color_button(ui, &mut g.title_transmit_fg_color);
        color_button(ui, &mut g.title_transmit_bg_color);
        ui.end_row();
        ui.label("Inactive");
        color_button(ui, &mut g.title_inactive_fg_color);
        color_button(ui, &mut g.title_inactive_bg_color);
        ui.end_row();
        ui.label("Receiving");
        color_button(ui, &mut g.title_receive_fg_color);
        color_button(ui, &mut g.title_receive_bg_color);
        ui.end_row();
    });
    ui.checkbox(&mut g.title_hide_sizetext, "Hide size from title");
    ui.checkbox(&mut g.title_use_system_font, "Use the system font");
    ui.add_enabled_ui(!g.title_use_system_font, |ui| {
        ui.horizontal(|ui| {
            ui.label("Font size:");
            ui.add(egui::DragValue::new(&mut g.title_font_size).range(6.0..=48.0).update_while_editing(false));
        });
    });
}

fn layouts_tab(ui: &mut egui::Ui, st: &mut PrefsState, result: &mut PrefsResult) {
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            egui::Frame::none().stroke(ui.visuals().widgets.inactive.bg_stroke).fill(ui.visuals().extreme_bg_color).show(ui, |ui| {
                ui.set_min_size(egui::vec2(220.0, 300.0));
                if st.cfg.layouts.is_empty() {
                    ui.weak("No saved layouts");
                }
                let mut remove = None;
                for (name, l) in &st.cfg.layouts {
                    ui.horizontal(|ui| {
                        ui.label(name);
                        ui.weak(format!("{} tab(s)", l.tabs.len()));
                        if ui.small_button("✖").on_hover_text("Remove").clicked() {
                            remove = Some(name.clone());
                        }
                    });
                }
                if let Some(n) = remove {
                    st.cfg.layouts.remove(&n);
                }
            });
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut st.new_layout).hint_text("new layout name").desired_width(140.0));
                let name = st.new_layout.trim().to_string();
                if ui.button("Add").on_hover_text("Save the current window as a layout").clicked() && !name.is_empty() {
                    *result = PrefsResult::SaveLayout(name);
                    st.new_layout.clear();
                }
            });
        });
    });
}

fn keybindings_tab(ui: &mut egui::Ui, st: &mut PrefsState) {
    ui.horizontal(|ui| {
        ui.label("Filter:");
        ui.text_edit_singleline(&mut st.filter);
        if ui.button("Reset to defaults").clicked() {
            st.cfg.keybindings = crate::keys::default_keybindings();
        }
    });
    let filter = st.filter.to_lowercase();
    egui::Grid::new("keys").num_columns(3).striped(true).spacing([18.0, 4.0]).show(ui, |ui| {
        ui.label(RichText::new("Name").strong());
        ui.label(RichText::new("Action").strong());
        ui.label(RichText::new("Keybinding").strong());
        ui.end_row();
        for action in Action::ALL {
            if !filter.is_empty() && !action.name().contains(&filter) && !action.description().to_lowercase().contains(&filter) {
                continue;
            }
            let entry = st.cfg.keybindings.entry(action.name().to_string()).or_default();
            ui.label(action.name());
            ui.label(action.description());
            let valid = entry.split(',').map(str::trim).filter(|p| !p.is_empty()).all(|p| KeyCombo::parse(p).is_ok());
            let edit = egui::TextEdit::singleline(entry).desired_width(200.0).hint_text("Disabled");
            ui.add(if valid { edit } else { edit.text_color(Color32::RED) });
            ui.end_row();
        }
    });
}

fn plugins_tab(ui: &mut egui::Ui, cfg: &mut Config) {
    ui.label(RichText::new("Custom Commands").strong());
    let mut remove = None;
    egui::Grid::new("cmds").num_columns(4).spacing([10.0, 6.0]).show(ui, |ui| {
        for (i, c) in cfg.global.custom_commands.iter_mut().enumerate() {
            ui.checkbox(&mut c.enabled, "");
            ui.add(egui::TextEdit::singleline(&mut c.name).hint_text("Name").desired_width(140.0));
            ui.add(egui::TextEdit::singleline(&mut c.command).hint_text("Command").desired_width(280.0));
            if ui.small_button("✖").clicked() {
                remove = Some(i);
            }
            ui.end_row();
        }
    });
    if let Some(i) = remove {
        cfg.global.custom_commands.remove(i);
    }
    if ui.button("New").clicked() {
        cfg.global.custom_commands.push(CustomCommand { name: "New Command".into(), command: String::new(), enabled: true });
    }
}

fn about_tab(ui: &mut egui::Ui) {
    ui.vertical_centered(|ui| {
        ui.add_space(20.0);
        ui.heading("Terminator RS");
        ui.label("The robot future of terminals");
        ui.label(format!("Version: {}", env!("CARGO_PKG_VERSION")));
        ui.add_space(10.0);
        ui.label("A Rust re-implementation of Terminator: arrange terminals in grids, tabs and groups.");
    });
}

pub fn prefs_ui(ctx: &egui::Context, st: &mut PrefsState, frame: egui::Frame) -> PrefsResult {
    let mut open = true;
    let mut close = false;
    let mut result = PrefsResult::Keep;
    egui::Window::new("Terminator Preferences")
        .open(&mut open)
        .frame(frame)
        .default_size([760.0, 560.0])
        .max_size(ctx.screen_rect().size() - egui::vec2(24.0, 80.0))
        .collapsible(false)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                for (t, n) in [
                    (PrefsTab::Global, "Global"),
                    (PrefsTab::Profiles, "Profiles"),
                    (PrefsTab::Layouts, "Layouts"),
                    (PrefsTab::Keybindings, "Keybindings"),
                    (PrefsTab::Plugins, "Plugins"),
                    (PrefsTab::About, "About"),
                ] {
                    ui.selectable_value(&mut st.tab, t, n);
                }
            });
            ui.separator();
            ScrollArea::both().max_height(ui.available_height() - 50.0).auto_shrink([false, false]).show(ui, |ui| match st.tab {
                PrefsTab::Global => global_tab(ui, &mut st.cfg),
                PrefsTab::Profiles => profile_tab(ui, st),
                PrefsTab::Layouts => layouts_tab(ui, st, &mut result),
                PrefsTab::Keybindings => keybindings_tab(ui, st),
                PrefsTab::Plugins => plugins_tab(ui, &mut st.cfg),
                PrefsTab::About => about_tab(ui),
            });
            ui.separator();
            for e in st.errors.iter().take(3) {
                ui.colored_label(Color32::RED, e);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Close").clicked() {
                    close = true;
                }
                if ui.button("Discard Changes").clicked() {
                    st.cfg = st.original.clone();
                    if !st.cfg.profiles.contains_key(&st.profile) {
                        st.profile = "default".into();
                    }
                }
            });
        });
    if st.closing {
        return PrefsResult::Close(st.pending());
    }
    if close || !open {
        // one more frame, so a value that is still being typed is taken over
        st.closing = true;
        ctx.request_repaint();
        return PrefsResult::Keep;
    }
    if matches!(result, PrefsResult::Keep) && !ctx.input(|i| i.pointer.any_down()) {
        if let Some(c) = st.pending() {
            result = PrefsResult::Apply(c);
        }
    }
    result
}
