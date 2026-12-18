use egui::{pos2, Rect};

use crate::config::Orientation;
use crate::terminal::TermId;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    Up,
    Down,
    Left,
    Right,
}

#[derive(Debug, Clone)]
pub enum Node {
    Leaf(TermId),
    Split {
        orient: Orientation,
        ratio: f32,
        first: Box<Node>,
        second: Box<Node>,
    },
}

#[derive(Debug, Clone)]
pub struct HandleInfo {
    pub path: Vec<bool>,
    pub orient: Orientation,
    pub handle: Rect,
    pub area: Rect,
}

impl Node {
    pub fn contains(&self, id: TermId) -> bool {
        match self {
            Node::Leaf(l) => *l == id,
            Node::Split { first, second, .. } => first.contains(id) || second.contains(id),
        }
    }

    pub fn leaves(&self) -> Vec<TermId> {
        let mut out = Vec::new();
        self.collect(&mut out);
        out
    }

    fn collect(&self, out: &mut Vec<TermId>) {
        match self {
            Node::Leaf(l) => out.push(*l),
            Node::Split { first, second, .. } => {
                first.collect(out);
                second.collect(out);
            }
        }
    }

    pub fn first_leaf(&self) -> TermId {
        match self {
            Node::Leaf(l) => *l,
            Node::Split { first, .. } => first.first_leaf(),
        }
    }

    pub fn last_leaf(&self) -> TermId {
        match self {
            Node::Leaf(l) => *l,
            Node::Split { second, .. } => second.last_leaf(),
        }
    }

    /// Leaf nearest to `id` in the subtree that takes its space when it is removed.
    pub fn sibling_leaf(&self, id: TermId) -> Option<TermId> {
        let Node::Split { first, second, .. } = self else { return None };
        if matches!(**first, Node::Leaf(l) if l == id) {
            return Some(second.first_leaf());
        }
        if matches!(**second, Node::Leaf(l) if l == id) {
            return Some(first.last_leaf());
        }
        first.sibling_leaf(id).or_else(|| second.sibling_leaf(id))
    }

    /// Replace leaf `target` with a split holding target and `new_id`.
    pub fn split(&mut self, target: TermId, orient: Orientation, new_id: TermId, new_first: bool) -> bool {
        match self {
            Node::Leaf(l) if *l == target => {
                let (a, b) = if new_first { (new_id, target) } else { (target, new_id) };
                *self = Node::Split {
                    orient,
                    ratio: 0.5,
                    first: Box::new(Node::Leaf(a)),
                    second: Box::new(Node::Leaf(b)),
                };
                true
            }
            Node::Leaf(_) => false,
            Node::Split { first, second, .. } => {
                first.split(target, orient, new_id, new_first) || second.split(target, orient, new_id, new_first)
            }
        }
    }

    pub fn replace(&mut self, old: TermId, new: TermId) -> bool {
        match self {
            Node::Leaf(l) if *l == old => {
                *l = new;
                true
            }
            Node::Leaf(_) => false,
            Node::Split { first, second, .. } => first.replace(old, new) || second.replace(old, new),
        }
    }

    /// Remove a leaf; returns None when the tree becomes empty.
    pub fn remove(self, target: TermId) -> Option<Node> {
        match self {
            Node::Leaf(l) => (l != target).then_some(Node::Leaf(l)),
            Node::Split { orient, ratio, first, second } => match (first.remove(target), second.remove(target)) {
                (Some(f), Some(s)) => Some(Node::Split { orient, ratio, first: Box::new(f), second: Box::new(s) }),
                (Some(f), None) => Some(f),
                (None, Some(s)) => Some(s),
                (None, None) => None,
            },
        }
    }

    fn path_to(&self, id: TermId, path: &mut Vec<bool>) -> bool {
        match self {
            Node::Leaf(l) => *l == id,
            Node::Split { first, second, .. } => {
                path.push(false);
                if first.path_to(id, path) {
                    return true;
                }
                path.pop();
                path.push(true);
                if second.path_to(id, path) {
                    return true;
                }
                path.pop();
                false
            }
        }
    }

    pub fn get_mut(&mut self, path: &[bool]) -> Option<&mut Node> {
        let mut node = self;
        for &p in path {
            match node {
                Node::Split { first, second, .. } => node = if p { second } else { first },
                Node::Leaf(_) => return None,
            }
        }
        Some(node)
    }

    /// Move the nearest matching divider of `id` in `dir`.
    pub fn resize(&mut self, id: TermId, dir: Dir, delta: f32) -> bool {
        let mut path = Vec::new();
        if !self.path_to(id, &mut path) {
            return false;
        }
        let want = match dir {
            Dir::Up | Dir::Down => Orientation::Horizontal,
            Dir::Left | Dir::Right => Orientation::Vertical,
        };
        let sign = match dir {
            Dir::Up | Dir::Left => -1.0,
            Dir::Down | Dir::Right => 1.0,
        };
        for depth in (0..path.len()).rev() {
            if let Some(Node::Split { orient, ratio, .. }) = self.get_mut(&path[..depth]) {
                if *orient == want {
                    *ratio = (*ratio + sign * delta).clamp(0.05, 0.95);
                    return true;
                }
            }
        }
        false
    }

    pub fn rotate(&mut self, clockwise: bool) {
        if let Node::Split { orient, ratio, first, second } = self {
            let swap = match (*orient, clockwise) {
                (Orientation::Vertical, true) | (Orientation::Horizontal, false) => false,
                (Orientation::Horizontal, true) | (Orientation::Vertical, false) => true,
            };
            *orient = match orient {
                Orientation::Vertical => Orientation::Horizontal,
                Orientation::Horizontal => Orientation::Vertical,
            };
            if swap {
                std::mem::swap(first, second);
                *ratio = 1.0 - *ratio;
            }
            first.rotate(clockwise);
            second.rotate(clockwise);
        }
    }

    pub fn equalize(&mut self) {
        if let Node::Split { ratio, first, second, .. } = self {
            *ratio = 0.5;
            first.equalize();
            second.equalize();
        }
    }

    pub fn layout(&self, rect: Rect, handle: f32, leaves: &mut Vec<(TermId, Rect)>, handles: &mut Vec<HandleInfo>) {
        self.layout_inner(rect, handle, leaves, handles, &mut Vec::new());
    }

    fn layout_inner(
        &self,
        rect: Rect,
        handle: f32,
        leaves: &mut Vec<(TermId, Rect)>,
        handles: &mut Vec<HandleInfo>,
        path: &mut Vec<bool>,
    ) {
        match self {
            Node::Leaf(id) => leaves.push((*id, rect)),
            Node::Split { orient, ratio, first, second } => {
                let (a, h, b) = split_rect(rect, *orient, *ratio, handle);
                handles.push(HandleInfo { path: path.clone(), orient: *orient, handle: h, area: rect });
                path.push(false);
                first.layout_inner(a, handle, leaves, handles, path);
                path.pop();
                path.push(true);
                second.layout_inner(b, handle, leaves, handles, path);
                path.pop();
            }
        }
    }
}

pub fn split_rect(rect: Rect, orient: Orientation, ratio: f32, handle: f32) -> (Rect, Rect, Rect) {
    match orient {
        Orientation::Vertical => {
            let avail = (rect.width() - handle).max(0.0);
            let x1 = (rect.min.x + avail * ratio).round();
            let x2 = x1 + handle;
            (
                Rect::from_min_max(rect.min, pos2(x1, rect.max.y)),
                Rect::from_min_max(pos2(x1, rect.min.y), pos2(x2, rect.max.y)),
                Rect::from_min_max(pos2(x2, rect.min.y), rect.max),
            )
        }
        Orientation::Horizontal => {
            let avail = (rect.height() - handle).max(0.0);
            let y1 = (rect.min.y + avail * ratio).round();
            let y2 = y1 + handle;
            (
                Rect::from_min_max(rect.min, pos2(rect.max.x, y1)),
                Rect::from_min_max(pos2(rect.min.x, y1), pos2(rect.max.x, y2)),
                Rect::from_min_max(pos2(rect.min.x, y2), rect.max),
            )
        }
    }
}

/// Find the closest pane in a direction using pane geometry.
pub fn neighbor(rects: &[(TermId, Rect)], from: TermId, dir: Dir) -> Option<TermId> {
    let cur = rects.iter().find(|(id, _)| *id == from)?.1;
    let eps = 2.0;
    let mut best: Option<(f32, TermId)> = None;
    for (id, r) in rects {
        if *id == from {
            continue;
        }
        let (in_dir, gap, overlap) = match dir {
            Dir::Left => (r.max.x <= cur.min.x + eps, cur.min.x - r.max.x, overlap(r.min.y, r.max.y, cur.min.y, cur.max.y)),
            Dir::Right => (r.min.x >= cur.max.x - eps, r.min.x - cur.max.x, overlap(r.min.y, r.max.y, cur.min.y, cur.max.y)),
            Dir::Up => (r.max.y <= cur.min.y + eps, cur.min.y - r.max.y, overlap(r.min.x, r.max.x, cur.min.x, cur.max.x)),
            Dir::Down => (r.min.y >= cur.max.y - eps, r.min.y - cur.max.y, overlap(r.min.x, r.max.x, cur.min.x, cur.max.x)),
        };
        if !in_dir {
            continue;
        }
        let center = (r.center() - cur.center()).length();
        let score = gap.max(0.0) * 4.0 + if overlap > 0.0 { 0.0 } else { 10_000.0 } + center * 0.01;
        if best.is_none_or(|(s, _)| score < s) {
            best = Some((score, *id));
        }
    }
    best.map(|(_, id)| id)
}

fn overlap(a0: f32, a1: f32, b0: f32, b1: f32) -> f32 {
    (a1.min(b1) - a0.max(b0)).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Node {
        let mut n = Node::Leaf(1);
        n.split(1, Orientation::Vertical, 2, false);
        n.split(2, Orientation::Horizontal, 3, false);
        n
    }

    #[test]
    fn split_and_remove() {
        let n = sample();
        assert_eq!(n.leaves(), vec![1, 2, 3]);
        let n = n.remove(2).unwrap();
        assert_eq!(n.leaves(), vec![1, 3]);
        let n = n.remove(1).unwrap();
        assert!(matches!(n, Node::Leaf(3)));
        assert!(n.remove(3).is_none());
    }

    #[test]
    fn navigation() {
        let n = sample();
        let mut leaves = Vec::new();
        n.layout(Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 100.0)), 4.0, &mut leaves, &mut Vec::new());
        assert_eq!(neighbor(&leaves, 1, Dir::Right), Some(2));
        assert_eq!(neighbor(&leaves, 2, Dir::Down), Some(3));
        assert_eq!(neighbor(&leaves, 3, Dir::Left), Some(1));
        assert_eq!(neighbor(&leaves, 1, Dir::Left), None);
    }

    #[test]
    fn sibling_takes_focus() {
        let n = sample();
        assert_eq!(n.sibling_leaf(3), Some(2));
        assert_eq!(n.sibling_leaf(2), Some(3));
        assert_eq!(n.sibling_leaf(1), Some(2));
        assert_eq!(Node::Leaf(1).sibling_leaf(1), None);
        let mut m = Node::Leaf(1);
        m.split(1, Orientation::Vertical, 2, true);
        m.split(2, Orientation::Horizontal, 3, false);
        assert_eq!(m.sibling_leaf(1), Some(3));
    }

    #[test]
    fn resize_and_rotate() {
        let mut n = sample();
        assert!(n.resize(3, Dir::Up, 0.1));
        assert!(n.resize(1, Dir::Right, 0.1));
        n.rotate(true);
        assert_eq!(n.leaves().len(), 3);
    }
}
