use std::collections::HashSet;

use alacritty_terminal::index::Point;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::color::Colors;
use alacritty_terminal::term::{Term, TermMode};
use alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor};
use egui::{pos2, vec2, Align2, Color32, FontId, Painter, Rect, Stroke};

use crate::terminal::{dim, EventProxy, Palette};

/// Snap a length to whole physical pixels.
pub fn snap(v: f32, ppp: f32) -> f32 {
    (v * ppp).round() / ppp
}

/// Cell size matching epaint's per-glyph pen rounding, so text runs never drift off the grid.
pub fn cell_metrics(fonts: &egui::epaint::Fonts, font: &FontId, ppp: f32, line_height: f32) -> (f32, f32) {
    let min = 1.0 / ppp;
    let cw = snap(fonts.glyph_width(font, 'M'), ppp).max(min);
    let ch = snap(fonts.row_height(font) * line_height, ppp).max(min);
    (cw, ch)
}

pub struct RenderParams<'a> {
    pub origin: egui::Pos2,
    pub cell_w: f32,
    pub cell_h: f32,
    pub font: &'a FontId,
    pub focused: bool,
    pub cursor_on: bool,
    pub url: Option<(Point, Point)>,
    pub fg_dim: f32,
}

/// Characters already looked up in a font and those it cannot draw.
#[derive(Default)]
pub struct Glyphs {
    seen: HashSet<char>,
    pub missing: Vec<char>,
}

impl Glyphs {
    pub fn check(&mut self, ctx: &egui::Context, font: &FontId, c: char) {
        if !c.is_ascii() && self.seen.insert(c) && !ctx.fonts(|f| f.has_glyph(font, c)) {
            self.missing.push(c);
        }
    }
}

fn scale(c: Color32, f: f32) -> Color32 {
    if f >= 1.0 {
        return c;
    }
    Color32::from_rgb((c.r() as f32 * f) as u8, (c.g() as f32 * f) as u8, (c.b() as f32 * f) as u8)
}

fn resolve(color: Color, flags: Flags, pal: &Palette, ov: &Colors, is_fg: bool) -> Color32 {
    match color {
        Color::Spec(rgb) => {
            let c = Color32::from_rgb(rgb.r, rgb.g, rgb.b);
            if is_fg && flags.contains(Flags::DIM) {
                dim(c)
            } else {
                c
            }
        }
        Color::Indexed(i) => {
            let mut idx = i as usize;
            if is_fg && pal.bold_is_bright && flags.contains(Flags::BOLD) && idx < 8 {
                idx += 8;
            }
            let c = pal.resolve_index(ov, idx);
            if is_fg && flags.contains(Flags::DIM) {
                dim(c)
            } else {
                c
            }
        }
        Color::Named(n) => {
            let mut idx = n as usize;
            if is_fg {
                if flags.contains(Flags::DIM) {
                    idx = match n {
                        NamedColor::Foreground => NamedColor::DimForeground as usize,
                        _ if idx < 8 => idx + NamedColor::DimBlack as usize,
                        _ => idx,
                    };
                } else if pal.bold_is_bright && flags.contains(Flags::BOLD) {
                    idx = match n {
                        NamedColor::Foreground => NamedColor::BrightForeground as usize,
                        _ if idx < 8 => idx + 8,
                        _ => idx,
                    };
                }
            }
            pal.resolve_index(ov, idx)
        }
    }
}

struct TextRun {
    x: f32,
    y: f32,
    text: String,
    color: Color32,
    bold: bool,
    italic: bool,
}

/// Paint the visible terminal grid.
pub fn draw_grid(painter: &Painter, term: &Term<EventProxy>, pal: &Palette, p: &RenderParams, glyphs: &mut Glyphs) {
    let content = term.renderable_content();
    let offset = content.display_offset as i32;
    let ov = content.colors;
    let default_bg = pal.resolve_index(ov, NamedColor::Background as usize);
    let selection = content.selection;
    let cursor = content.cursor;
    let mode = content.mode;
    let cw = p.cell_w;
    let ch = p.cell_h;

    let mut bg_rects: Vec<(Rect, Color32)> = Vec::new();
    let mut runs: Vec<TextRun> = Vec::new();
    let mut lines: Vec<(egui::Pos2, egui::Pos2, Color32)> = Vec::new();
    let mut cur: Option<TextRun> = None;
    let mut last_line = i32::MIN;
    let mut next_col = usize::MAX;

    let flush = |cur: &mut Option<TextRun>, runs: &mut Vec<TextRun>| {
        if let Some(r) = cur.take() {
            if !r.text.trim().is_empty() {
                runs.push(r);
            }
        }
    };

    let mut cursor_cell: Option<(Rect, char, Color32)> = None;

    for indexed in content.display_iter {
        let cell = indexed.cell;
        let point = indexed.point;
        let vline = point.line.0 + offset;
        let col = point.column.0;
        if cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
            continue;
        }
        let x = p.origin.x + col as f32 * cw;
        let y = p.origin.y + vline as f32 * ch;
        let wide = cell.flags.contains(Flags::WIDE_CHAR);
        let w = if wide { cw * 2.0 } else { cw };

        let mut fg = scale(resolve(cell.fg, cell.flags, pal, ov, true), p.fg_dim);
        let mut bg = resolve(cell.bg, cell.flags, pal, ov, false);
        if cell.flags.contains(Flags::INVERSE) {
            std::mem::swap(&mut fg, &mut bg);
        }
        let selected = selection.is_some_and(|s| s.contains(point));
        if selected {
            match pal.selection {
                Some(c) => bg = c,
                None => std::mem::swap(&mut fg, &mut bg),
            }
        }
        let hidden = cell.flags.contains(Flags::HIDDEN);
        let is_cursor = point == cursor.point && mode.contains(TermMode::SHOW_CURSOR);
        if is_cursor {
            cursor_cell = Some((Rect::from_min_size(pos2(x, y), vec2(w, ch)), if hidden { ' ' } else { cell.c }, bg));
        }

        if bg != default_bg {
            let r = Rect::from_min_size(pos2(x, y), vec2(w, ch));
            match bg_rects.last_mut() {
                Some((last, c)) if *c == bg && (last.max.x - r.min.x).abs() < 0.5 && last.min.y == r.min.y => {
                    last.max.x = r.max.x;
                }
                _ => bg_rects.push((r, bg)),
            }
        }

        let c = cell.c;
        if cell.flags.intersects(Flags::ALL_UNDERLINES) {
            lines.push((pos2(x, y + ch - 1.0), pos2(x + w, y + ch - 1.0), fg));
        }
        if cell.flags.contains(Flags::STRIKEOUT) {
            lines.push((pos2(x, y + ch * 0.5), pos2(x + w, y + ch * 0.5), fg));
        }
        if p.url.is_some_and(|(s, e)| point >= s && point <= e) {
            lines.push((pos2(x, y + ch - 1.0), pos2(x + w, y + ch - 1.0), fg));
        }

        if hidden || c == ' ' || c == '\t' || c == '\0' {
            flush(&mut cur, &mut runs);
            continue;
        }
        let bold = cell.flags.contains(Flags::BOLD);
        let italic = cell.flags.contains(Flags::ITALIC);
        let zerowidth = cell.zerowidth();
        if c.is_ascii() && !wide && zerowidth.is_none() {
            let extend = matches!(&cur, Some(r) if r.color == fg && r.bold == bold && r.italic == italic)
                && last_line == vline
                && next_col == col;
            if extend {
                cur.as_mut().unwrap().text.push(c);
            } else {
                flush(&mut cur, &mut runs);
                cur = Some(TextRun { x, y, text: c.to_string(), color: fg, bold, italic });
            }
            last_line = vline;
            next_col = col + 1;
        } else {
            flush(&mut cur, &mut runs);
            if !is_braille(c) {
                glyphs.check(painter.ctx(), p.font, c);
            }
            let mut text = c.to_string();
            if let Some(zw) = zerowidth {
                text.extend(zw.iter());
            }
            runs.push(TextRun { x, y, text, color: fg, bold, italic });
            next_col = usize::MAX;
        }
    }
    flush(&mut cur, &mut runs);

    for (r, c) in bg_rects {
        painter.rect_filled(r, 0.0, c);
    }

    for run in &runs {
        draw_text(painter, run, p);
    }
    for (a, b, c) in lines {
        painter.line_segment([a, b], Stroke::new(1.0_f32, c));
    }

    if let Some((rect, c, bg)) = cursor_cell {
        let ccolor = pal.resolve_index(ov, NamedColor::Cursor as usize);
        let shape = if p.focused { cursor.shape } else { CursorShape::HollowBlock };
        if p.cursor_on || !p.focused {
            match shape {
                CursorShape::Block => {
                    painter.rect_filled(rect, 0.0, ccolor);
                    if c != ' ' && c != '\0' {
                        let inv = if bg == default_bg { pal.resolve_index(ov, NamedColor::Background as usize) } else { bg };
                        draw_text(painter, &TextRun { x: rect.min.x, y: rect.min.y, text: c.to_string(), color: inv, bold: false, italic: false }, p);
                    }
                }
                CursorShape::Underline => {
                    painter.rect_filled(Rect::from_min_max(pos2(rect.min.x, rect.max.y - 2.0), rect.max), 0.0, ccolor);
                }
                CursorShape::Beam => {
                    painter.rect_filled(Rect::from_min_max(rect.min, pos2(rect.min.x + 2.0, rect.max.y)), 0.0, ccolor);
                }
                CursorShape::HollowBlock => {
                    painter.rect_stroke(rect.shrink(0.5), 0.0, Stroke::new(1.0_f32, ccolor));
                }
                CursorShape::Hidden => {}
            }
        }
    }
}

fn is_braille(c: char) -> bool {
    ('\u{2800}'..='\u{28ff}').contains(&c)
}

/// Dots of a braille pattern as column and row in the cell.
fn braille_dots(c: char) -> impl Iterator<Item = (u8, u8)> {
    const BITS: [(u32, u8, u8); 8] =
        [(0x01, 0, 0), (0x02, 0, 1), (0x04, 0, 2), (0x08, 1, 0), (0x10, 1, 1), (0x20, 1, 2), (0x40, 0, 3), (0x80, 1, 3)];
    BITS.into_iter().filter(move |(bit, ..)| c as u32 & bit != 0).map(|(_, col, row)| (col, row))
}

/// Braille is drawn on the cell grid, so graphs have no gaps and need no font.
fn draw_braille(painter: &Painter, run: &TextRun, c: char, p: &RenderParams) {
    let ppp = painter.ctx().pixels_per_point();
    let d = snap((p.cell_w / 4.0).min(p.cell_h / 8.0), ppp).max(1.0 / ppp);
    for (col, row) in braille_dots(c) {
        let x = run.x + p.cell_w * (col as f32 + 0.5) / 2.0 - d / 2.0;
        let y = run.y + p.cell_h * (row as f32 + 0.5) / 4.0 - d / 2.0;
        painter.rect_filled(Rect::from_min_size(pos2(snap(x, ppp), snap(y, ppp)), vec2(d, d)), 0.0, run.color);
    }
}

fn draw_text(painter: &Painter, run: &TextRun, p: &RenderParams) {
    if let Some(c) = run.text.chars().next().filter(|c| is_braille(*c)) {
        return draw_braille(painter, run, c, p);
    }
    let font = p.font;
    let pos = pos2(run.x, run.y);
    if run.italic {
        let galley = painter.layout_job(italic_job(&run.text, font, run.color));
        painter.galley(pos, galley.clone(), run.color);
        if run.bold {
            painter.galley(pos + vec2(0.6, 0.0), galley, run.color);
        }
        return;
    }
    painter.text(pos, Align2::LEFT_TOP, &run.text, font.clone(), run.color);
    if run.bold {
        painter.text(pos + vec2(0.6, 0.0), Align2::LEFT_TOP, &run.text, font.clone(), run.color);
    }
}

fn italic_job(text: &str, font: &FontId, color: Color32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.append(text, 0.0, egui::TextFormat { font_id: font.clone(), color, italics: true, ..Default::default() });
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn braille_dot_positions() {
        assert_eq!(braille_dots('\u{2800}').count(), 0);
        assert_eq!(braille_dots('\u{28ff}').count(), 8);
        assert_eq!(braille_dots('⡀').collect::<Vec<_>>(), [(0, 3)]);
        assert_eq!(braille_dots('⠚').collect::<Vec<_>>(), [(0, 1), (1, 0), (1, 1)]);
    }

    #[test]
    fn runs_stay_on_grid() {
        let path = "user@workstation:/home/user/projects/examples/terminal-emulator/rendering/grid-alignment/a-rather-long-directory-na";
        let n = path.chars().count();
        for ppp in [1.0_f32, 1.25, 1.5, 1.75, 2.0] {
            let ctx = egui::Context::default();
            ctx.set_pixels_per_point(ppp);
            let _ = ctx.run(egui::RawInput::default(), |_| {});
            let _ = ctx.run(egui::RawInput::default(), |_| {});
            ctx.fonts(|f| {
                for size in [10.0_f32, 11.0, 13.0, 13.33, 14.0, 14.67, 16.0, 18.5] {
                    let font = FontId::monospace(size);
                    let (cw, _) = cell_metrics(f, &font, ppp, 1.0);
                    let g = f.layout_no_wrap(path.to_string(), font, Color32::WHITE);
                    let last = g.rows[0].glyphs[n - 1].pos.x;
                    let want = (n - 1) as f32 * cw;
                    assert!((last - want).abs() < 0.01, "ppp={ppp} size={size}: glyph at {last}, grid at {want}");
                }
            });
        }
    }
}
