//! Draws lint highlights without owning popup selection or application state.

use harper_core::linting::Lint;

use super::{lint_kind_color32, rect_bounds};
use crate::rect::Rect;

/// Draws the always-visible lint marker without making the renderer responsible for popup state.
pub fn draw_highlight(ui: &mut egui::Ui, rect: &Rect, clip: Option<Rect>, lint: &Lint) {
    let painter = ui.painter().with_clip_rect(
        clip.map(|clip| rect_bounds(&clip))
            .unwrap_or(ui.clip_rect())
            .intersect(ui.clip_rect()),
    );
    let rect_bounds = rect_bounds(rect);
    let color = lint_color(lint);
    let [r, g, b, _] = color.to_array();
    let fill_color = egui::Color32::from_rgba_unmultiplied(r, g, b, 24);
    let underline_color = egui::Color32::from_rgba_unmultiplied(r, g, b, 255);
    let underline_height = rect_bounds.height().min(2.0);

    painter.rect_filled(rect_bounds, 0.0, fill_color);
    painter.rect_filled(
        egui::Rect::from_min_max(
            egui::pos2(rect_bounds.left(), rect_bounds.bottom() - underline_height),
            rect_bounds.right_bottom(),
        ),
        0.0,
        underline_color,
    );
}

/// Maps Harper lint kinds to egui colors at the drawing boundary so shared color data stays UI-toolkit
/// agnostic.
fn lint_color(lint: &Lint) -> egui::Color32 {
    lint_kind_color32(lint.lint_kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn viewport_clipping_does_not_move_the_underline() {
        let output = egui::Context::default().run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_max(
                    egui::Pos2::ZERO,
                    egui::pos2(100.0, 100.0),
                )),
                ..Default::default()
            },
            |ui| {
                draw_highlight(
                    ui,
                    &Rect::new(10.0, 20.0, 30.0, 14.0),
                    Some(Rect::new(0.0, 0.0, 100.0, 30.0)),
                    &Lint::default(),
                )
            },
        );
        let rectangles = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Rect(rect) => Some((shape.clip_rect, rect.rect)),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(rectangles.len(), 2);
        for (clip, rect) in rectangles {
            assert_eq!(clip.bottom(), 30.0);
            assert_eq!(
                rect.bottom(),
                34.0,
                "off-screen underline must not move to the viewport edge"
            );
        }
    }
}
