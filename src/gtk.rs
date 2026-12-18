use std::path::{Path, PathBuf};
use std::process::Command;

use egui::{vec2, Color32, FontFamily, FontId, Margin, Rounding, Shadow, Stroke, TextStyle};

use crate::config::{config_home, read_font, ThemeMode};

/// Colors of the GTK3 Adwaita theme (light / dark) used by Terminator.
#[derive(Clone, Debug)]
pub struct Theme {
    pub dark: bool,
    pub bg: Color32,
    pub fg: Color32,
    pub base: Color32,
    pub selected: Color32,
    pub selected_fg: Color32,
    pub borders: Color32,
    pub insensitive: Color32,
    pub separator: Color32,
    pub button: Color32,
    pub button_hover: Color32,
    pub button_active: Color32,
    pub trough: Color32,
    pub slider: Color32,
    pub slider_hover: Color32,
    pub error: Color32,
}

impl Theme {
    pub fn light(accent: Option<Color32>) -> Theme {
        Theme {
            dark: false,
            bg: Color32::from_rgb(0xf6, 0xf5, 0xf4),
            fg: Color32::from_rgb(0x2e, 0x34, 0x36),
            base: Color32::WHITE,
            selected: accent.unwrap_or(Color32::from_rgb(0x35, 0x84, 0xe4)),
            selected_fg: Color32::WHITE,
            borders: Color32::from_rgb(0xcd, 0xc7, 0xc2),
            insensitive: Color32::from_rgb(0x92, 0x95, 0x95),
            separator: Color32::from_rgb(0xe0, 0xdd, 0xda),
            button: Color32::from_rgb(0xf0, 0xee, 0xec),
            button_hover: Color32::from_rgb(0xf8, 0xf8, 0xf7),
            button_active: Color32::from_rgb(0xd6, 0xd1, 0xcd),
            trough: Color32::from_rgb(0xce, 0xce, 0xce),
            slider: Color32::from_rgb(0x7e, 0x80, 0x87),
            slider_hover: Color32::from_rgb(0x56, 0x5b, 0x5d),
            error: Color32::from_rgb(0xcc, 0x00, 0x00),
        }
    }

    pub fn dark(accent: Option<Color32>) -> Theme {
        Theme {
            dark: true,
            bg: Color32::from_rgb(0x35, 0x35, 0x35),
            fg: Color32::from_rgb(0xee, 0xee, 0xec),
            base: Color32::from_rgb(0x2d, 0x2d, 0x2d),
            selected: accent.unwrap_or(Color32::from_rgb(0x15, 0x53, 0x9e)),
            selected_fg: Color32::WHITE,
            borders: Color32::from_rgb(0x1b, 0x1b, 0x1b),
            insensitive: Color32::from_rgb(0x91, 0x91, 0x90),
            separator: Color32::from_rgb(0x28, 0x28, 0x28),
            button: Color32::from_rgb(0x3a, 0x3a, 0x3a),
            button_hover: Color32::from_rgb(0x44, 0x44, 0x44),
            button_active: Color32::from_rgb(0x1e, 0x1e, 0x1e),
            trough: Color32::from_rgb(0x31, 0x31, 0x31),
            slider: Color32::from_rgb(0xa4, 0xa4, 0xa3),
            slider_hover: Color32::from_rgb(0xc9, 0xc9, 0xc7),
            error: Color32::from_rgb(0xcc, 0x00, 0x00),
        }
    }
}

/// A font file and the face inside it, collections (.ttc) hold several.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontFace {
    pub path: PathBuf,
    pub index: u32,
}

pub struct SystemFont {
    pub face: FontFace,
    pub px: f32,
}

#[derive(Default)]
pub struct SystemFonts {
    pub ui: Option<SystemFont>,
    pub ui_bold: Option<FontFace>,
    pub mono: Option<SystemFont>,
}

fn run(cmd: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(cmd).args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8(out.stdout).ok()?;
    Some(s.trim().trim_matches('\'').to_string())
}

fn gsettings(key: &str) -> Option<String> {
    run("gsettings", &["get", "org.gnome.desktop.interface", key]).filter(|s| !s.is_empty())
}

fn gtk_settings_ini(key: &str) -> Option<String> {
    let text = std::fs::read_to_string(config_home().join("gtk-3.0").join("settings.ini")).ok()?;
    text.lines().find_map(|l| {
        let (k, v) = l.split_once('=')?;
        (k.trim() == key).then(|| v.trim().trim_matches('"').to_string())
    })
}

fn theme_name() -> Option<String> {
    std::env::var("GTK_THEME").ok().filter(|s| !s.is_empty()).or_else(|| gsettings("gtk-theme")).or_else(|| gtk_settings_ini("gtk-theme-name"))
}

pub fn detect_dark() -> bool {
    if cfg!(target_os = "macos") {
        return run("defaults", &["read", "-g", "AppleInterfaceStyle"]).is_some_and(|s| s.eq_ignore_ascii_case("dark"));
    }
    if let Some(t) = theme_name() {
        if t.to_lowercase().contains("dark") {
            return true;
        }
    }
    if gsettings("color-scheme").is_some_and(|s| s.contains("dark")) {
        return true;
    }
    gtk_settings_ini("gtk-application-prefer-dark-theme").is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
}

fn detect_accent() -> Option<Color32> {
    let t = theme_name()?.to_lowercase();
    if t.starts_with("yaru") {
        Some(Color32::from_rgb(0xe9, 0x54, 0x20))
    } else if t.starts_with("breeze") {
        Some(Color32::from_rgb(0x3d, 0xae, 0xe9))
    } else if t.starts_with("mint") {
        Some(Color32::from_rgb(0x8f, 0xa8, 0x76))
    } else {
        None
    }
}

pub fn theme_for(mode: ThemeMode) -> Theme {
    let accent = if cfg!(target_os = "linux") { detect_accent() } else { None };
    let dark = match mode {
        ThemeMode::Light => false,
        ThemeMode::Dark => true,
        ThemeMode::Auto => detect_dark(),
    };
    if dark {
        Theme::dark(accent)
    } else {
        Theme::light(accent)
    }
}

/// Split a Pango font description "Family Name 11" into family and points.
pub fn split_pango(desc: &str) -> (String, Option<f32>) {
    let d = desc.trim();
    match d.rsplit_once(' ') {
        Some((fam, size)) => match size.parse::<f32>() {
            Ok(s) => (fam.trim().to_string(), Some(s)),
            Err(_) => (d.to_string(), None),
        },
        None => (d.to_string(), None),
    }
}

pub fn font_file(family: &str) -> Option<FontFace> {
    parse_face(&run("fc-match", &["-f", "%{index} %{file}", family])?).filter(|f| f.path.is_file())
}

/// Parse "INDEX FILE"; the upper half of the index names a variable font instance.
fn parse_face(found: &str) -> Option<FontFace> {
    let (index, path) = found.split_once(' ')?;
    let ok = [".ttf", ".otf", ".ttc"].iter().any(|e| path.to_lowercase().ends_with(e));
    ok.then_some(FontFace { path: path.into(), index: index.parse::<u32>().ok()? & 0xffff })
}

/// System fonts with the characters that monospace fonts lack, small files first.
const MAC_FONTS: [&str; 5] =
    ["Menlo.ttc", "Apple Symbols.ttf", "Supplemental/STIXTwoMath.otf", "Hiragino Sans GB.ttc", "Supplemental/Arial Unicode.ttf"];

/// Installed font that can draw a character.
pub fn font_with(c: char) -> Option<FontFace> {
    let draws = |f: &FontFace| {
        let Ok(bytes) = read_font(&f.path, f.index) else { return false };
        ab_glyph::FontRef::try_from_slice_and_index(&bytes, f.index).is_ok_and(|font| has_outline(&font, c))
    };
    if cfg!(target_os = "macos") {
        let dir = Path::new("/System/Library/Fonts");
        MAC_FONTS.iter().map(|f| FontFace { path: dir.join(f), index: 0 }).find(draws)
    } else {
        font_file(&format!("monospace:charset={:x}", c as u32)).filter(draws)
    }
}

/// False for missing characters and for bitmap fonts, which cannot be drawn.
pub fn has_outline(font: &ab_glyph::FontRef, c: char) -> bool {
    use ab_glyph::Font;
    let id = font.glyph_id(c);
    id.0 != 0 && font.outline(id).is_some()
}

const FONT_STYLES: [&str; 21] = [
    "thin", "extralight", "ultralight", "light", "semilight", "demilight", "book", "regular", "normal", "roman", "medium",
    "semibold", "demibold", "bold", "extrabold", "ultrabold", "heavy", "black", "italic", "oblique", "condensed",
];

/// Split trailing style words off a Pango family: "Foo Mono Semi-Bold Italic" gives "Foo Mono" and ":semibold:italic".
fn split_styles(family: &str) -> (String, String) {
    let mut words: Vec<&str> = family.split_whitespace().collect();
    let mut styles = String::new();
    while words.len() > 1 {
        let style = words[words.len() - 1].replace('-', "").to_lowercase();
        if !FONT_STYLES.contains(&style.as_str()) {
            break;
        }
        styles.insert_str(0, &format!(":{style}"));
        words.pop();
    }
    (words.join(" "), styles)
}

/// Like `font_file`, but never falls back to an unrelated (proportional) family.
pub fn mono_font_file(family: &str) -> Option<FontFace> {
    let find = |name: &str, styles: &str| {
        let pattern = format!("{}{styles}", name.replace('-', "\\-"));
        let found = run("fc-match", &["-f", "%{family}", &pattern])?;
        let generic = ["mono", "monospace"].iter().any(|g| name.eq_ignore_ascii_case(g));
        let same = found.split(',').any(|f| f.trim().eq_ignore_ascii_case(name));
        if generic || same { font_file(&pattern) } else { None }
    };
    let family = family.trim().trim_end_matches(',');
    let (base, styles) = split_styles(family);
    find(family, "").or_else(|| find(&base, &styles))
}

fn resolve(desc: Option<String>, fallback: &str, fallback_pt: f32, find: fn(&str) -> Option<FontFace>) -> Option<SystemFont> {
    let (family, pt) = desc.map(|d| split_pango(&d)).unwrap_or((fallback.to_string(), None));
    let face = find(&family).or_else(|| font_file(fallback))?;
    Some(SystemFont { face, px: (pt.unwrap_or(fallback_pt) * 4.0 / 3.0).round() })
}

pub fn detect_fonts() -> SystemFonts {
    if !cfg!(all(unix, not(target_os = "macos"))) {
        return SystemFonts::default();
    }
    let ui = gsettings("font-name").or_else(|| gtk_settings_ini("gtk-font-name"));
    let mono = gsettings("monospace-font-name");
    let family = ui.as_deref().map(|d| split_pango(d).0).unwrap_or_else(|| "Sans".into());
    let ui_bold = font_file(&format!("{family}:bold"));
    SystemFonts { ui: resolve(ui, "Sans", 11.0, font_file), ui_bold, mono: resolve(mono, "Monospace", 10.0, mono_font_file) }
}

/// Make egui look like a GTK3 application.
pub fn apply_style(ctx: &egui::Context, t: &Theme, ui_px: f32) {
    let mut style = (*ctx.style()).clone();
    style.visuals = if t.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    let v = &mut style.visuals;
    let r5 = Rounding::same(5.0);
    v.panel_fill = t.bg;
    v.window_fill = t.base;
    v.extreme_bg_color = t.base;
    v.faint_bg_color = t.bg;
    v.code_bg_color = t.base;
    v.window_stroke = Stroke::new(1.0_f32, t.borders);
    v.window_rounding = Rounding::same(8.0);
    v.menu_rounding = r5;
    v.window_shadow = Shadow { offset: vec2(0.0, 3.0), blur: 12.0, spread: 0.0, color: Color32::from_black_alpha(70) };
    v.popup_shadow = Shadow { offset: vec2(0.0, 2.0), blur: 8.0, spread: 0.0, color: Color32::from_black_alpha(60) };
    v.selection.bg_fill = t.selected;
    v.selection.stroke = Stroke::new(1.0_f32, t.selected_fg);
    v.hyperlink_color = t.selected;
    v.warn_fg_color = Color32::from_rgb(0xf5, 0x79, 0x00);
    v.error_fg_color = t.error;
    v.striped = false;
    v.widgets.noninteractive.bg_fill = t.bg;
    v.widgets.noninteractive.weak_bg_fill = t.bg;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, t.separator);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, t.fg);
    v.widgets.noninteractive.rounding = r5;
    v.widgets.inactive.bg_fill = t.base;
    v.widgets.inactive.weak_bg_fill = t.button;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, t.borders);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, t.fg);
    v.widgets.inactive.rounding = r5;
    v.widgets.inactive.expansion = 0.0;
    v.widgets.hovered.bg_fill = t.base;
    v.widgets.hovered.weak_bg_fill = t.button_hover;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, t.borders);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, t.fg);
    v.widgets.hovered.rounding = r5;
    v.widgets.hovered.expansion = 0.0;
    v.widgets.active.bg_fill = t.base;
    v.widgets.active.weak_bg_fill = t.button_active;
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, t.borders);
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, t.fg);
    v.widgets.active.rounding = r5;
    v.widgets.active.expansion = 0.0;
    v.widgets.open = v.widgets.active;
    v.text_cursor.stroke = Stroke::new(1.0_f32, t.fg);
    let s = &mut style.spacing;
    s.item_spacing = vec2(6.0, 6.0);
    s.button_padding = vec2(10.0, 5.0);
    s.interact_size = vec2(24.0, 24.0);
    s.menu_margin = Margin::symmetric(0.0, 4.0);
    s.window_margin = Margin::same(12.0);
    s.menu_width = 160.0;
    s.icon_width = 14.0;
    s.icon_width_inner = 8.0;
    s.icon_spacing = 6.0;
    style.text_styles = [
        (TextStyle::Small, FontId::new((ui_px * 0.85).round(), FontFamily::Proportional)),
        (TextStyle::Body, FontId::new(ui_px, FontFamily::Proportional)),
        (TextStyle::Button, FontId::new(ui_px, FontFamily::Proportional)),
        (TextStyle::Heading, FontId::new((ui_px * 1.3).round(), FontFamily::Proportional)),
        (TextStyle::Monospace, FontId::new(ui_px, FontFamily::Monospace)),
    ]
    .into();
    style.interaction.selectable_labels = false;
    ctx.set_theme(if t.dark { egui::Theme::Dark } else { egui::Theme::Light });
    ctx.style_mut_of(egui::Theme::Dark, |s| *s = style.clone());
    ctx.style_mut_of(egui::Theme::Light, |s| *s = style);
}

/// Style for items inside a GTK popup menu.
pub fn menu_style(ui: &mut egui::Ui, t: &Theme) {
    let st = ui.style_mut();
    for w in [&mut st.visuals.widgets.hovered, &mut st.visuals.widgets.open, &mut st.visuals.widgets.active] {
        w.weak_bg_fill = t.selected;
        w.bg_fill = t.selected;
        w.bg_stroke = Stroke::NONE;
        w.fg_stroke = Stroke::new(1.0_f32, t.selected_fg);
        w.rounding = Rounding::ZERO;
        w.expansion = 0.0;
    }
    st.visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    st.visuals.widgets.inactive.bg_stroke = Stroke::NONE;
    st.spacing.item_spacing = vec2(0.0, 0.0);
    st.spacing.button_padding = vec2(6.0, 4.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_style_words() {
        assert_eq!(split_styles("DejaVu Sans Mono Bold"), ("DejaVu Sans Mono".into(), ":bold".into()));
        assert_eq!(split_styles("Foo Mono Semi-Bold Italic"), ("Foo Mono".into(), ":semibold:italic".into()));
        assert_eq!(split_styles("Ubuntu Mono"), ("Ubuntu Mono".into(), String::new()));
        assert_eq!(split_styles("Bold"), ("Bold".into(), String::new()));
    }

    #[test]
    fn font_face_index() {
        let face = |path: &str, index| Some(FontFace { path: path.into(), index });
        assert_eq!(parse_face("0 /f/Deja Vu.ttf"), face("/f/Deja Vu.ttf", 0));
        assert_eq!(parse_face("65538 /f/NotoSansCJK.ttc"), face("/f/NotoSansCJK.ttc", 2));
        assert_eq!(parse_face("0 /f/fixed.pcf.gz"), None);
    }
}
