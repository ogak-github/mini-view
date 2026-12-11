mod gallery;
mod help;
mod zoom;

use std::path::{Path, PathBuf};

use gpui::{
    AnyElement, App, Bounds, Context, CursorStyle, Decorations, ElementId, FocusHandle, Hsla,
    ImageSource, ImgResourceLoader, KeyBinding, MouseButton, MouseDownEvent, MouseMoveEvent,
    ObjectFit, PinchEvent, Pixels, Point, ResizeEdge, Resource, ScrollDelta, ScrollEvent,
    SharedString, Tiling, TitlebarOptions, Window, WindowBounds, WindowControlArea,
    WindowDecorations, WindowOptions, actions, div, img, prelude::*, px, rgb, size,
};
use zoom::{Vec2, Zoom};

actions!(
    mini_view,
    [
        Quit,
        Dismiss,
        NextImage,
        PrevImage,
        ZoomIn,
        ZoomOut,
        ZoomFit,
        ZoomActual,
        ToggleHelp,
    ]
);

const TITLEBAR_HEIGHT: f32 = 34.;
const TITLEBAR_BG: u32 = 0x161616;
const VIEWER_BG: u32 = 0x1e1e1e;
const BORDER: u32 = 0x2a2a2a;
const TEXT: u32 = 0xcccccc;
const MUTED_TEXT: u32 = 0x888888;
const BUTTON_HOVER_BG: u32 = 0x333333;
const CLOSE_HOVER_BG: u32 = 0xc42b1c;
/// Thickness of the invisible grab strip along each window edge.
const RESIZE_EDGE: f32 = 6.;
/// Size of the square grab area in each window corner.
const RESIZE_CORNER: f32 = 12.;
/// Touchpad scroll distance (px) that counts as one wheel notch when Ctrl-zooming.
const PIXELS_PER_ZOOM_STEP: f32 = 40.;

struct Viewer {
    /// Images in the opened file's folder, in browsing order. Starts as just the opened
    /// file and is filled in by a background directory scan after the first paint.
    images: Vec<PathBuf>,
    index: usize,
    title: SharedString,
    focus_handle: FocusHandle,
    /// Set on titlebar mouse-down; the actual move starts on the first mouse-move,
    /// so a plain click or double-click isn't swallowed by the compositor's move grab.
    should_move: bool,
    zoom: Zoom,
    /// Natural size of the current image in logical px (at 100%), once it has loaded.
    image_size: Option<Vec2>,
    /// Active left-button pan drag.
    drag: Option<PanDrag>,
    show_help: bool,
}

#[derive(Clone, Copy)]
struct PanDrag {
    start_mouse: Point<Pixels>,
    start_pan: Vec2,
}

impl Viewer {
    fn new(path: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Scan the folder off the main thread so a huge directory can't delay first paint.
        let scan_path = path.clone();
        let scan = cx
            .background_executor()
            .spawn(async move { gallery::sibling_images(&scan_path) });
        cx.spawn(async move |this, cx| {
            let (images, index) = scan.await;
            this.update(cx, |this, cx| {
                this.images = images;
                this.index = index;
                cx.notify();
            })
            .ok();
        })
        .detach();

        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);

        Self {
            title: file_title(&path),
            images: vec![path],
            index: 0,
            focus_handle,
            should_move: false,
            zoom: Zoom::default(),
            image_size: None,
            drag: None,
            show_help: false,
        }
    }

    fn current_path(&self) -> &Path {
        &self.images[self.index]
    }

    fn next_image(&mut self, _: &NextImage, window: &mut Window, cx: &mut Context<Self>) {
        self.step(1, window, cx);
    }

    fn prev_image(&mut self, _: &PrevImage, window: &mut Window, cx: &mut Context<Self>) {
        self.step(-1, window, cx);
    }

    /// Moves `delta` images forward/back, wrapping around at either end of the folder.
    fn step(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        let len = self.images.len();
        if len < 2 {
            return;
        }
        self.index = (self.index as isize + delta).rem_euclid(len as isize) as usize;
        self.title = file_title(self.current_path());
        window.set_window_title(&self.title);
        self.zoom.reset();
        self.image_size = None;
        self.drag = None;
        cx.notify();
    }

    fn zoom_by(&mut self, factor: f32, anchor: Vec2, window: &Window, cx: &mut Context<Self>) {
        let Some(image) = self.image_size else {
            return;
        };
        self.zoom
            .zoom_by(factor, anchor, image, viewport_size(window));
        cx.notify();
    }

    fn zoom_in(&mut self, _: &ZoomIn, window: &mut Window, cx: &mut Context<Self>) {
        self.zoom_by(zoom::STEP, Vec2::ZERO, window, cx);
    }

    fn zoom_out(&mut self, _: &ZoomOut, window: &mut Window, cx: &mut Context<Self>) {
        self.zoom_by(1. / zoom::STEP, Vec2::ZERO, window, cx);
    }

    fn zoom_fit(&mut self, _: &ZoomFit, _window: &mut Window, cx: &mut Context<Self>) {
        self.zoom.reset();
        cx.notify();
    }

    fn zoom_actual(&mut self, _: &ZoomActual, window: &mut Window, cx: &mut Context<Self>) {
        let Some(image) = self.image_size else {
            return;
        };
        self.zoom
            .set_scale(1., Vec2::ZERO, image, viewport_size(window));
        cx.notify();
    }

    /// Double-click: fit -> 100% at the cursor (2x for images that already fit at 100%),
    /// anything else -> back to fit.
    fn toggle_actual_size(&mut self, anchor: Vec2, window: &Window, cx: &mut Context<Self>) {
        let Some(image) = self.image_size else {
            return;
        };
        let viewport = viewport_size(window);
        if self.zoom.is_fit() {
            let target = if zoom::fit_scale(image, viewport) < 1. {
                1.
            } else {
                2.
            };
            self.zoom.set_scale(target, anchor, image, viewport);
        } else {
            self.zoom.reset();
        }
        cx.notify();
    }

    fn toggle_help(&mut self, _: &ToggleHelp, _window: &mut Window, cx: &mut Context<Self>) {
        self.show_help = !self.show_help;
        cx.notify();
    }

    fn dismiss(&mut self, _: &Dismiss, _window: &mut Window, cx: &mut Context<Self>) {
        if self.show_help {
            self.show_help = false;
            cx.notify();
        } else {
            cx.quit();
        }
    }

    fn on_scroll(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let anchor = viewport_anchor(event.position, window);
        match event.delta {
            // Mouse wheel notches always zoom.
            ScrollDelta::Lines(delta) => {
                self.zoom_by(zoom::STEP.powf(delta.y), anchor, window, cx);
            }
            // Touchpad: Ctrl zooms, otherwise two-finger scroll pans.
            ScrollDelta::Pixels(delta) if event.modifiers.control => {
                let notches = f32::from(delta.y) / PIXELS_PER_ZOOM_STEP;
                self.zoom_by(zoom::STEP.powf(notches), anchor, window, cx);
            }
            ScrollDelta::Pixels(delta) => {
                let Some(image) = self.image_size else {
                    return;
                };
                self.zoom.pan_by(
                    Vec2::new(f32::from(delta.x), f32::from(delta.y)),
                    image,
                    viewport_size(window),
                );
                cx.notify();
            }
        }
    }

    fn on_pinch(&mut self, event: &PinchEvent, window: &mut Window, cx: &mut Context<Self>) {
        let anchor = viewport_anchor(event.position, window);
        self.zoom_by(1. + event.delta, anchor, window, cx);
    }

    fn on_viewport_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.click_count >= 2 {
            self.drag = None;
            let anchor = viewport_anchor(event.position, window);
            self.toggle_actual_size(anchor, window, cx);
        } else if !self.zoom.is_fit() {
            self.drag = Some(PanDrag {
                start_mouse: event.position,
                start_pan: self.zoom.pan(),
            });
            cx.notify();
        }
    }

    fn on_viewport_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(drag) = self.drag else {
            return;
        };
        // The button can be released outside the viewport; end the drag on the next move.
        let (Some(MouseButton::Left), Some(image)) = (event.pressed_button, self.image_size)
        else {
            self.drag = None;
            cx.notify();
            return;
        };
        let pan = Vec2::new(
            drag.start_pan.x + f32::from(event.position.x - drag.start_mouse.x),
            drag.start_pan.y + f32::from(event.position.y - drag.start_mouse.y),
        );
        self.zoom.set_pan(pan, image, viewport_size(window));
        cx.notify();
    }

    fn render_image(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let source = Resource::from(self.current_path().to_path_buf());
        match window.use_asset::<ImgResourceLoader>(&source, cx) {
            Some(Ok(image)) => {
                let pixels = image.size(0);
                let scale_factor = window.scale_factor();
                let natural = Vec2::new(
                    pixels.width.0 as f32 / scale_factor,
                    pixels.height.0 as f32 / scale_factor,
                );
                let viewport = viewport_size(window);
                self.image_size = Some(natural);
                // Re-clamp in case the window was resized since the last pan.
                self.zoom.set_pan(self.zoom.pan(), natural, viewport);
                let layout = self.zoom.layout(natural, viewport);

                img(ImageSource::Render(image))
                    .absolute()
                    .left(px(layout.origin.x))
                    .top(px(layout.origin.y))
                    .w(px(layout.size.x))
                    .h(px(layout.size.y))
                    .object_fit(ObjectFit::Fill)
                    .into_any_element()
            }
            Some(Err(_)) => {
                self.image_size = None;
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child("Failed to load image")
                    .into_any_element()
            }
            // Still decoding; GPUI re-renders this view once the asset is ready.
            None => {
                self.image_size = None;
                div().into_any_element()
            }
        }
    }

    fn render_titlebar(
        &self,
        zoom_label: Option<SharedString>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let maximized = window.is_maximized();

        div()
            .id("titlebar")
            .flex()
            .flex_row()
            .flex_none()
            .items_center()
            .h(px(TITLEBAR_HEIGHT))
            .w_full()
            .pl_3()
            .bg(rgb(TITLEBAR_BG))
            .border_b_1()
            .border_color(rgb(BORDER))
            .window_control_area(WindowControlArea::Drag)
            // We draw our own decorations, so dragging/double-click/right-click on the
            // empty titlebar area must be forwarded to the compositor by hand.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, _cx| {
                    if event.click_count >= 2 {
                        this.should_move = false;
                        window.zoom_window();
                    } else {
                        this.should_move = true;
                    }
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _window, _cx| this.should_move = false),
            )
            .on_mouse_down_out(cx.listener(|this, _, _window, _cx| this.should_move = false))
            .on_mouse_move(cx.listener(|this, _, window, _cx| {
                if this.should_move {
                    this.should_move = false;
                    window.start_window_move();
                }
            }))
            .on_mouse_down(MouseButton::Right, |event, window, _cx| {
                window.show_window_menu(event.position);
            })
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .items_center()
                    .text_sm()
                    .child(
                        div()
                            .min_w_0()
                            .text_color(rgb(TEXT))
                            .truncate()
                            .child(self.title.clone()),
                    )
                    .when_some(zoom_label, |row, label| {
                        row.child(
                            div()
                                .flex_none()
                                .text_color(rgb(MUTED_TEXT))
                                .child(label),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_none()
                    .h_full()
                    .child(
                        titlebar_button("help", rgb(BUTTON_HOVER_BG).into(), help_icon()).on_click(
                            cx.listener(|this, _, _window, cx| {
                                this.show_help = !this.show_help;
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        titlebar_button("minimize", rgb(BUTTON_HOVER_BG).into(), minimize_icon())
                            .window_control_area(WindowControlArea::Min)
                            .on_click(|_, window, _cx| window.minimize_window()),
                    )
                    .child(
                        titlebar_button(
                            "maximize",
                            rgb(BUTTON_HOVER_BG).into(),
                            if maximized {
                                restore_icon()
                            } else {
                                maximize_icon()
                            },
                        )
                        .window_control_area(WindowControlArea::Max)
                        .on_click(|_, window, _cx| window.zoom_window()),
                    )
                    .child(
                        titlebar_button("close", rgb(CLOSE_HOVER_BG).into(), close_icon())
                            .window_control_area(WindowControlArea::Close)
                            .on_click(|_, window, _cx| window.remove_window()),
                    ),
            )
    }
}

impl Render for Viewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Server-side decorations (e.g. some KDE setups) already handle resizing.
        let resize_tiling = match window.window_decorations() {
            Decorations::Client { tiling } if !window.is_maximized() => Some(tiling),
            _ => None,
        };

        // Render the image first: it records the natural size the zoom label needs.
        let image = self.render_image(window, cx);
        let zoom_label = self.image_size.map(|natural| {
            let scale = self.zoom.scale(natural, viewport_size(window));
            SharedString::from(format!("{:.0}%", scale * 100.))
        });
        let viewport_cursor = if self.drag.is_some() {
            CursorStyle::ClosedHand
        } else if self.zoom.is_fit() {
            CursorStyle::Arrow
        } else {
            CursorStyle::OpenHand
        };

        div()
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::next_image))
            .on_action(cx.listener(Self::prev_image))
            .on_action(cx.listener(Self::zoom_in))
            .on_action(cx.listener(Self::zoom_out))
            .on_action(cx.listener(Self::zoom_fit))
            .on_action(cx.listener(Self::zoom_actual))
            .on_action(cx.listener(Self::toggle_help))
            .on_action(cx.listener(Self::dismiss))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(VIEWER_BG))
            .text_color(rgb(TEXT))
            .child(self.render_titlebar(zoom_label, window, cx))
            .child(
                div()
                    .id("viewport")
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .cursor(viewport_cursor)
                    .on_scroll(cx.listener(Self::on_scroll))
                    .on_pinch(cx.listener(Self::on_pinch))
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::on_viewport_mouse_down))
                    .on_mouse_move(cx.listener(Self::on_viewport_mouse_move))
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, _, _window, cx| {
                            if this.drag.take().is_some() {
                                cx.notify();
                            }
                        }),
                    )
                    .child(image)
                    .when(self.show_help, |viewport| {
                        viewport.child(help::overlay(cx.listener(|this, _, _window, cx| {
                            this.show_help = false;
                            cx.notify();
                        })))
                    }),
            )
            // Painted last so the grab strips sit above the titlebar and image.
            .when_some(resize_tiling, |root, tiling| {
                root.children(resize_handles(tiling))
            })
    }
}

/// Invisible strips along the window edges/corners that hand an interactive resize to
/// the compositor. Edges that are tiled (snapped to a screen edge) get no handle.
fn resize_handles(tiling: Tiling) -> Vec<gpui::Div> {
    let edge = px(RESIZE_EDGE);
    let corner = px(RESIZE_CORNER);
    let mut handles = Vec::new();

    let handle = |resize: ResizeEdge, cursor: CursorStyle| {
        div().absolute().occlude().cursor(cursor).on_mouse_down(
            MouseButton::Left,
            move |_, window, cx| {
                cx.stop_propagation();
                window.start_window_resize(resize);
            },
        )
    };

    if !tiling.top {
        handles.push(
            handle(ResizeEdge::Top, CursorStyle::ResizeUpDown)
                .top_0()
                .left(corner)
                .right(corner)
                .h(edge),
        );
    }
    if !tiling.bottom {
        handles.push(
            handle(ResizeEdge::Bottom, CursorStyle::ResizeUpDown)
                .bottom_0()
                .left(corner)
                .right(corner)
                .h(edge),
        );
    }
    if !tiling.left {
        handles.push(
            handle(ResizeEdge::Left, CursorStyle::ResizeLeftRight)
                .left_0()
                .top(corner)
                .bottom(corner)
                .w(edge),
        );
    }
    if !tiling.right {
        handles.push(
            handle(ResizeEdge::Right, CursorStyle::ResizeLeftRight)
                .right_0()
                .top(corner)
                .bottom(corner)
                .w(edge),
        );
    }
    if !(tiling.top || tiling.left) {
        handles.push(
            handle(ResizeEdge::TopLeft, CursorStyle::ResizeUpLeftDownRight)
                .top_0()
                .left_0()
                .size(corner),
        );
    }
    if !(tiling.top || tiling.right) {
        handles.push(
            handle(ResizeEdge::TopRight, CursorStyle::ResizeUpRightDownLeft)
                .top_0()
                .right_0()
                .size(corner),
        );
    }
    if !(tiling.bottom || tiling.left) {
        handles.push(
            handle(ResizeEdge::BottomLeft, CursorStyle::ResizeUpRightDownLeft)
                .bottom_0()
                .left_0()
                .size(corner),
        );
    }
    if !(tiling.bottom || tiling.right) {
        handles.push(
            handle(ResizeEdge::BottomRight, CursorStyle::ResizeUpLeftDownRight)
                .bottom_0()
                .right_0()
                .size(corner),
        );
    }

    handles
}

fn titlebar_button(
    id: impl Into<ElementId>,
    hover_bg: Hsla,
    icon: AnyElement,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .w(px(46.))
        .h_full()
        .hover(move |style| style.bg(hover_bg))
        // Keep the click on the button from also starting a window drag.
        .on_mouse_down(MouseButton::Left, |_, _window, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Right, |_, _window, cx| cx.stop_propagation())
        .child(icon)
}

// Icons are drawn with plain divs so they don't depend on font glyph coverage
// or an asset pipeline.
fn minimize_icon() -> AnyElement {
    div().w(px(10.)).h(px(1.)).bg(rgb(TEXT)).into_any_element()
}

fn maximize_icon() -> AnyElement {
    div()
        .size(px(10.))
        .border_1()
        .border_color(rgb(TEXT))
        .into_any_element()
}

fn restore_icon() -> AnyElement {
    div()
        .relative()
        .size(px(10.))
        .child(
            div()
                .absolute()
                .top(px(0.))
                .right(px(0.))
                .size(px(8.))
                .border_1()
                .border_color(rgb(TEXT)),
        )
        .child(
            div()
                .absolute()
                .bottom(px(0.))
                .left(px(0.))
                .size(px(8.))
                .border_1()
                .border_color(rgb(TEXT))
                .bg(rgb(TITLEBAR_BG)),
        )
        .into_any_element()
}

fn close_icon() -> AnyElement {
    div()
        .text_size(px(14.))
        .line_height(px(14.))
        .child("✕")
        .into_any_element()
}

fn help_icon() -> AnyElement {
    div()
        .text_size(px(14.))
        .line_height(px(14.))
        .child("?")
        .into_any_element()
}

/// Size of the image area below the titlebar, in logical px.
fn viewport_size(window: &Window) -> Vec2 {
    let size = window.viewport_size();
    Vec2::new(
        f32::from(size.width),
        (f32::from(size.height) - TITLEBAR_HEIGHT).max(0.),
    )
}

/// Converts a window position into an offset from the viewport center (what `Zoom` expects).
fn viewport_anchor(position: Point<Pixels>, window: &Window) -> Vec2 {
    let viewport = viewport_size(window);
    Vec2::new(
        f32::from(position.x) - viewport.x / 2.,
        f32::from(position.y) - TITLEBAR_HEIGHT - viewport.y / 2.,
    )
}

fn file_title(path: &Path) -> SharedString {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Mini View".to_string())
        .into()
}

fn main() {
    let Some(path) = std::env::args_os().nth(1).map(PathBuf::from) else {
        eprintln!("Usage: mini-view <image-path>");
        std::process::exit(1);
    };

    let title = file_title(&path);

    gpui_platform::application().run(move |cx: &mut App| {
        cx.on_action(|_: &Quit, cx| cx.quit());
        // Keep in sync with `help::SHORTCUTS`.
        cx.bind_keys([
            KeyBinding::new("escape", Dismiss, None),
            KeyBinding::new("q", Quit, None),
            KeyBinding::new("right", NextImage, None),
            KeyBinding::new("left", PrevImage, None),
            KeyBinding::new("+", ZoomIn, None),
            KeyBinding::new("=", ZoomIn, None),
            KeyBinding::new("shift-=", ZoomIn, None),
            KeyBinding::new("-", ZoomOut, None),
            KeyBinding::new("0", ZoomFit, None),
            KeyBinding::new("1", ZoomActual, None),
            KeyBinding::new("f1", ToggleHelp, None),
            KeyBinding::new("?", ToggleHelp, None),
            KeyBinding::new("shift-/", ToggleHelp, None),
        ]);

        // Linux doesn't quit automatically when the last window closes.
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let bounds = Bounds::centered(None, size(px(1024.), px(768.)), cx);
        cx.open_window(
            WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some(title.clone()),
                    ..Default::default()
                }),
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                // The app renders its own titlebar (title + window controls).
                window_decorations: Some(WindowDecorations::Client),
                // Must match the installed `mini-view.desktop` so the compositor
                // associates the window with the app (dock icon, name).
                app_id: Some("mini-view".into()),
                ..Default::default()
            },
            |window, cx| {
                cx.new(|cx| {
                    // Re-render on maximize/restore so the maximize icon stays in sync.
                    cx.observe_window_bounds(window, |_, _, cx| cx.notify())
                        .detach();

                    Viewer::new(path, window, cx)
                })
            },
        )
        .detach_and_log_err(cx);

        cx.activate(true);
    });
}
