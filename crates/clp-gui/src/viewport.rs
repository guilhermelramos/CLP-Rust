//! Keeps floating windows, dialogs and popups inside the part of the canvas that the browser
//! viewport actually shows.
//!
//! On the web the canvas keeps a minimum of 920×620 CSS pixels so the workbench layout stays
//! intact when the browser is zoomed or the window is small; the page scrolls to reveal the rest.
//! egui, however, only knows the canvas size. Feeding the visible slice as safe-area insets makes
//! `ctx.content_rect()` (used by windows, modals, popups and context menus) match what the student
//! can see, without changing the main panel layout, which uses `ctx.viewport_rect()`.
use eframe::egui::{Rect, SafeAreaInsets, epaint::MarginF32};

/// Safe-area insets (in egui points) for the part of `canvas` visible through `viewport`.
///
/// `canvas` is `[left, top, width, height]` in client CSS pixels (as returned by
/// `getBoundingClientRect`), `viewport` is `[left, top, width, height]` in the same coordinate
/// space, and `screen` is the full canvas rectangle in egui points.
pub(crate) fn insets_for_visible_part(
    screen: Rect,
    canvas: [f32; 4],
    viewport: [f32; 4],
) -> Option<SafeAreaInsets> {
    let [canvas_left, canvas_top, canvas_width, canvas_height] = canvas;
    let [view_left, view_top, view_width, view_height] = viewport;
    if canvas_width <= 0.0
        || canvas_height <= 0.0
        || view_width <= 0.0
        || view_height <= 0.0
        || screen.width() <= 0.0
        || screen.height() <= 0.0
    {
        return None;
    }
    let visible_left = canvas_left.max(view_left);
    let visible_right = (canvas_left + canvas_width).min(view_left + view_width);
    let visible_top = canvas_top.max(view_top);
    let visible_bottom = (canvas_top + canvas_height).min(view_top + view_height);
    if visible_right - visible_left < 1.0 || visible_bottom - visible_top < 1.0 {
        return None;
    }
    let scale_x = screen.width() / canvas_width;
    let scale_y = screen.height() / canvas_height;
    Some(SafeAreaInsets(MarginF32 {
        left: ((visible_left - canvas_left) * scale_x).clamp(0.0, screen.width()),
        right: ((canvas_left + canvas_width - visible_right) * scale_x).clamp(0.0, screen.width()),
        top: ((visible_top - canvas_top) * scale_y).clamp(0.0, screen.height()),
        bottom: ((canvas_top + canvas_height - visible_bottom) * scale_y)
            .clamp(0.0, screen.height()),
    }))
}

/// Reads the canvas and browser viewport and returns the safe-area insets for the current frame.
#[cfg(target_arch = "wasm32")]
pub(crate) fn current_safe_insets(raw_input: &eframe::egui::RawInput) -> Option<SafeAreaInsets> {
    let window = eframe::web_sys::window()?;
    let document = window.document()?;
    let root = document.document_element()?;
    let canvas = document.get_element_by_id("app")?;
    let bounds = canvas.get_bounding_client_rect();
    let (view_left, view_top, view_width, view_height) = match window.visual_viewport() {
        Some(viewport) => (
            viewport.offset_left() as f32,
            viewport.offset_top() as f32,
            viewport.width() as f32,
            viewport.height() as f32,
        ),
        None => (
            0.0,
            0.0,
            root.client_width() as f32,
            root.client_height() as f32,
        ),
    };
    insets_for_visible_part(
        raw_input.screen_rect?,
        [
            bounds.left() as f32,
            bounds.top() as f32,
            bounds.width() as f32,
            bounds.height() as f32,
        ],
        [view_left, view_top, view_width, view_height],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{pos2, vec2};

    fn screen() -> Rect {
        Rect::from_min_size(pos2(0.0, 0.0), vec2(920.0, 620.0))
    }

    #[test]
    fn full_visible_canvas_needs_no_insets() -> Result<(), &'static str> {
        let insets = insets_for_visible_part(
            screen(),
            [0.0, 0.0, 920.0, 620.0],
            [0.0, 0.0, 1400.0, 880.0],
        )
        .ok_or("visible")?;
        assert_eq!(insets.0, MarginF32::ZERO);
        Ok(())
    }

    #[test]
    fn zoomed_page_keeps_only_the_visible_slice_inside_content_rect() -> Result<(), &'static str> {
        // 150% browser zoom at 872×440 CSS px: the note takes ~62 px and the canvas is 920×620.
        let insets = insets_for_visible_part(
            screen(),
            [0.0, 62.0, 920.0, 620.0],
            [0.0, 0.0, 872.0, 440.0],
        )
        .ok_or("visible")?;
        let visible = screen() - insets;
        assert!((visible.left() - 0.0).abs() < 0.01);
        assert!((visible.right() - 872.0).abs() < 0.01);
        assert!((visible.top() - 0.0).abs() < 0.01);
        assert!((visible.bottom() - 378.0).abs() < 0.01);
        Ok(())
    }

    #[test]
    fn scrolling_the_page_moves_the_safe_slice_to_follow_it() -> Result<(), &'static str> {
        // Same zoomed page scrolled to the bottom: the canvas top is now 180 px above the viewport.
        let insets = insets_for_visible_part(
            screen(),
            [0.0, 62.0 - 242.0, 920.0, 620.0],
            [0.0, 0.0, 872.0, 440.0],
        )
        .ok_or("visible")?;
        let visible = screen() - insets;
        assert!((visible.top() - 180.0).abs() < 0.01);
        assert!((visible.bottom() - 620.0).abs() < 0.01);
        assert!((visible.right() - 872.0).abs() < 0.01);
        Ok(())
    }

    #[test]
    fn a_canvas_completely_outside_the_viewport_does_not_produce_insets() {
        assert!(
            insets_for_visible_part(
                screen(),
                [0.0, -700.0, 920.0, 620.0],
                [0.0, 0.0, 872.0, 440.0]
            )
            .is_none()
        );
    }

    #[test]
    fn mobile_visual_viewport_pan_limits_content_rect_to_the_real_screen()
    -> Result<(), &'static str> {
        // 390×844 phone panned 300 px to the right; the canvas stays 920 px wide.
        let phone = Rect::from_min_size(pos2(0.0, 0.0), vec2(920.0, 741.0));
        let insets = insets_for_visible_part(
            phone,
            [0.0, 102.6, 920.0, 741.0],
            [300.0, 102.6, 390.0, 844.0],
        )
        .ok_or("visible")?;
        let visible = phone - insets;
        assert!((visible.left() - 300.0).abs() < 0.01);
        assert!((visible.width() - 390.0).abs() < 0.01);
        Ok(())
    }
}
