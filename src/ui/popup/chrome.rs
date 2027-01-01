use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{
    div, point, px, relative, size, svg, AnimationExt, App, Bounds, ClickEvent, Div, Font,
    FontWeight, Rgba, TextRun, Window, WindowTextSystem,
};

/// Measures the widest line of `text` using GPUI's real font shaping engine.
pub fn measure_text_width_with_system(
    text: &str,
    font_size: f32,
    font_weight: FontWeight,
    text_system: &WindowTextSystem,
) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let font = Font {
        weight: font_weight,
        ..Default::default()
    };
    text.lines()
        .filter(|line| !line.is_empty())
        .map(|line| {
            let run = TextRun {
                len: line.len(),
                font: font.clone(),
                color: gpui::black().into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let shaped =
                text_system.shape_line(line.to_string().into(), px(font_size), &[run], None);
            f32::from(shaped.width)
        })
        .fold(0.0, f32::max)
}

pub fn measure_text_width(
    text: &str,
    font_size: f32,
    font_weight: FontWeight,
    window: &Window,
) -> f32 {
    measure_text_width_with_system(text, font_size, font_weight, window.text_system())
}

/// Updates the Wayland input region for popups that reserve transparent width for side panels.
pub fn set_input_region_size(
    last: &mut Option<(f32, f32)>,
    width: f32,
    height: f32,
    window: &Window,
) {
    if *last != Some((width, height)) {
        window.set_input_region(Some(&[Bounds::new(
            point(px(0.), px(0.)),
            size(px(width), px(height)),
        )]));
        *last = Some((width, height));
    }
}

/// Standard 1px horizontal divider for popup panels.
pub fn horizontal_divider() -> Div {
    div()
        .h(px(1.))
        .w_full()
        .flex_none()
        .bg(crate::config::text_color_alpha(0x33))
}

/// Standard 1px vertical divider for side-panel popups.
pub fn vertical_divider() -> Div {
    div()
        .w(px(1.))
        .flex_none()
        .bg(crate::config::text_color_alpha(0x33))
}

/// Adds the four corner-only L-bracket borders to a `.relative()` container.
pub fn corner_outline<E: ParentElement>(
    container: E,
    corner_color: Rgba,
    corner_size: f32,
    corner_radius: f32,
) -> E {
    let corner = |top: bool, left: bool| {
        let mut c = div()
            .absolute()
            .w(px(corner_size))
            .h(px(corner_size))
            .border_color(corner_color);
        c = if top {
            c.top_0().border_t_1()
        } else {
            c.bottom_0().border_b_1()
        };
        c = if left {
            c.left_0().border_l_1()
        } else {
            c.right_0().border_r_1()
        };
        match (top, left) {
            (true, true) => c.rounded_tl(px(corner_radius)),
            (true, false) => c.rounded_tr(px(corner_radius)),
            (false, true) => c.rounded_bl(px(corner_radius)),
            (false, false) => c.rounded_br(px(corner_radius)),
        }
    };
    container
        .child(corner(true, true))
        .child(corner(true, false))
        .child(corner(false, true))
        .child(corner(false, false))
}

/// Shared horizontal slider track and thumb used by Power and Sound popups.
pub fn slider_track_and_thumb(pct: f64, fill_color: Rgba, track_width: f32) -> (Div, Div) {
    const TRACK_HEIGHT: f32 = 4.0;
    const THUMB_SIZE: f32 = 18.0;
    let clamped = pct.clamp(0.0, 100.0) as f32;
    let thumb_offset = ((clamped / 100.0) * (track_width.max(1.0) - THUMB_SIZE)).max(0.0);
    let track = div()
        .w_full()
        .h(px(TRACK_HEIGHT))
        .rounded_full()
        .bg(crate::config::text_color_alpha(0x33))
        .overflow_hidden()
        .child(
            div()
                .h_full()
                .w(relative(clamped / 100.0))
                .rounded_full()
                .bg(fill_color),
        );
    let thumb = div()
        .absolute()
        .left(px(thumb_offset))
        .top(px(2.))
        .size(px(THUMB_SIZE))
        .rounded_full()
        .bg(crate::config::text_color())
        .border_1()
        .border_color(crate::config::text_color_alpha(0x40));
    (track, thumb)
}

/// Shared compact header icon button used by Bluetooth, Wi-Fi, and other popup headers.
pub fn header_icon_button(
    id: &'static str,
    icon_path: &'static str,
    icon_size: f32,
    listener: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .size(px(28.))
        .rounded_sm()
        .cursor_pointer()
        .hover(|style| style.bg(crate::config::text_color_alpha(0x1a)))
        .active(|style| style.opacity(0.7))
        .on_click(listener)
        .child(
            svg()
                .path(icon_path)
                .size(px(icon_size))
                .text_color(crate::config::text_color()),
        )
}

pub fn format_elapsed(since: Instant) -> String {
    let secs = since.elapsed().as_secs();
    if secs < 60 {
        format!("{secs}")
    } else if secs < 3600 {
        format!("{}m", secs / 60)
    } else {
        format!("{}h", secs / 3600)
    }
}

/// Shared spinning refresh button with elapsed-seconds counter in the center.
pub fn refresh_button(
    id: &'static str,
    spinning: bool,
    last_updated: Instant,
    listener: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let icon = svg()
        .path("icons/refresh.svg")
        .size(px(22.))
        .text_color(crate::config::text_color());

    let icon_el: gpui::AnyElement = if spinning {
        icon.with_animation(
            (id, 1usize),
            gpui::Animation::new(Duration::from_millis(1800)).repeat(),
            |el, delta| {
                el.with_transformation(gpui::Transformation::rotate(gpui::percentage(delta)))
            },
        )
        .into_any_element()
    } else {
        icon.into_any_element()
    };

    div()
        .id(id)
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .size(px(28.))
        .rounded_sm()
        .cursor_pointer()
        .hover(|style| style.bg(crate::config::text_color_alpha(0x1a)))
        .active(|style| style.opacity(0.7))
        .on_click(listener)
        .child(icon_el)
        .child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(8.))
                .font_weight(FontWeight::BOLD)
                .text_color(crate::config::text_color())
                .child(format_elapsed(last_updated)),
        )
}
