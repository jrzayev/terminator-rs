use egui::{pos2, vec2, Color32, Painter, Pos2, Rect, Shape, Stroke};

pub const RED: Color32 = Color32::from_rgb(0xc8, 0x00, 0x03);
pub const BLUE: Color32 = Color32::from_rgb(0x00, 0x76, 0xc9);
pub const GREY: Color32 = Color32::from_rgb(0xc0, 0xbe, 0xbf);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GroupIcon {
    BroadcastAll,
    BroadcastGroup,
    BroadcastOff,
    ReceiveOn,
    ReceiveOff,
}

/// Draw on a 16x16 pixel grid placed at `origin`.
struct Grid {
    o: Pos2,
    u: f32,
}

impl Grid {
    fn rect(&self, p: &Painter, x0: f32, y0: f32, x1: f32, y1: f32, c: Color32) {
        p.rect_filled(Rect::from_min_max(pos2(self.o.x + x0 * self.u, self.o.y + y0 * self.u), pos2(self.o.x + x1 * self.u, self.o.y + y1 * self.u)), 0.0, c);
    }

    fn pt(&self, x: f32, y: f32) -> Pos2 {
        pos2(self.o.x + x * self.u, self.o.y + y * self.u)
    }
}

fn grid(rect: Rect) -> Grid {
    let u = (rect.width().min(rect.height()) / 16.0).max(0.5);
    let o = rect.center() - vec2(8.0 * u, 8.0 * u);
    Grid { o, u }
}

/// The titlebar group/broadcast indicator.
pub fn group_icon(p: &Painter, rect: Rect, kind: GroupIcon) {
    let (a, b, c) = match kind {
        GroupIcon::BroadcastAll => (RED, BLUE, BLUE),
        GroupIcon::BroadcastGroup => (RED, BLUE, GREY),
        GroupIcon::BroadcastOff => (RED, GREY, GREY),
        GroupIcon::ReceiveOn => (BLUE, GREY, GREY),
        GroupIcon::ReceiveOff => (GREY, GREY, GREY),
    };
    let g = grid(rect);
    g.rect(p, 3.0, 2.0, 16.0, 9.0, Color32::BLACK);
    g.rect(p, 3.0, 8.0, 10.0, 15.0, Color32::BLACK);
    g.rect(p, 4.0, 3.0, 9.0, 8.0, a);
    g.rect(p, 10.0, 3.0, 15.0, 8.0, b);
    g.rect(p, 4.0, 9.0, 9.0, 14.0, c);
    g.rect(p, 11.0, 11.0, 16.0, 12.0, Color32::BLACK);
    g.rect(p, 12.0, 12.0, 15.0, 13.0, Color32::BLACK);
    g.rect(p, 13.0, 13.0, 14.0, 14.0, Color32::BLACK);
}

pub fn split_horiz(p: &Painter, rect: Rect, c: Color32) {
    let g = grid(rect);
    g.rect(p, 2.0, 1.0, 16.0, 7.0, c);
    g.rect(p, 2.0, 9.0, 16.0, 15.0, c);
}

pub fn split_vert(p: &Painter, rect: Rect, c: Color32) {
    let g = grid(rect);
    g.rect(p, 2.0, 1.0, 8.0, 16.0, c);
    g.rect(p, 10.0, 1.0, 16.0, 16.0, c);
}

pub fn bell(p: &Painter, rect: Rect) {
    let g = grid(rect);
    let outline = Color32::from_rgb(0x34, 0x65, 0xa4);
    let fill = Color32::from_rgb(0xee, 0xee, 0xec);
    let body = vec![
        g.pt(8.0, 0.5),
        g.pt(11.5, 2.0),
        g.pt(12.5, 5.0),
        g.pt(12.8, 9.0),
        g.pt(14.5, 11.5),
        g.pt(1.5, 11.5),
        g.pt(3.2, 9.0),
        g.pt(3.5, 5.0),
        g.pt(4.5, 2.0),
    ];
    p.add(Shape::convex_polygon(body, fill, Stroke::new(g.u, outline)));
    p.circle(g.pt(8.0, 13.5), 1.8 * g.u, fill, Stroke::new(g.u, outline));
}

/// GTK "window-close-symbolic" cross.
pub fn close(p: &Painter, rect: Rect, c: Color32) {
    let g = grid(rect);
    let s = Stroke::new(1.6 * g.u, c);
    p.line_segment([g.pt(4.5, 4.5), g.pt(11.5, 11.5)], s);
    p.line_segment([g.pt(11.5, 4.5), g.pt(4.5, 11.5)], s);
}

/// GTK dialog-warning icon.
pub fn warning(p: &Painter, rect: Rect) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) / 2.0;
    let tri = vec![pos2(c.x, c.y - r * 0.9), pos2(c.x + r, c.y + r * 0.8), pos2(c.x - r, c.y + r * 0.8)];
    p.add(Shape::convex_polygon(tri, Color32::from_rgb(0xf5, 0x79, 0x00), Stroke::NONE));
    p.rect_filled(Rect::from_center_size(pos2(c.x, c.y - r * 0.05), vec2(r * 0.16, r * 0.8)), 1.0, Color32::WHITE);
    p.circle_filled(pos2(c.x, c.y + r * 0.55), r * 0.1, Color32::WHITE);
}
