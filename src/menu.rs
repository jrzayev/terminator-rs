use egui::{pos2, vec2, Align2, Color32, FontId, Rect, Sense, Stroke};

use crate::gtk::{menu_style, Theme};
use crate::icons;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    None,
    Check(bool),
    Radio(bool),
    SplitH,
    SplitV,
}

pub enum Entry<T> {
    Item { label: String, accel: Option<String>, icon: Icon, enabled: bool, value: T },
    Sep,
    Sub { label: String, items: Vec<Entry<T>> },
}

impl<T> Entry<T> {
    pub fn item(label: impl Into<String>, value: T) -> Self {
        Entry::Item { label: label.into(), accel: None, icon: Icon::None, enabled: true, value }
    }

    pub fn accel(mut self, a: Option<String>) -> Self {
        if let Entry::Item { accel, .. } = &mut self {
            *accel = a;
        }
        self
    }

    pub fn icon(mut self, i: Icon) -> Self {
        if let Entry::Item { icon, .. } = &mut self {
            *icon = i;
        }
        self
    }

    pub fn enabled(mut self, e: bool) -> Self {
        if let Entry::Item { enabled, .. } = &mut self {
            *enabled = e;
        }
        self
    }
}

const GUTTER: f32 = 26.0;
const PAD_X: f32 = 8.0;
const PAD_Y: f32 = 4.0;
const SEP_H: f32 = 7.0;
const WINDOW_GAP: f32 = 12.0;

fn measure<T>(ui: &egui::Ui, items: &[Entry<T>], font: &FontId) -> f32 {
    let w = |s: &str| ui.fonts(|f| f.layout_no_wrap(s.to_string(), font.clone(), Color32::WHITE).size().x);
    items
        .iter()
        .map(|e| match e {
            Entry::Item { label, accel, .. } => GUTTER + w(label) + accel.as_deref().map_or(0.0, |a| 40.0 + w(a)) + PAD_X * 2.0,
            Entry::Sub { label, .. } => GUTTER + w(label) + 40.0 + PAD_X,
            Entry::Sep => 0.0,
        })
        .fold(120.0, f32::max)
}

fn draw_icon(p: &egui::Painter, rect: Rect, icon: Icon, fg: Color32, t: &Theme) {
    match icon {
        Icon::None => {}
        Icon::SplitH => icons::split_horiz(p, rect, fg),
        Icon::SplitV => icons::split_vert(p, rect, fg),
        Icon::Check(on) => {
            let r = Rect::from_center_size(rect.center(), vec2(14.0, 14.0));
            p.rect(r, 3.0, if on { t.selected } else { t.base }, Stroke::new(1.0_f32, if on { t.selected } else { t.borders }));
            if on {
                let c = r.center();
                p.line_segment([pos2(c.x - 3.5, c.y), pos2(c.x - 1.0, c.y + 3.0)], Stroke::new(2.0_f32, Color32::WHITE));
                p.line_segment([pos2(c.x - 1.0, c.y + 3.0), pos2(c.x + 4.0, c.y - 3.0)], Stroke::new(2.0_f32, Color32::WHITE));
            }
        }
        Icon::Radio(on) => {
            let c = rect.center();
            p.circle(c, 7.0, if on { t.selected } else { t.base }, Stroke::new(1.0_f32, if on { t.selected } else { t.borders }));
            if on {
                p.circle_filled(c, 3.0, Color32::WHITE);
            }
        }
    }
}

/// Render a GTK-like menu; returns the chosen value.
pub fn show<T: Clone>(ui: &mut egui::Ui, t: &Theme, items: &[Entry<T>]) -> Option<T> {
    menu_style(ui, t);
    let font = egui::TextStyle::Button.resolve(ui.style());
    let width = measure(ui, items, &font);
    ui.set_min_width(width);
    let row_h = ui.fonts(|f| f.row_height(&font)) + PAD_Y * 2.0;
    let height: f32 = items.iter().map(|e| if matches!(e, Entry::Sep) { SEP_H } else { row_h }).sum();
    let max = ui.ctx().screen_rect().height() - WINDOW_GAP;
    if height <= max {
        return rows(ui, t, items, &font, width, row_h);
    }
    egui::ScrollArea::vertical().min_scrolled_height(max).max_height(max).show(ui, |ui| rows(ui, t, items, &font, width, row_h)).inner
}

fn rows<T: Clone>(ui: &mut egui::Ui, t: &Theme, items: &[Entry<T>], font: &FontId, width: f32, row_h: f32) -> Option<T> {
    let mut chosen = None;
    for e in items {
        match e {
            Entry::Sep => {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width().max(width), SEP_H), Sense::hover());
                ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0_f32, t.separator));
            }
            Entry::Item { label, accel, icon, enabled, value } => {
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width().max(width), row_h), if *enabled { Sense::click() } else { Sense::hover() });
                let hovered = *enabled && resp.hovered();
                let p = ui.painter();
                if hovered {
                    p.rect_filled(r, 0.0, t.selected);
                }
                let fg = if !*enabled {
                    t.insensitive
                } else if hovered {
                    t.selected_fg
                } else {
                    t.fg
                };
                let icon_rect = Rect::from_center_size(pos2(r.min.x + PAD_X + 8.0, r.center().y), vec2(16.0, 16.0));
                draw_icon(p, icon_rect, *icon, fg, t);
                p.text(pos2(r.min.x + PAD_X + GUTTER - 4.0, r.center().y), Align2::LEFT_CENTER, label, font.clone(), fg);
                if let Some(a) = accel {
                    let ac = if hovered { t.selected_fg } else { t.fg.gamma_multiply(0.55) };
                    p.text(pos2(r.max.x - PAD_X - 4.0, r.center().y), Align2::RIGHT_CENTER, a, font.clone(), ac);
                }
                if resp.clicked() && *enabled {
                    chosen = Some(value.clone());
                    ui.close_menu();
                }
            }
            Entry::Sub { label, items } => {
                let text = format!("{}{}", " ".repeat(5), label);
                let inner = ui.menu_button(text, |ui| show(ui, t, items));
                if let Some(Some(v)) = inner.inner {
                    chosen = Some(v);
                }
            }
        }
    }
    chosen
}
