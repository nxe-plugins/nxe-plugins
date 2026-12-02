//! Gain reduction, drawn three ways for the Basic Kits and Tandem
//! (`tandem-plan.md`, decisions 9 and 12):
//!
//! - [`needle`]: a VU face's needle. Opto and Vari-Mu, whose character is the
//!   way the needle falls back (Lull, Swell)
//! - [`ladder`] and [`history`]: lit segments and a scrolling trace. FET (Bite)
//! - [`bar`]: the thin vertical meter at the right edge of every Basic Kit
//!
//! VCA and Clean draw their curve on [`crate::transfer::Transfer`] instead.
//!
//! **Reduction comes in as positive dB**, `0` for none, and already smoothed
//! by the caller (`crate::smooth`). Nothing here holds state except
//! [`History`], which the caller owns. Every figure runs to [`RANGE`].

use crate::font;
use crate::surface::glow;
use crate::theme::{FONT_EYEBROW, FONT_VALUE, LINE_VALUE, Palette};
use egui::{Align2, Mesh, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, pos2, vec2};

/// The deepest reduction every figure shows, in dB.
pub const RANGE: f32 = 20.0;

/// `reduction` dB as a depth `0..=1`, linear in dB. The ladder, the history
/// and the bar read this; the needle reads [`needle_position`].
pub fn depth(reduction: f32) -> f32 {
    (reduction / RANGE).clamp(0.0, 1.0)
}

/// The needle's scale, as a VU face prints it.
pub const NEEDLE_TICKS: [f32; 8] = [0.0, 1.0, 2.0, 3.0, 5.0, 7.0, 10.0, 20.0];
/// Where the arc starts and ends, in degrees from three o'clock: Peek's VU.
const FROM: f32 = 147.0;
const TO: f32 = 33.0;

/// Where the needle sits for `reduction` dB, `1` at the right end (none) and
/// `0` at [`RANGE`]. **By voltage, as a VU face is**: the first few dB take
/// half the arc, which is where an Opto spends its time.
pub fn needle_position(reduction: f32) -> f32 {
    let floor = 10f32.powf(-RANGE / 20.0);
    ((10f32.powf(-reduction.max(0.0) / 20.0) - floor) / (1.0 - floor)).clamp(0.0, 1.0)
}

/// The needle on its arc, filling `rect` with the pivot at the bottom centre.
///
/// The arc is the exception to "curves are for signals" that Peek's VU made
/// (`design-system.md`); this is the same face, reading reduction.
pub fn needle(painter: &Painter, palette: &Palette, rect: Rect, reduction: f32) {
    // The labels sit 12 px outside the arc, so it leaves room for them.
    let radius = (rect.height() - 22.0).min((rect.width() * 0.5 - 16.0) / TO.to_radians().cos());
    let centre = pos2(rect.center().x, rect.bottom() - 4.0);
    let at = |position: f32, r: f32| -> Pos2 {
        let angle = (FROM + (TO - FROM) * position).to_radians();
        centre + vec2(angle.cos(), -angle.sin()) * r
    };
    let width = (radius * 0.07).max(4.0);
    let arc: Vec<Pos2> = (0..=48)
        .map(|step| at(step as f32 / 48.0, radius - width))
        .collect();
    painter.add(Shape::line(arc, Stroke::new(width, palette.track.color())));
    for reduction in NEEDLE_TICKS {
        let position = needle_position(reduction);
        painter.line_segment(
            [
                at(position, radius - width * 1.6),
                at(position, radius + 3.0),
            ],
            Stroke::new(1.0, palette.muted.color()),
        );
        painter.text(
            at(position, radius + 12.0),
            Align2::CENTER_CENTER,
            format!("{reduction:.0}"),
            font::mono(FONT_VALUE),
            palette.ink.color(),
        );
    }
    let head = [centre, at(needle_position(reduction), radius - 2.0)];
    glow(painter, &head, palette.bright);
    painter.line_segment(head, Stroke::new(2.0, palette.bright.color()));
    painter.circle(
        centre,
        4.0,
        palette.ground.color(),
        Stroke::new(1.0, palette.muted.color()),
    );
    font::tracked(
        painter,
        centre - vec2(0.0, 12.0),
        Align2::CENTER_BOTTOM,
        "GR",
        FONT_EYEBROW,
        palette.subtle.color(),
    );
}

/// How many segments the ladder has: one per dB.
pub const SEGMENTS: usize = 20;

/// How many segments are lit for `reduction` dB, counted from the right.
/// Rounded, so a reduction that hovers just over zero does not flicker the
/// first one.
pub fn lit(reduction: f32) -> usize {
    (depth(reduction) * SEGMENTS as f32).round() as usize
}

/// A horizontal ladder lit from the right, with the segment `peak` reaches
/// outlined, and the scale under it. `rect` includes the scale's line.
pub fn ladder(painter: &Painter, palette: &Palette, rect: Rect, reduction: f32, peak: f32) {
    let bar = Rect::from_min_max(rect.min, pos2(rect.right(), rect.bottom() - LINE_VALUE));
    const GAP: f32 = 2.0;
    let cell = (bar.width() + GAP) / SEGMENTS as f32;
    // `index` counts from the right, as the reduction does.
    let segment = |index: usize| {
        let right = bar.right() - index as f32 * cell;
        Rect::from_min_max(
            pos2(right - cell + GAP, bar.top()),
            pos2(right, bar.bottom()),
        )
    };
    let on = lit(reduction);
    for index in 0..SEGMENTS {
        let colour = if index < on {
            palette.accent
        } else {
            palette.track
        };
        painter.rect_filled(segment(index), 0.0, colour.color());
    }
    if on > 0 {
        let head = segment(on - 1);
        glow(
            painter,
            &[head.left_top(), head.left_bottom()],
            palette.bright,
        );
    }
    let held = lit(peak);
    if held > on {
        painter.rect_stroke(
            segment(held - 1),
            0.0,
            Stroke::new(1.0, palette.ink.color()),
            StrokeKind::Inside,
        );
    }
    for reduction in [0.0, 5.0, 10.0, 15.0, RANGE] {
        let align = match reduction {
            0.0 => Align2::RIGHT_TOP,
            RANGE => Align2::LEFT_TOP,
            _ => Align2::CENTER_TOP,
        };
        painter.text(
            pos2(
                bar.right() - depth(reduction) * bar.width(),
                bar.bottom() + 2.0,
            ),
            align,
            format!("{reduction:.0}"),
            font::mono(FONT_VALUE),
            palette.muted.color(),
        );
    }
}

/// The last `N` columns of reduction for [`history`]. **Fixed in size and
/// owned by the caller**, so recording a column never allocates.
#[derive(Clone, Debug)]
pub struct History<const N: usize> {
    values: [f32; N],
    next: usize,
}

impl<const N: usize> Default for History<N> {
    fn default() -> Self {
        Self {
            values: [0.0; N],
            next: 0,
        }
    }
}

impl<const N: usize> History<N> {
    /// Records one column, dropping the oldest. **Push the deepest reduction
    /// since the last push**, not a sample of it: that is what keeps a
    /// transient that fell between two columns on the trace.
    pub fn push(&mut self, reduction: f32) {
        self.values[self.next] = reduction;
        self.next = (self.next + 1) % N;
    }

    /// Oldest first.
    pub fn iter(&self) -> impl Iterator<Item = f32> + '_ {
        self.values[self.next..]
            .iter()
            .chain(&self.values[..self.next])
            .copied()
    }
}

/// The history as a flat fill hanging from a line along the top, newest at
/// the right. Only the newest end of the trace glows: it is the one moving.
pub fn history<const N: usize>(
    painter: &Painter,
    palette: &Palette,
    rect: Rect,
    history: &History<N>,
) {
    let step = rect.width() / N.saturating_sub(1).max(1) as f32;
    let points: Vec<Pos2> = history
        .iter()
        .enumerate()
        .map(|(index, reduction)| {
            pos2(
                rect.left() + index as f32 * step,
                rect.top() + depth(reduction) * rect.height(),
            )
        })
        .collect();
    let mut fill = Mesh::default();
    let colour = palette.accent.at(0.3).color();
    for (index, point) in points.iter().enumerate() {
        fill.colored_vertex(pos2(point.x, rect.top()), colour);
        fill.colored_vertex(*point, colour);
        if index > 0 {
            let base = (index as u32 - 1) * 2;
            fill.add_triangle(base, base + 1, base + 2);
            fill.add_triangle(base + 1, base + 2, base + 3);
        }
    }
    painter.add(Shape::mesh(fill));
    painter.line_segment(
        [rect.left_top(), rect.right_top()],
        Stroke::new(1.0, palette.line.color()),
    );
    if points.len() >= 2 {
        glow(painter, &points[points.len() - 2..], palette.bright);
    }
    painter.add(Shape::line(
        points,
        Stroke::new(1.5, palette.bright.color()),
    ));
}

/// The thin vertical meter: reduction hangs from the top, and `peak` is a
/// rule across it.
pub fn bar(painter: &Painter, palette: &Palette, rect: Rect, reduction: f32, peak: f32) {
    painter.rect_filled(rect, 0.0, palette.track.color());
    let y = |reduction: f32| rect.top() + depth(reduction) * rect.height();
    let head = y(reduction);
    if head > rect.top() {
        painter.rect_filled(
            Rect::from_min_max(rect.min, pos2(rect.right(), head)),
            0.0,
            palette.accent.color(),
        );
        glow(
            painter,
            &[pos2(rect.left(), head), pos2(rect.right(), head)],
            palette.bright,
        );
    }
    if peak > reduction && peak > 0.0 {
        painter.line_segment(
            [pos2(rect.left(), y(peak)), pos2(rect.right(), y(peak))],
            Stroke::new(1.0, palette.ink.color()),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_needle_rests_at_the_right_and_reads_by_voltage() {
        assert_eq!(needle_position(0.0), 1.0);
        assert_eq!(needle_position(RANGE), 0.0);
        assert_eq!(needle_position(40.0), 0.0);
        assert_eq!(needle_position(-3.0), 1.0);
        // 6 dB is about half the voltage, so about half the arc.
        assert!((needle_position(6.0) - 0.46).abs() < 0.02);
        for pair in NEEDLE_TICKS.windows(2) {
            assert!(needle_position(pair[0]) > needle_position(pair[1]));
        }
    }

    #[test]
    fn the_ladder_lights_one_segment_per_db() {
        assert_eq!(lit(0.0), 0);
        assert_eq!(lit(0.3), 0);
        assert_eq!(lit(1.0), 1);
        assert_eq!(lit(7.6), 8);
        assert_eq!(lit(RANGE), SEGMENTS);
        assert_eq!(lit(60.0), SEGMENTS);
    }

    #[test]
    fn the_history_reads_oldest_first_and_wraps() {
        let mut history = History::<3>::default();
        history.push(1.0);
        assert_eq!(history.iter().collect::<Vec<_>>(), [0.0, 0.0, 1.0]);
        history.push(2.0);
        history.push(3.0);
        history.push(4.0);
        assert_eq!(history.iter().collect::<Vec<_>>(), [2.0, 3.0, 4.0]);
    }
}
