//! The shortcuts help overlay.

use gpui::{
    App, MouseButton, MouseDownEvent, Window, div, hsla, prelude::*, px, rgb,
};

/// Single source of truth for the help overlay. Keep in sync with the key bindings
/// and mouse handlers in `main.rs`.
pub const SHORTCUTS: &[(&str, &str)] = &[
    ("← / →", "Previous / next image"),
    ("Mouse wheel", "Zoom at cursor"),
    ("Ctrl + scroll", "Zoom"),
    ("Pinch", "Zoom (touchpad)"),
    ("Two-finger scroll", "Pan (when zoomed in)"),
    ("Drag", "Pan (when zoomed in)"),
    ("Double-click", "Toggle fit / 100%"),
    ("+ / −", "Zoom in / out"),
    ("0", "Fit to window"),
    ("1", "Actual size (100%)"),
    ("F1 / ?", "Show / hide this help"),
    ("Esc", "Close help, or quit"),
    ("Q", "Quit"),
];

/// Dimmed backdrop with a centered card listing [`SHORTCUTS`]. Clicking the backdrop
/// calls `on_dismiss`; clicks on the card itself are swallowed.
pub fn overlay(
    on_dismiss: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id("help-backdrop")
        .absolute()
        .inset_0()
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .bg(hsla(0., 0., 0., 0.6))
        .on_mouse_down(MouseButton::Left, on_dismiss)
        .child(
            div()
                .id("help-card")
                .flex()
                .flex_col()
                .gap_3()
                .p_6()
                .rounded(px(10.))
                .bg(rgb(0x252525))
                .border_1()
                .border_color(rgb(0x3a3a3a))
                .shadow_lg()
                .on_mouse_down(MouseButton::Left, |_, _window, cx| cx.stop_propagation())
                .child(
                    div()
                        .text_base()
                        .text_color(rgb(0xeeeeee))
                        .child("Shortcuts"),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1p5()
                        .text_sm()
                        .children(SHORTCUTS.iter().map(|(keys, action)| {
                            div()
                                .flex()
                                .flex_row()
                                .gap_8()
                                .child(
                                    div()
                                        .w(px(140.))
                                        .flex_none()
                                        .text_color(rgb(0xffffff))
                                        .child(*keys),
                                )
                                .child(div().text_color(rgb(0xaaaaaa)).child(*action))
                        })),
                )
                .child(
                    div()
                        .pt_1()
                        .text_xs()
                        .text_color(rgb(0x777777))
                        .child("Press F1, ? or Esc to close"),
                ),
        )
}
