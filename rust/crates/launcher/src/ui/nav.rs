//! D-pad and arrow-key focus for panels and dialogs. Widgets register themselves while drawing; a
//! direction then moves to the nearest one that way.

use super::widgets::ease_out_cubic;
use egui::{Context, Id, Rect, Vec2};
use std::time::Instant;

/// How long the focus ring takes from one widget to the next.
const GLIDE: f32 = 0.16;
/// Widgets further apart than this sideways are in different columns.
const COLUMN_GAP: f32 = 48.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    Up,
    Down,
    Left,
    Right,
}

#[derive(Debug, Clone, Copy)]
struct Item {
    id: Id,
    rect: Rect,
    /// Left/Right change the value instead of moving on.
    adjustable: bool,
}

/// The focus ring while it is on its way.
#[derive(Debug, Clone, Copy)]
struct Ring {
    id: Id,
    /// How far its corners still were from where they belong, when it set off.
    from: (Vec2, Vec2),
    since: Instant,
    drawn: Rect,
}

#[derive(Default)]
pub struct Nav {
    layer: u64,
    /// The layer whose widgets are being drawn right now. Only the active layer's ones take part.
    drawing_layer: u64,
    /// Where the focus was in the layer a dialog opened on top of.
    below: Option<(u64, Id)>,
    focused: Option<Id>,
    items: Vec<Item>,
    drawing: Vec<Item>,
    preferred: Option<Id>,
    confirm: bool,
    adjust: f32,
    /// Focus rings only show once a key or button was used, never for the mouse.
    visible: bool,
    scroll_to_focus: bool,
    ring: Option<Ring>,
}

impl Nav {
    /// Each panel or dialog is a layer. Changing layers starts over at the new one's first widget.
    pub fn begin(&mut self, layer: u64) {
        if layer != self.layer {
            let returning = self.below.filter(|(l, _)| *l == layer).map(|(_, id)| id);
            let below = if layer > self.layer { self.focused.map(|id| (self.layer, id)) } else { None };
            *self = Self { layer, below, focused: returning, visible: self.visible, ..Default::default() };
        }
        self.drawing_layer = layer;
        self.drawing.clear();
        self.preferred = None;
    }

    /// Widgets drawn from here on belong to `layer`.
    pub fn enter(&mut self, layer: u64) {
        self.drawing_layer = layer;
    }

    pub fn end(&mut self) {
        self.items = std::mem::take(&mut self.drawing);
        self.confirm = false;
        self.adjust = 0.0;
        self.scroll_to_focus = false;
        if !self.items.iter().any(|i| Some(i.id) == self.focused) {
            self.focused = self.preferred.or(self.items.first().map(|i| i.id));
        }
    }

    /// Registers a widget. True while it has the focus.
    pub fn item(&mut self, ui: &egui::Ui, id: Id, rect: Rect, adjustable: bool) -> bool {
        if self.drawing_layer != self.layer {
            return false;
        }
        self.drawing.push(Item { id, rect, adjustable });
        let focused = self.focused == Some(id);
        if focused && self.scroll_to_focus {
            ui.scroll_to_rect(rect.expand(24.0), None);
        }
        focused
    }

    /// Start here when the layer opens.
    pub fn prefer(&mut self, id: Id) {
        self.preferred = Some(id);
    }

    pub fn focus(&mut self, id: Id) {
        self.focused = Some(id);
    }

    pub fn is_focused(&self, id: Id) -> bool {
        self.focused == Some(id)
    }

    /// Whether Left and Right change the focused widget's value.
    pub fn on_adjustable(&self) -> bool {
        self.items.iter().any(|i| Some(i.id) == self.focused && i.adjustable)
    }

    /// Where to draw the ring of the focused widget: it glides over from the one before.
    pub fn ring(&mut self, ctx: &Context, id: Id, rect: Rect) -> Rect {
        let mut ring = match self.ring {
            Some(ring) if ring.id == id => ring,
            old => {
                let from = old.map_or((Vec2::ZERO, Vec2::ZERO), |old| (old.drawn.min - rect.min, old.drawn.max - rect.max));
                Ring { id, from, since: Instant::now(), drawn: rect }
            }
        };
        let left = 1.0 - ease_out_cubic(ring.since.elapsed().as_secs_f32() / GLIDE);
        if left > 0.0 {
            ctx.request_repaint();
        }
        ring.drawn = Rect::from_min_max(rect.min + ring.from.0 * left, rect.max + ring.from.1 * left);
        self.ring = Some(ring);
        ring.drawn
    }

    pub fn shows_focus(&self, id: Id) -> bool {
        self.visible && self.focused == Some(id)
    }

    /// Whether Confirm was pressed on this widget since the last frame.
    pub fn confirmed(&self, id: Id) -> bool {
        self.confirm && self.focused == Some(id)
    }

    /// Steps to change an adjustable widget by, negative for left.
    pub fn adjustment(&self, id: Id) -> f32 {
        if self.focused == Some(id) { self.adjust } else { 0.0 }
    }

    pub fn confirm(&mut self) {
        self.visible = true;
        self.confirm = true;
    }

    /// Shows where the focus is, from the first key or button press on.
    pub fn keys_used(&mut self) {
        self.visible = true;
    }

    /// Hides the ring again when the mouse takes over.
    pub fn mouse_used(&mut self) {
        self.visible = false;
        self.ring = None;
    }

    /// True if the focus moved or a value changed.
    pub fn go(&mut self, dir: Dir) -> bool {
        self.visible = true;
        self.scroll_to_focus = true;
        let Some(current) = self.items.iter().find(|i| Some(i.id) == self.focused).copied() else {
            self.focused = self.items.first().map(|i| i.id);
            return self.focused.is_some();
        };
        if current.adjustable && matches!(dir, Dir::Left | Dir::Right) {
            self.adjust += if dir == Dir::Left { -1.0 } else { 1.0 };
            return true;
        }
        let next = self
            .items
            .iter()
            .filter(|i| i.id != current.id)
            .filter_map(|i| Some((distance(current.rect, i.rect, dir)?, i.id)))
            .min_by(|a, b| a.0.total_cmp(&b.0));
        match next {
            Some((_, id)) => {
                self.focused = Some(id);
                true
            }
            None => false,
        }
    }
}

/// How far `to` is from `from` in that direction, sideways offset weighing more. `None` if it isn't there.
fn distance(from: Rect, to: Rect, dir: Dir) -> Option<f32> {
    let delta: Vec2 = to.center() - from.center();
    let gap = |a: egui::Rangef, b: egui::Rangef| (b.min - a.max).max(a.min - b.max).max(0.0);
    let (ahead, edge_gap, sideways, sideways_centre) = match dir {
        Dir::Up => (-delta.y, from.top() - to.bottom(), gap(from.x_range(), to.x_range()), delta.x.abs()),
        Dir::Down => (delta.y, to.top() - from.bottom(), gap(from.x_range(), to.x_range()), delta.x.abs()),
        Dir::Left => (-delta.x, from.left() - to.right(), gap(from.y_range(), to.y_range()), delta.y.abs()),
        Dir::Right => (delta.x, to.left() - from.right(), gap(from.y_range(), to.y_range()), delta.y.abs()),
    };
    // Widgets of one row differ by a pixel or two in height; that doesn't make one "below" the other.
    if ahead < 1.0 || edge_gap < -4.0 {
        return None;
    }
    // Up and Down stay in their column: at the end of a page they don't jump over to the list beside it.
    if matches!(dir, Dir::Up | Dir::Down) && sideways > COLUMN_GAP {
        return None;
    }
    Some(edge_gap.max(0.0) + sideways * 4.0 + sideways_centre * 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2};

    fn nav(rects: &[(f32, f32, f32, f32)]) -> Nav {
        let items = rects
            .iter()
            .enumerate()
            .map(|(i, &(x, y, w, h))| Item {
                id: Id::new(i),
                rect: Rect::from_min_size(pos2(x, y), vec2(w, h)),
                adjustable: false,
            })
            .collect();
        Nav { items, focused: Some(Id::new(0)), visible: true, ..Default::default() }
    }

    #[test]
    fn moves_to_the_nearest_widget_that_way() {
        // Tabs on the left; a wide row, two buttons side by side, and a button below on the right.
        let mut n = nav(&[(0., 0., 100., 30.), (0., 40., 100., 30.), (120., 0., 300., 30.), (120., 40., 100., 30.), (240., 42., 100., 30.)]);
        let mut walk = |dir| {
            let moved = n.go(dir);
            (moved, (0..5).find(|&i| n.focused == Some(Id::new(i))).unwrap())
        };
        assert_eq!(walk(Dir::Up), (false, 0));
        assert_eq!(walk(Dir::Right), (true, 2));
        assert_eq!(walk(Dir::Down), (true, 4));
        assert_eq!(walk(Dir::Left), (true, 3));
        assert_eq!(walk(Dir::Down), (false, 3), "a neighbour two pixels lower is not below");
        assert_eq!(walk(Dir::Left), (true, 1));
        assert_eq!(walk(Dir::Up), (true, 0));
    }

    #[test]
    fn up_and_down_stay_in_their_column() {
        // A list on the left, and one row of its page further right, level with the second entry.
        let mut n = nav(&[(200., 40., 300., 30.), (0., 0., 100., 30.), (0., 40., 100., 30.), (0., 80., 100., 30.)]);
        assert!(!n.go(Dir::Up) && !n.go(Dir::Down) && n.is_focused(Id::new(0)));
        assert!(n.go(Dir::Left) && n.is_focused(Id::new(2)));
    }

    #[test]
    fn sliders_keep_left_and_right() {
        let mut n = nav(&[(0., 0., 10., 10.), (20., 0., 10., 10.)]);
        n.items[0].adjustable = true;
        assert!(n.go(Dir::Right) && n.on_adjustable());
        assert!(n.is_focused(Id::new(0)));
        assert_eq!(n.adjustment(Id::new(0)), 1.0);
        assert_eq!(n.adjustment(Id::new(1)), 0.0);
    }
}
