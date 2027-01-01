use gpui::layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions};
use gpui::{
    point, px, App, Bounds, Size, Styled, WindowBackgroundAppearance, WindowBounds,
    WindowDecorations, WindowKind, WindowOptions,
};

pub const CORNER_FILLET_SIZE: f32 = 36.0;
const MIN_EDGE_MARGIN: f32 = 24.0;
const RIGHT_MARGIN_RATIO: f32 = 0.10;

/// Which concave top-corner fillets a popup window renders.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopupCorners {
    /// Floating away from screen edges: concave fillets on both sides, rounded bottom corners.
    Both,
    /// Flush against the left screen edge: right concave fillet only, rounded bottom-right.
    FlushLeft,
    /// Flush against the right screen edge: left concave fillet only, rounded bottom-left.
    FlushRight,
}

impl PopupCorners {
    pub const fn from_flush_right(flush_right: bool) -> Self {
        if flush_right {
            Self::FlushRight
        } else {
            Self::Both
        }
    }

    pub const fn from_flush_left(flush_left: bool) -> Self {
        if flush_left {
            Self::FlushLeft
        } else {
            Self::Both
        }
    }

    pub const fn show_left(self) -> bool {
        !matches!(self, Self::FlushLeft)
    }

    pub const fn show_right(self) -> bool {
        !matches!(self, Self::FlushRight)
    }

    /// Extra horizontal window width reserved for visible 36px concave corner fillets.
    pub const fn extra_width(self) -> f32 {
        match self {
            Self::Both => CORNER_FILLET_SIZE * 2.0,
            Self::FlushLeft | Self::FlushRight => CORNER_FILLET_SIZE,
        }
    }

    /// Applies matching bottom corner rounding to a popup's root body element.
    pub fn apply_bottom_rounding<E: Styled>(self, el: E) -> E {
        match self {
            Self::Both => el.rounded_b(px(12.)),
            Self::FlushLeft => el.rounded_br(px(12.)),
            Self::FlushRight => el.rounded_bl(px(12.)),
        }
    }
}

/// Computes `(right_margin, corners)` to center a popup under a right-anchored bar pill.
pub fn right_aligned_placement(right_distance: f32, content_width: f32) -> (f32, PopupCorners) {
    let raw = right_distance - (content_width + PopupCorners::Both.extra_width()) / 2.0;
    (raw.max(0.0).round(), PopupCorners::from_flush_right(raw <= 0.0))
}

/// Computes `(left_margin, corners)` to center a popup under a left-anchored bar pill.
pub fn left_aligned_placement(click_x: f32, content_width: f32) -> (f32, PopupCorners) {
    let raw = click_x - (content_width + PopupCorners::Both.extra_width()) / 2.0;
    (raw.max(0.0).round(), PopupCorners::from_flush_left(raw <= 0.0))
}

/// Default right margin when no bar pill position override is supplied.
pub fn default_right_margin(cx: &App, right_margin_override: Option<f32>) -> f32 {
    if let Some(margin) = right_margin_override {
        return margin;
    }
    cx.primary_display()
        .or_else(|| cx.displays().into_iter().next())
        .map(|display| {
            (display.bounds().size.width.as_f32() * RIGHT_MARGIN_RATIO)
                .round()
                .max(MIN_EDGE_MARGIN)
        })
        .unwrap_or(96.0)
}

/// Maximum safe popup height on the primary display after reserving `reserve_px`.
pub fn display_max_height(cx: &App, reserve_px: f32, min_px: f32, fallback_px: f32) -> f32 {
    cx.primary_display()
        .or_else(|| cx.displays().into_iter().next())
        .map(|d| (d.bounds().size.height.as_f32() - reserve_px).max(min_px))
        .unwrap_or(fallback_px)
}

#[derive(Debug, Clone, Copy)]
pub enum PopupHorizontal {
    Right { margin: f32 },
    Left { margin: f32 },
    Center,
}

pub struct PopupWindowSpec<'a> {
    pub namespace: &'a str,
    pub app_id: &'a str,
    pub content_width: f32,
    pub height: f32,
    pub corners: PopupCorners,
    pub horizontal: PopupHorizontal,
    pub layer: Layer,
    pub is_resizable: bool,
}

impl<'a> PopupWindowSpec<'a> {
    pub fn right(
        namespace: &'a str,
        app_id: &'a str,
        content_width: f32,
        height: f32,
        corners: PopupCorners,
        margin: f32,
    ) -> Self {
        Self {
            namespace,
            app_id,
            content_width,
            height,
            corners,
            horizontal: PopupHorizontal::Right { margin },
            layer: Layer::Top,
            is_resizable: false,
        }
    }

    pub fn left(
        namespace: &'a str,
        app_id: &'a str,
        content_width: f32,
        height: f32,
        corners: PopupCorners,
        margin: f32,
    ) -> Self {
        Self {
            namespace,
            app_id,
            content_width,
            height,
            corners,
            horizontal: PopupHorizontal::Left { margin },
            layer: Layer::Top,
            is_resizable: false,
        }
    }

    pub fn resizable(mut self, is_resizable: bool) -> Self {
        self.is_resizable = is_resizable;
        self
    }

    pub fn layer(mut self, layer: Layer) -> Self {
        self.layer = layer;
        self
    }
}

/// Single source of truth for popup `WindowOptions`.
pub fn build_popup_window_options(cx: &App, spec: PopupWindowSpec<'_>) -> WindowOptions {
    let width = px(spec.content_width + spec.corners.extra_width());
    let height = px(spec.height.round());
    let window_size = Size { width, height };
    let app_id = Some(spec.app_id.to_string());

    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        let (anchor, margin) = match spec.horizontal {
            PopupHorizontal::Right { margin } => (
                Anchor::TOP | Anchor::RIGHT,
                (px(0.), px(margin.max(0.0)), px(0.), px(0.)),
            ),
            PopupHorizontal::Left { margin } => (
                Anchor::TOP | Anchor::LEFT,
                (px(0.), px(0.), px(0.), px(margin.max(0.0))),
            ),
            PopupHorizontal::Center => (Anchor::TOP, (px(0.), px(0.), px(0.), px(0.))),
        };

        WindowOptions {
            titlebar: None,
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(0.), px(0.)),
                size: window_size,
            })),
            app_id,
            window_background: WindowBackgroundAppearance::Transparent,
            kind: WindowKind::LayerShell(LayerShellOptions {
                namespace: spec.namespace.to_string(),
                layer: spec.layer,
                anchor,
                exclusive_zone: Some(px(0.)),
                margin: Some(margin),
                keyboard_interactivity: KeyboardInteractivity::OnDemand,
                ..Default::default()
            }),
            focus: true,
            show: true,
            is_resizable: spec.is_resizable,
            is_movable: false,
            inactive_frame_interval: None,
            low_power_frame_interval: None,
            thermal_frame_interval: None,
            ..Default::default()
        }
    } else {
        let display = cx
            .primary_display()
            .or_else(|| cx.displays().into_iter().next());
        let origin = match (display, spec.horizontal) {
            (Some(display), PopupHorizontal::Right { margin }) => {
                let bounds = display.visible_bounds();
                point(bounds.right() - width - px(margin.max(0.0)), bounds.top())
            }
            (Some(display), PopupHorizontal::Left { margin }) => {
                let bounds = display.visible_bounds();
                point(bounds.left() + px(margin.max(0.0)), bounds.top())
            }
            (Some(display), PopupHorizontal::Center) => {
                let bounds = display.bounds();
                point(
                    bounds.origin.x + (bounds.size.width - width) / 2.0,
                    bounds.origin.y + px(36.0),
                )
            }
            (None, PopupHorizontal::Right { margin })
            | (None, PopupHorizontal::Left { margin }) => point(px(margin.max(0.0)), px(0.)),
            (None, PopupHorizontal::Center) => point(px(100.), px(36.0)),
        };

        WindowOptions {
            titlebar: None,
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin,
                size: window_size,
            })),
            app_id,
            window_background: WindowBackgroundAppearance::Transparent,
            window_decorations: Some(WindowDecorations::Client),
            focus: true,
            show: true,
            is_resizable: spec.is_resizable,
            is_movable: false,
            inactive_frame_interval: None,
            low_power_frame_interval: None,
            thermal_frame_interval: None,
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn popup_corners_extra_width_matches_visible_fillets() {
        for corners in [PopupCorners::Both, PopupCorners::FlushLeft, PopupCorners::FlushRight] {
            let count = corners.show_left() as u8 + corners.show_right() as u8;
            assert_eq!(corners.extra_width(), count as f32 * CORNER_FILLET_SIZE);
        }
        assert!(PopupCorners::FlushLeft.show_right());
        assert!(!PopupCorners::FlushLeft.show_left());
        assert!(PopupCorners::FlushRight.show_left());
        assert!(!PopupCorners::FlushRight.show_right());
    }

    #[test]
    fn placements_clamp_to_screen_edges_and_select_flush_corner() {
        let (margin, corners) = right_aligned_placement(50.0, 300.0);
        assert_eq!(margin, 0.0);
        assert_eq!(corners, PopupCorners::FlushRight);

        let (margin, corners) = right_aligned_placement(400.0, 300.0);
        assert_eq!(margin, 214.0);
        assert_eq!(corners, PopupCorners::Both);

        let (margin, corners) = left_aligned_placement(20.0, 200.0);
        assert_eq!(margin, 0.0);
        assert_eq!(corners, PopupCorners::FlushLeft);

        let (margin, corners) = left_aligned_placement(300.0, 200.0);
        assert_eq!(margin, 164.0);
        assert_eq!(corners, PopupCorners::Both);
    }
}
