//! How berth moves: durations, curves, and values on their way.
//!
//! From BoltTorrent 2.4.1 (`crates/bolttorrent_desktop/src/motion.rs`), Copyright 2026 Piwqust,
//! Apache-2.0. Changed for berth: only what it uses, and nothing takes longer than 0.2 s.
//!
//! The rules are its too: what is done by key or often does not move at all, live figures never
//! glide, leaving is quicker than arriving, and nothing ever waits for a movement to end.

use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui_kit::{App, Bounds, ElementId, Hsla, IntoElement, Pixels, Styled, Window, canvas, fill, point, px, size};

use crate::theme::Words as _;

const fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// Toggle switches and segmented controls.
pub const TOGGLE: Duration = ms(160);
/// Menus, popovers and tooltips coming in, and going.
pub const POP_IN: Duration = ms(140);
pub const POP_OUT: Duration = ms(100);
/// A dialog and its smoke.
pub const DIALOG_IN: Duration = ms(190);
pub const DIALOG_OUT: Duration = ms(130);
/// How far a dialog travels as it comes.
pub const RISE: f32 = 8.;

// ---- curves ---------------------------------------------------------------------------------------

/// CSS `cubic-bezier(x1, y1, x2, y2)` at `t` in 0..1.
pub fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, t: f32) -> f32 {
    if t <= 0. {
        return 0.;
    }
    if t >= 1. {
        return 1.;
    }
    let at = |s: f32, a: f32, b: f32| {
        let u = 1. - s;
        3. * u * u * s * a + 3. * u * s * s * b + s * s * s
    };
    let slope = |s: f32| {
        let u = 1. - s;
        3. * u * u * x1 + 6. * u * s * (x2 - x1) + 3. * s * s * (1. - x2)
    };
    // Newton first; bisection where the slope is flat.
    let mut s = t;
    let mut found = false;
    for _ in 0..8 {
        let err = at(s, x1, x2) - t;
        if err.abs() < 1e-5 {
            found = true;
            break;
        }
        let k = slope(s);
        if k.abs() < 1e-6 {
            break;
        }
        s = (s - err / k).clamp(0., 1.);
    }
    if !found {
        let (mut lo, mut hi) = (0f32, 1f32);
        for _ in 0..32 {
            let mid = (lo + hi) / 2.;
            if at(mid, x1, x2) < t {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        s = (lo + hi) / 2.;
    }
    at(s, y1, y2)
}

/// Things entering or leaving: `cubic-bezier(0.32, 0.72, 0, 1)`, a quick start that settles.
pub fn ease_out(t: f32) -> f32 {
    cubic_bezier(0.32, 0.72, 0., 1., t)
}

/// Things leaving: `cubic-bezier(0.4, 0, 0.6, 1)`, an even fade that neither cuts nor lingers.
pub fn ease_exit(t: f32) -> f32 {
    cubic_bezier(0.4, 0., 0.6, 1., t)
}

// ---- tweens ---------------------------------------------------------------------------------------

/// A value on its way from `from` to `to`, set off at `at`.
#[derive(Clone, Copy)]
struct Tween {
    from: f32,
    to: f32,
    at: Instant,
    dur: Duration,
    curve: fn(f32) -> f32,
}

impl Tween {
    fn rest(v: f32) -> Self {
        Tween { from: v, to: v, at: Instant::now(), dur: Duration::ZERO, curve: ease_out }
    }

    /// The value now, and whether it still moves.
    fn now(&self) -> (f32, bool) {
        if self.dur.is_zero() {
            return (self.to, false);
        }
        let t = (self.at.elapsed().as_secs_f32() / self.dur.as_secs_f32()).min(1.);
        (self.from + (self.to - self.from) * (self.curve)(t), t < 1.)
    }

    /// Heads for `target` from where it is now, so a change in the middle of a move does not
    /// jump; `still` jumps.
    fn retarget(&mut self, target: f32, dur: Duration, curve: fn(f32) -> f32, still: bool) {
        let (v, _) = self.now();
        self.from = if still { target } else { v };
        self.to = target;
        self.at = Instant::now();
        self.dur = if still { Duration::ZERO } else { dur };
        self.curve = curve;
    }
}

/// The value under `id` this frame, easing out toward `target` over `dur`. Interruptible: a new
/// target starts from where the value is. Frames are asked for only while it moves. With
/// reduced motion the value jumps.
pub fn tween(window: &mut Window, cx: &mut App, id: impl Into<ElementId>, target: f32, dur: Duration) -> f32 {
    tween_with(window, cx, id, target, dur, ease_out)
}

/// `tween` on another curve.
pub fn tween_with(
    window: &mut Window,
    cx: &mut App,
    id: impl Into<ElementId>,
    target: f32,
    dur: Duration,
    curve: fn(f32) -> f32,
) -> f32 {
    let still = cx.reduce_motion();
    let state = window.use_keyed_state(id.into(), cx, |_, _| Tween::rest(target));
    let (v, moving, to) = {
        let s = state.read(cx);
        let (v, moving) = s.now();
        (v, moving, s.to)
    };
    if (to - target).abs() > f32::EPSILON {
        state.update(cx, |s, _| s.retarget(target, dur, curve, still));
        if still {
            return target;
        }
        window.request_animation_frame();
        return v;
    }
    if moving && !still {
        window.request_animation_frame();
        return v;
    }
    target
}

/// Where the chosen one of several buttons is. It is made anew for each frame: the button's `mark` learns the
/// place in layout, and the row's `glider` reads it when it paints, which is after all layout.
#[derive(Clone, Default)]
pub struct Spot(Rc<Cell<Option<Bounds<Pixels>>>>);

impl Spot {
    /// Goes into the chosen button, which has to be `relative`. It fills the button and is not seen.
    pub fn mark(&self) -> impl IntoElement + use<> {
        let spot = self.0.clone();
        canvas(move |bounds, _, _| spot.set(Some(bounds)), |_, _, _, _| {}).cover()
    }

    /// Where the chosen button is in the window. None before layout, and if none is chosen.
    pub fn at(&self) -> Option<Bounds<Pixels>> {
        self.0.get()
    }
}

/// The ground on its way from one button to another: left, top, width and height, within the row.
#[derive(Clone, Copy)]
struct Glide([Tween; 4]);

impl Glide {
    /// Layout rounds to whole dots, so a row that moves can change its buttons by one. That is no new choice.
    const HAIR: f32 = 1.;

    fn rest(at: [f32; 4]) -> Self {
        Glide(at.map(Tween::rest))
    }

    fn head_for(&mut self, at: [f32; 4], still: bool) {
        for (side, to) in self.0.iter_mut().zip(at) {
            if (side.to - to).abs() > Self::HAIR {
                side.retarget(to, TOGGLE, ease_out, still);
            } else {
                side.to = to;
            }
        }
    }

    /// Where it is now, and whether it still moves.
    fn now(&self) -> ([f32; 4], bool) {
        let all = self.0.map(|side| side.now());
        (all.map(|(v, _)| v), all.iter().any(|(_, moving)| *moving))
    }
}

/// The filled ground under the chosen one of several buttons side by side. It is the first child of their row,
/// so that it is painted under them, and the row has to be `relative`. When another one is chosen it glides there.
pub fn glider(
    id: &'static str,
    spot: &Spot,
    ground: Hsla,
    radius: Pixels,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let state = window.use_keyed_state(ElementId::Name(format!("{id}-glider").into()), cx, |_, _| None::<Glide>);
    let spot = spot.clone();
    let paint = move |row: Bounds<Pixels>, _: (), window: &mut Window, cx: &mut App| {
        let still = cx.reduce_motion();
        // Nothing here tells the view of the change: it is being drawn.
        let now = state.update(cx, |glide, _| {
            let Some(at) = spot.at() else {
                // The next one chosen does not come from where an old one was.
                *glide = None;
                return None;
            };
            // Within the row, for a row that moves takes its ground along.
            let place = at.origin - row.origin;
            let at = [place.x, place.y, at.size.width, at.size.height].map(f32::from);
            let glide = glide.get_or_insert_with(|| Glide::rest(at));
            glide.head_for(at, still);
            Some(glide.now())
        });
        let Some(([left, top, wide, high], moving)) = now else { return };
        let place = Bounds::new(row.origin + point(px(left), px(top)), size(px(wide), px(high)));
        window.paint_quad(fill(place, ground).corner_radii(radius));
        if moving {
            window.request_animation_frame();
        }
    };
    canvas(|_, _, _| (), paint).cover()
}

/// 0..1 toward `on`: hover and selection fades.
pub fn fade(window: &mut Window, cx: &mut App, id: impl Into<ElementId>, on: bool, dur: Duration) -> f32 {
    tween(window, cx, id, if on { 1. } else { 0. }, dur)
}

// ---- presence: things that come and go -----------------------------------------------------------

/// Something that comes and goes, held by its view: 0 → 1 over `enter` when it opens, back
/// over `exit` when it closes, `None` once it is gone. Reopening in the middle of the exit
/// turns back from where it is.
///
/// ```ignore
/// let Some(v) = self.shown.tick(open, motion::DIALOG_IN, motion::DIALOG_OUT, window, cx) else {
///     return div().into_any_element();
/// };
/// // draw from the state last seen open while it leaves, with `motion::rise_by(card, v, motion::RISE)`
/// ```
#[derive(Clone, Copy)]
pub struct Presence {
    tween: Tween,
}

impl Default for Presence {
    fn default() -> Self {
        Presence { tween: Tween::rest(0.) }
    }
}

impl Presence {
    /// Where it is this frame: `None` once it is gone.
    pub fn tick(&mut self, open: bool, enter: Duration, exit: Duration, window: &mut Window, cx: &App) -> Option<f32> {
        let target = if open { 1. } else { 0. };
        let still = cx.reduce_motion();
        if (self.tween.to - target).abs() > f32::EPSILON {
            // In: a quick start that settles. Out: a gentler curve, so a short exit reads as a
            // fade rather than a cut (`ease_out` lost three quarters in its first 40 ms of 150).
            let (dur, curve) =
                if open { (enter, ease_out as fn(f32) -> f32) } else { (exit, ease_exit as fn(f32) -> f32) };
            self.tween.retarget(target, dur, curve, still);
        }
        let (v, moving) = self.tween.now();
        if moving && !still {
            window.request_animation_frame();
        }
        let v = if still { target } else { v };
        (open || v > 0.001).then_some(v)
    }
}

// ---- styles at a progress `v` (0 hidden … 1 in place) --------------------------------------------

/// How opaque a card is at its progress `v`. GPUI fades each part of a card by itself, so the lines under it show
/// through a ground that is half there. So it is nearly whole (0.95) at 0.4 of the way in, and until there on the
/// way out.
pub fn lead(v: f32) -> f32 {
    1. - (1. - v.clamp(0., 1.)).powi(6)
}

/// Fades in while rising `by` px into place (`RISE` for a dialog card or a section).
pub fn rise_by<E: Styled>(el: E, v: f32, by: f32) -> E {
    let shift = by * (1. - v);
    el.opacity(lead(v)).mt(px(shift)).mb(px(-shift))
}

/// A box of the deck coming down, and how far.
pub const LAND: Duration = ms(150);
pub const FALL: f32 = 26.;
/// The last box of a container sets off so much after its first.
pub const TRAIL: Duration = ms(45);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_start_at_zero_end_at_one_and_never_turn_back() {
        for f in [ease_out, ease_exit] {
            assert_eq!((f(0.), f(1.)), (0., 1.));
            let mut last = 0.;
            for i in 1..=100 {
                let v = f(i as f32 / 100.);
                assert!(v + 1e-4 >= last, "{v} after {last}");
                last = v;
            }
        }
    }

    #[test]
    fn a_retarget_starts_from_where_the_value_is() {
        let mut t = Tween::rest(0.);
        t.retarget(1., Duration::from_secs(3600), ease_out, false);
        let (v, moving) = t.now();
        assert!(moving && v < 0.01);
        t.retarget(1., Duration::from_secs(1), ease_out, true);
        assert_eq!(t.now(), (1., false));
    }

    #[test]
    fn a_card_is_nearly_whole_early_and_never_turns_back() {
        assert_eq!([lead(-1.), lead(0.), lead(1.), lead(2.)], [0., 0., 1., 1.]);
        assert!(lead(0.4) > 0.95, "{}", lead(0.4));
        assert!((1..=100).all(|i| lead(i as f32 / 100.) >= lead((i - 1) as f32 / 100.)));
    }

    #[test]
    fn the_ground_glides_to_another_button_and_follows_a_hair_at_once() {
        let mut g = Glide::rest([10., 0., 50., 20.]);
        assert_eq!(g.now(), ([10., 0., 50., 20.], false), "it stands there the first time");
        g.head_for([10.5, 0., 49.5, 20.], false);
        assert_eq!(g.now(), ([10.5, 0., 49.5, 20.], false), "the same button, rounded another way");
        g.head_for([80., 0., 49.5, 20.], false);
        let ([left, ..], moving) = g.now();
        assert!(moving && left < 80., "{left}");
        g.head_for([200., 0., 70., 20.], true);
        assert_eq!(g.now(), ([200., 0., 70., 20.], false), "with reduced motion it jumps");
    }

    /// The owner found the film of the mock-up too slow.
    #[test]
    fn nothing_takes_longer_than_a_fifth_of_a_second() {
        for d in [TOGGLE, POP_IN, POP_OUT, DIALOG_IN, DIALOG_OUT, LAND + TRAIL] {
            assert!(d <= ms(200), "{d:?}");
        }
    }
}
