//! The deck: every project a stack of boxes, each box so much memory, the boxes of one container
//! joined. [`plan`] says what lies where; [`paint`] draws it.

use std::time::{Duration, Instant};

use gpui_kit::{
    App, BorderStyle, Bounds, Corners, Edges, Font, FontWeight, Hsla, Pixels, SharedString, TextAlign, TextRun, Window,
    fill, font, pattern_slash, point, px, quad, size,
};

use crate::{
    motion,
    podman::State,
    theme::{self, Palette, mix},
};

pub const ROWS: usize = 5;
pub const HIGH: f32 = 25.;
/// The air between the boxes of two containers, and between two stacks.
const GAP: f32 = 3.;
const BETWEEN: f32 = 26.;
const RIB: f32 = 6.;
const MB: u64 = 1 << 20;

/// What the deck has to know of a project: does it run, and how much each container takes.
pub struct Pile {
    pub live: bool,
    pub bytes: Vec<u64>,
    /// The width of the words over it and under it: a stack is never narrower.
    pub words: f32,
}

#[derive(Debug, PartialEq)]
pub struct Stack {
    /// Its place among the piles.
    pub of: usize,
    pub x: f32,
    /// The room it takes, and the part of it that boxes cover.
    pub room: f32,
    pub wide: f32,
    /// The container of each box: up the first column, then up the next.
    pub cells: Vec<usize>,
}

#[derive(Debug, PartialEq)]
pub struct Plan {
    /// One box, in MB.
    pub unit: u32,
    pub wide: f32,
    /// All of them. Those there is no room for lie beyond the right edge, and the deck slides to them.
    pub stacks: Vec<Stack>,
}

/// How far the deck slides at most.
pub fn end(stacks: &[(f32, f32)], width: f32) -> f32 {
    stacks.iter().map(|(x, w)| x + w).fold(0., f32::max).max(width) - width
}

/// Slid as little as possible, so that one at `x` and so wide is seen whole; one wider than the
/// deck from its beginning.
pub fn reveal(at: f32, width: f32, (x, wide): (f32, f32)) -> f32 {
    at.max(x + wide - width).min(x)
}

/// How many are not seen whole on the left, how many on the right, and where to slide for those.
pub fn hidden(stacks: &[(f32, f32)], at: f32, width: f32) -> (usize, usize, f32) {
    let before = stacks.iter().filter(|(x, _)| *x < at - 1.).count();
    let after: Vec<_> = stacks.iter().filter(|(x, w)| x + w > at + width + 1. && *x >= at + 1.).collect();
    (before, after.len(), after.first().map_or(at, |(x, _)| *x))
}

pub fn boxes(bytes: u64, unit: u32) -> usize {
    ((bytes as f64 / (u64::from(unit) * MB) as f64).round() as usize).max(1)
}

/// The largest boxes with which all that runs fits into `width`; the stopped projects come after
/// it. `unit`: one box in MB, or 0 to find it.
pub fn plan(piles: &[Pile], width: f32, unit: u32) -> Plan {
    let units: Vec<u32> = if unit > 0 { vec![unit] } else { vec![32, 64, 128, 256, 512, 1024] };
    let mut plan = Plan { unit: units[0], wide: 36., stacks: Vec::new() };
    'find: for u in units {
        for wide in [36., 30., 24.] {
            plan = lay(piles, u, wide);
            if plan.stacks.iter().filter(|s| piles[s.of].live).all(|s| s.x + s.room <= width) {
                break 'find;
            }
        }
    }
    plan
}

fn lay(piles: &[Pile], unit: u32, wide: f32) -> Plan {
    let mut x = 0.;
    let mut stacks = Vec::new();
    for live in [true, false] {
        for (of, p) in piles.iter().enumerate().filter(|(_, p)| p.live == live && !p.bytes.is_empty()) {
            let cells: Vec<usize> =
                p.bytes.iter().enumerate().flat_map(|(i, b)| std::iter::repeat_n(i, boxes(*b, unit))).collect();
            let covered = cells.len().div_ceil(ROWS) as f32 * wide;
            let room = covered.max(p.words);
            stacks.push(Stack { of, x, room, wide: covered, cells });
            x += room + BETWEEN;
        }
    }
    Plan { unit, wide, stacks }
}

impl Stack {
    fn at(&self, col: usize, row: usize) -> Option<usize> {
        (row < ROWS).then(|| self.cells.get(col * ROWS + row).copied()).flatten()
    }

    /// The container of the box at a place counted from the stack's lower left corner.
    pub fn hit(&self, x: f32, up: f32, wide: f32) -> Option<usize> {
        if x < 0. || up < 0. {
            return None;
        }
        self.at((x / wide) as usize, (up / HIGH) as usize)
    }

    /// Where a container's name goes: the longest run of its boxes along a row, the upper one of
    /// two alike. The first column of the run, its row, and how many boxes long it is.
    fn sign(&self, who: usize) -> Option<(usize, usize, usize)> {
        let mut best: Option<(usize, usize, usize)> = None;
        for row in (0..ROWS).rev() {
            let cols: Vec<usize> =
                (0..self.cells.len().div_ceil(ROWS)).filter(|c| self.at(*c, row) == Some(who)).collect();
            if let Some(first) = cols.first()
                && best.is_none_or(|b| cols.len() > b.2)
            {
                best = Some((*first, row, cols.len()));
            }
        }
        best
    }
}

/// How a container is drawn.
#[derive(Clone)]
pub struct Look {
    pub name: SharedString,
    pub state: State,
    /// Its memory is known: a container that has only just started has none yet.
    pub measured: bool,
    pub lit: bool,
    /// When each of its boxes was set down.
    pub down: Vec<Instant>,
}

pub fn set_down(n: usize, now: Instant) -> impl Iterator<Item = Instant> {
    (0..n).map(move |i| now + motion::TRAIL.mul_f32(i as f32 / n.max(1) as f32))
}

/// Draws a stack with its lower left corner at the lower left of `room`. Says whether a box is
/// still coming down.
#[allow(clippy::too_many_arguments)]
pub fn paint(
    stack: &Stack,
    looks: &[Look],
    colour: Hsla,
    p: &Palette,
    wide: f32,
    room: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    let s = theme::scale();
    let (w, h, half) = (wide * s, HIGH * s, GAP / 2.);
    let now = Instant::now();
    let still = cx.reduce_motion();
    let mut moving = false;
    let mut nth = vec![0usize; looks.len()];
    for (i, &who) in stack.cells.iter().enumerate() {
        let (col, row) = (i / ROWS, i % ROWS);
        let look = &looks[who];
        let n = nth[who];
        nth[who] += 1;
        let same = |c: Option<usize>, r: Option<usize>| c.zip(r).is_some_and(|(c, r)| stack.at(c, r) == Some(who));
        let edge = |joined: bool| if joined { 0. } else { half };
        let l = edge(same(col.checked_sub(1), Some(row)));
        let r = edge(same(Some(col + 1), Some(row)));
        let b = edge(same(Some(col), row.checked_sub(1)));
        let t = edge(same(Some(col), Some(row + 1)));

        let mut shown = 1.;
        if !still && let Some(at) = look.down.get(n) {
            let gone = now.checked_duration_since(*at).unwrap_or(Duration::ZERO);
            let v = (gone.as_secs_f32() / motion::LAND.as_secs_f32()).min(1.);
            shown = motion::ease_out(v);
            moving |= v < 1.;
        }
        let x = room.left() + px(col as f32 * w + l);
        let y = room.bottom() - px((row + 1) as f32 * h - t + motion::FALL * (1. - shown));
        let at = Bounds::new(point(x, y), size(px(w - l - r), px(h - t - b)));
        let round = |a: f32, b: f32| if a > 0. && b > 0. { px(3.) } else { px(0.) };
        let corners = Corners {
            top_left: round(l, t),
            top_right: round(r, t),
            bottom_right: round(r, b),
            bottom_left: round(l, b),
        };
        let line = |e: f32| if e > 0. { px(1.) } else { px(0.) };
        let edges = Edges { top: line(t), right: line(r), bottom: line(b), left: line(l) };
        let up = matches!(look.state, State::Running | State::Paused);
        if look.state == State::Stopped {
            window.paint_quad(quad(at, corners, p.panel, edges, p.ghost, BorderStyle::Solid));
            continue;
        }
        if !up || !look.measured {
            // On its way: striped until it stands.
            let stripes = pattern_slash(colour.opacity(shown), 3. * s, 3. * s);
            window.paint_quad(quad(at, corners, stripes, edges, colour.opacity(shown), BorderStyle::Solid));
            continue;
        }
        let mut c = if look.lit { mix(colour, gpui_kit::white(), 0.80) } else { colour };
        if look.state == State::Paused {
            c = mix(c, p.ground, 0.55);
        }
        window.paint_quad(quad(at, corners, c.opacity(shown), px(0.), c, BorderStyle::Solid));
        let dark = gpui_kit::black();
        let rib = RIB * s;
        let mut rx = col as f32 * w + rib;
        while rx < (col + 1) as f32 * w - r - 1.5 {
            if rx > col as f32 * w + l + 1.5 {
                let at = Bounds::new(point(room.left() + px(rx), y + px(1.)), size(px(1.), at.size.height - px(2.)));
                window.paint_quad(fill(at, dark.opacity(0.13 * shown)));
            }
            rx += rib;
        }
        // Light on the upper edge and shade under it: one box stands on another.
        let inset = |e: f32| if e > 0. { px(2.) } else { px(0.) };
        let across = |y: Pixels| Bounds::new(point(x + inset(l), y), size(at.size.width - inset(l) - inset(r), px(1.)));
        window.paint_quad(fill(across(at.bottom() - px(1.)), dark.opacity(0.24 * shown)));
        window.paint_quad(fill(across(at.top()), gpui_kit::white().opacity(0.16 * shown)));
    }

    for (who, look) in looks.iter().enumerate() {
        let Some((col, row, long)) = stack.sign(who) else { continue };
        let up = look.state == State::Running && look.measured;
        if !up && look.state != State::Stopped {
            continue;
        }
        let run = TextRun {
            len: look.name.len(),
            font: Font { weight: FontWeight::SEMIBOLD, ..font(theme::TEXT) },
            color: if up { gpui_kit::white() } else { p.soft },
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = window.text_system().shape_line(look.name.clone(), theme::u(12.), &[run], None);
        if line.width() + px(14.) > px(long as f32 * w) {
            continue;
        }
        let at = point(room.left() + px(col as f32 * w + 8.), room.bottom() - px((row + 1) as f32 * h - 4. * s));
        let tall = px(17. * s);
        if up {
            // The ribs stop where the name stands, as paint does on a real one.
            let c = if look.lit { mix(colour, gpui_kit::white(), 0.80) } else { colour };
            let on = Bounds::new(at - point(px(4.), px(0.)), size(line.width() + px(8.), tall));
            window.paint_quad(fill(on, c));
        }
        let _ = line.paint(at, tall, TextAlign::Left, None, window, cx);
    }

    let quay = Bounds::new(point(room.left(), room.bottom() + px(2.)), size(px(stack.wide * s), px(2.)));
    let live = looks.iter().any(|l| l.state != State::Stopped);
    window.paint_quad(fill(quay, if live { colour } else { p.ghost }).corner_radii(px(1.)));
    moving
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pile(live: bool, mb: &[u64]) -> Pile {
        Pile { live, bytes: mb.iter().map(|m| m * MB).collect(), words: 96. }
    }

    #[test]
    fn a_box_is_32_mb_while_there_is_room() {
        let p = plan(&[pile(true, &[684, 318, 212, 96, 14]), pile(false, &[0, 0])], 1200., 0);
        assert_eq!((p.unit, p.wide), (32, 36.));
        let printer = &p.stacks[0];
        assert_eq!(printer.cells.len(), 21 + 10 + 7 + 3 + 1);
        assert_eq!((printer.wide, printer.room), (9. * 36., 9. * 36.));
        assert_eq!(p.stacks[1].cells, [0, 1], "one box for what was never measured");
        assert_eq!(p.stacks[1].room, 96.);
    }

    #[test]
    fn boxes_grow_until_all_that_runs_fits() {
        let many: Vec<Pile> = (0..5).map(|_| pile(true, &[2000, 1000, 500])).chain([pile(false, &[100])]).collect();
        let p = plan(&many, 900., 0);
        assert!(p.unit > 32);
        assert!(p.stacks.iter().filter(|s| many[s.of].live).count() == 5, "{p:?}");
        let last = &p.stacks[4];
        assert!(last.x + last.room <= 900.);
        // The user's own size is kept, even when the deck then has to slide.
        let own = plan(&many, 900., 32);
        assert_eq!((own.unit, own.stacks.len()), (32, 6));
        assert!(own.stacks[4].x > 900.);
    }

    #[test]
    fn the_deck_slides_to_each_of_them_and_no_further() {
        let all = [(0., 300.), (320., 300.), (640., 300.), (960., 100.)];
        assert_eq!(end(&all, 500.), 560.);
        assert_eq!(end(&all[..1], 500.), 0.);
        assert_eq!(hidden(&all, 0., 500.), (0, 3, 320.));
        assert_eq!(hidden(&all, 320., 500.), (1, 2, 640.));
        assert_eq!(hidden(&all, 560., 500.), (2, 0, 560.));
        assert_eq!(reveal(0., 500., all[2]), 440.);
        assert_eq!(reveal(560., 500., all[1]), 320.);
        assert_eq!(reveal(440., 500., all[2]), 440., "it is there already");
        assert_eq!(reveal(0., 500., (100., 900.)), 100.);
        // However wide one is, each press goes on, and in the end nothing is left on the right.
        let wide = [(0., 200.), (220., 900.), (1140., 80.)];
        let (mut at, most) = (0f32, end(&wide, 500.));
        for _ in 0..3 {
            at = hidden(&wide, at, 500.).2.min(most);
        }
        assert_eq!((at, hidden(&wide, at, 500.).1), (most, 0));
    }

    #[test]
    fn running_projects_never_give_way_to_stopped_ones() {
        let p = plan(&[pile(false, &[1000]), pile(true, &[1000])], 260., 32);
        assert_eq!(p.stacks[0].of, 1);
    }

    #[test]
    fn a_press_finds_the_container() {
        let p = plan(&[pile(true, &[32 * 6, 32 * 2])], 900., 0);
        let s = &p.stacks[0];
        assert_eq!(s.hit(10., 10., p.wide), Some(0));
        assert_eq!(s.hit(40., 30., p.wide), Some(1), "the second box of the second column");
        assert_eq!(s.hit(40., 5. * HIGH - 1., p.wide), None, "above the stack");
        assert_eq!(s.hit(-1., 10., p.wide), None);
    }

    #[test]
    fn a_name_stands_on_the_longest_row_of_its_boxes() {
        let p = plan(&[pile(true, &[32 * 12, 32 * 3])], 900., 0);
        // Twelve boxes: two full columns and two more below, so three long on the two lowest rows.
        assert_eq!(p.stacks[0].sign(0), Some((0, 1, 3)));
        assert_eq!(p.stacks[0].sign(1), Some((2, 4, 1)));
    }

    #[test]
    fn nothing_at_all_is_no_trouble() {
        assert!(plan(&[], 900., 0).stacks.is_empty());
        assert!(plan(&[pile(true, &[])], 900., 0).stacks.is_empty());
        assert_eq!(plan(&[pile(true, &[64])], 0., 0).stacks.len(), 1);
    }
}
