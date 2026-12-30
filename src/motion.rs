//! How berth moves: durations, curves, and values on their way.
//!
//! From BoltTorrent 2.9.2 (`crates/bolttorrent_desktop/src/motion.rs`), Copyright 2026 Piwqust,
//! GPL-3.0-or-later. Changed for berth: only what it uses, and nothing takes longer than 0.2 s.
//!
//! The rules are its too: what is done by key or often does not move at all, live figures never
//! glide, leaving is quicker than arriving, and nothing ever waits for a movement to end.

use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui_kit::{App, Bounds, ElementId, Hsla, IntoElement, Pixels, Styled, Window, canvas, fill, point, px, size};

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

/// Where the chosen one of several side by side lies, in the picture that is being made.
#[derive(Clone, Default)]
pub struct Spot(Rc<Cell<Option<Bounds<Pixels>>>>);

impl Spot {
    /// Known once the chosen one was laid out.
    pub fn at(&self) -> Option<Bounds<Pixels>> {
        self.0.get()
    }

    /// For the chosen one, which has to be `relative`.
    pub fn mark(&self) -> impl IntoElement + use<> {
        let spot = self.0.clone();
        canvas(move |b, _, _| spot.set(Some(b)), |_, _, _, _| {}).absolute().inset_0()
    }
}

/// The ground under the chosen one of several side by side: it glides from one to the next. The
/// first child of their row, which has to be `relative`.
pub fn glider(
    id: &str,
    spot: &Spot,
    ground: Hsla,
    radius: Pixels,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let state = window.use_keyed_state(ElementId::Name(format!("glider-{id}").into()), cx, |_, _| None::<[Tween; 2]>);
    let spot = spot.0.clone();
    canvas(
        |_, _, _| {},
        move |row, _, window, cx| {
            let Some(b) = spot.get() else { return };
            let still = cx.reduce_motion();
            // From the row's own edge: when the window changes, the row takes the ground with it.
            let to = [f32::from(b.origin.x - row.origin.x), f32::from(b.size.width)];
            let (at, moving) = state.update(cx, |s, _| {
                let ways = s.get_or_insert_with(|| to.map(Tween::rest));
                let mut moving = false;
                let at = [0, 1].map(|i| {
                    if (ways[i].to - to[i]).abs() > 0.1 {
                        ways[i].retarget(to[i], TOGGLE, ease_out, still);
                    }
                    let (v, on_its_way) = ways[i].now();
                    moving |= on_its_way;
                    v
                });
                (at, moving)
            });
            if moving {
                window.request_animation_frame();
            }
            let at = Bounds::new(point(row.origin.x + px(at[0]), b.origin.y), size(px(at[1]), b.size.height));
            window.paint_quad(fill(at, ground).corner_radii(radius));
        },
    )
    .absolute()
    .inset_0()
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

/// How opaque a card is at its progress `v`: the ground leads, the movement trails. GPUI fades
/// a card part by part, so while its ground was half there the bars and words under it struck
/// through its own; now it covers them within the first frames and uncovers them in the last.
pub fn lead(v: f32) -> f32 {
    1. - (1. - v.clamp(0., 1.)).powf(2.5)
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

    /// The owner found the film of the mock-up too slow.
    #[test]
    fn nothing_takes_longer_than_a_fifth_of_a_second() {
        for d in [TOGGLE, POP_IN, POP_OUT, DIALOG_IN, DIALOG_OUT, LAND + TRAIL] {
            assert!(d <= ms(200), "{d:?}");
        }
    }
}
