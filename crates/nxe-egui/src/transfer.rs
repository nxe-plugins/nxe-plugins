//! The transfer curve: input across and output up, both `−range..=range`.
//! The nonlinear Kits draw their shaping curve on it, and the Basic Kits
//! their compressor's static curve, with a dot where the input is now.
//!
//! **Moved from `kit-ui`** (`TDM-2`) so the gallery can show it; `kit-ui`
//! re-exports it, and nothing about it knows truce.

use crate::theme::{Palette, Token};
use egui::{Rect, Ui, pos2};

/// The figure every nonlinear Kit draws: the transfer curve, input across and
/// output up, both `−range..=range`, with the part of the input the signal
/// reaches shaded.
pub struct Transfer {
    rect: Rect,
    range: f32,
}

impl Transfer {
    /// Draws the grid, the identity line and the reach (`0..=1`, linear).
    pub fn new(ui: &Ui, palette: &Palette, rect: Rect, reach: f32, range: f32) -> Self {
        let transfer = Self { rect, range };
        let painter = ui.painter_at(rect);
        let reach = reach.clamp(0.0, range);
        if reach > 0.0 {
            painter.rect_filled(
                Rect::from_min_max(
                    pos2(transfer.x(-reach), rect.top()),
                    pos2(transfer.x(reach), rect.bottom()),
                ),
                0.0,
                palette.dim.color(),
            );
        }
        let line = egui::Stroke::new(1.0, palette.line.color());
        let centre = rect.center();
        painter.line_segment(
            [pos2(rect.left(), centre.y), pos2(rect.right(), centre.y)],
            line,
        );
        painter.line_segment(
            [pos2(centre.x, rect.top()), pos2(centre.x, rect.bottom())],
            line,
        );
        for edge in [-1.0, 1.0] {
            let faint = egui::Stroke::new(1.0, palette.line.at(0.5).color());
            painter.line_segment(
                [
                    pos2(transfer.x(edge), rect.top()),
                    pos2(transfer.x(edge), rect.bottom()),
                ],
                faint,
            );
            painter.line_segment(
                [
                    pos2(rect.left(), transfer.y(edge)),
                    pos2(rect.right(), transfer.y(edge)),
                ],
                faint,
            );
        }
        transfer.curve(ui, -range, range, palette.line, 1.0, |x| x);
        transfer
    }

    /// The point the signal is at now, `input` across and `output` up. A
    /// moving signal's head, so it glows (`.agents/rules/ui.md`); the caller
    /// hands in smoothed values.
    pub fn dot(&self, ui: &Ui, palette: &Palette, input: f32, output: f32) {
        let at = pos2(
            self.x(input.clamp(-self.range, self.range)),
            self.y(output.clamp(-self.range, self.range)),
        );
        let painter = ui.painter_at(self.rect);
        for (radius, alpha) in [(7.0, 0.12), (5.0, 0.2)] {
            painter.circle_filled(at, radius, palette.bright.at(alpha).color());
        }
        painter.circle_filled(at, 3.0, palette.bright.color());
    }

    fn x(&self, value: f32) -> f32 {
        self.rect.center().x + value / self.range * self.rect.width() * 0.5
    }

    fn y(&self, value: f32) -> f32 {
        self.rect.center().y - value / self.range * self.rect.height() * 0.5
    }

    /// Draws `f` over the input `from..=to`.
    pub fn curve(
        &self,
        ui: &Ui,
        from: f32,
        to: f32,
        colour: Token,
        width: f32,
        f: impl Fn(f32) -> f32,
    ) {
        const STEPS: usize = 240;
        let points: Vec<egui::Pos2> = (0..=STEPS)
            .map(|step| {
                let x = from + (to - from) * step as f32 / STEPS as f32;
                pos2(self.x(x), self.y(f(x).clamp(-self.range, self.range)))
            })
            .collect();
        ui.painter_at(self.rect).add(egui::Shape::line(
            points,
            egui::Stroke::new(width, colour.color()),
        ));
    }
}
