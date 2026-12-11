//! Zoom/pan math for the image viewport, kept free of GPUI types so it can be unit-tested.
//!
//! Coordinates are logical pixels. "Scale 1.0" means 100%: one image pixel per device pixel,
//! so callers pass the image's natural size already divided by the window scale factor.
//! Anchors and pan offsets are measured from the center of the viewport.

pub const MAX_SCALE: f32 = 20.;
/// Zoom factor applied per mouse-wheel notch (and per +/- key press).
pub const STEP: f32 = 1.15;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec2 {
    pub const ZERO: Self = Self { x: 0., y: 0. };

    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

/// Where and how big to draw the image, relative to the viewport's top-left corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    pub origin: Vec2,
    pub size: Vec2,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Zoom {
    /// `None` = fit to the viewport, which keeps following window resizes.
    scale: Option<f32>,
    /// Offset of the image center from the viewport center.
    pan: Vec2,
}

/// Largest scale that shows the whole image, never enlarging past 100%.
pub fn fit_scale(image: Vec2, viewport: Vec2) -> f32 {
    if image.x <= 0. || image.y <= 0. || viewport.x <= 0. || viewport.y <= 0. {
        return 1.;
    }
    (viewport.x / image.x).min(viewport.y / image.y).min(1.)
}

impl Zoom {
    pub fn is_fit(&self) -> bool {
        self.scale.is_none()
    }

    pub fn pan(&self) -> Vec2 {
        self.pan
    }

    pub fn scale(&self, image: Vec2, viewport: Vec2) -> f32 {
        self.scale.unwrap_or_else(|| fit_scale(image, viewport))
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Multiplies the current scale by `factor`, keeping the image point under `anchor` fixed.
    pub fn zoom_by(&mut self, factor: f32, anchor: Vec2, image: Vec2, viewport: Vec2) {
        let target = self.scale(image, viewport) * factor;
        self.set_scale(target, anchor, image, viewport);
    }

    /// Jumps to `target` scale (clamped to fit..=MAX_SCALE), keeping the image point under
    /// `anchor` fixed. Reaching the fit scale switches back to fit mode.
    pub fn set_scale(&mut self, target: f32, anchor: Vec2, image: Vec2, viewport: Vec2) {
        if !target.is_finite() {
            return;
        }
        let fit = fit_scale(image, viewport);
        let target = target.clamp(fit, MAX_SCALE.max(fit));
        if target <= fit * 1.001 {
            self.reset();
            return;
        }

        let ratio = target / self.scale(image, viewport);
        self.pan = Vec2::new(
            anchor.x - (anchor.x - self.pan.x) * ratio,
            anchor.y - (anchor.y - self.pan.y) * ratio,
        );
        self.scale = Some(target);
        self.clamp_pan(image, viewport);
    }

    pub fn pan_by(&mut self, delta: Vec2, image: Vec2, viewport: Vec2) {
        let pan = Vec2::new(self.pan.x + delta.x, self.pan.y + delta.y);
        self.set_pan(pan, image, viewport);
    }

    pub fn set_pan(&mut self, pan: Vec2, image: Vec2, viewport: Vec2) {
        self.pan = pan;
        self.clamp_pan(image, viewport);
    }

    pub fn layout(&self, image: Vec2, viewport: Vec2) -> Layout {
        let scale = self.scale(image, viewport);
        let size = Vec2::new(image.x * scale, image.y * scale);
        Layout {
            origin: Vec2::new(
                (viewport.x - size.x) / 2. + self.pan.x,
                (viewport.y - size.y) / 2. + self.pan.y,
            ),
            size,
        }
    }

    /// Keeps the image covering the viewport on axes where it's larger, and centered on
    /// axes where it's smaller, so it can't be dragged off into empty space.
    fn clamp_pan(&mut self, image: Vec2, viewport: Vec2) {
        let scale = self.scale(image, viewport);
        let limit_x = ((image.x * scale - viewport.x) / 2.).max(0.);
        let limit_y = ((image.y * scale - viewport.y) / 2.).max(0.);
        self.pan = Vec2::new(
            self.pan.x.clamp(-limit_x, limit_x),
            self.pan.y.clamp(-limit_y, limit_y),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEW: Vec2 = Vec2 { x: 1000., y: 500. };
    const BIG: Vec2 = Vec2 { x: 4000., y: 1000. };

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn fit_scale_shrinks_big_images_but_never_enlarges_small_ones() {
        assert!(close(fit_scale(BIG, VIEW), 0.25));
        assert!(close(fit_scale(Vec2::new(100., 100.), VIEW), 1.));
    }

    #[test]
    fn fit_layout_centers_the_image() {
        let layout = Zoom::default().layout(BIG, VIEW);
        assert_eq!(layout.size, Vec2::new(1000., 250.));
        assert_eq!(layout.origin, Vec2::new(0., 125.));
    }

    #[test]
    fn zooming_keeps_the_point_under_the_anchor_fixed() {
        let mut zoom = Zoom::default();
        let anchor = Vec2::new(200., 50.);
        // Image-space point under the anchor before zooming.
        let before = zoom.layout(BIG, VIEW);
        let scale_before = zoom.scale(BIG, VIEW);
        let screen = Vec2::new(VIEW.x / 2. + anchor.x, VIEW.y / 2. + anchor.y);
        let image_point_x = (screen.x - before.origin.x) / scale_before;
        let image_point_y = (screen.y - before.origin.y) / scale_before;

        zoom.zoom_by(2., anchor, BIG, VIEW);

        let after = zoom.layout(BIG, VIEW);
        let scale_after = zoom.scale(BIG, VIEW);
        assert!(close(scale_after, 0.5));
        assert!(close(after.origin.x + image_point_x * scale_after, screen.x));
        assert!(close(after.origin.y + image_point_y * scale_after, screen.y));
    }

    #[test]
    fn zooming_out_past_fit_snaps_back_to_fit_mode() {
        let mut zoom = Zoom::default();
        zoom.set_scale(1., Vec2::new(300., 0.), BIG, VIEW);
        assert!(!zoom.is_fit());

        zoom.zoom_by(0.01, Vec2::ZERO, BIG, VIEW);
        assert!(zoom.is_fit());
        assert_eq!(zoom.pan(), Vec2::ZERO);
    }

    #[test]
    fn scale_is_capped() {
        let mut zoom = Zoom::default();
        zoom.set_scale(1000., Vec2::ZERO, BIG, VIEW);
        assert!(close(zoom.scale(BIG, VIEW), MAX_SCALE));
    }

    #[test]
    fn pan_is_clamped_to_the_image_edges() {
        let mut zoom = Zoom::default();
        zoom.set_scale(1., Vec2::ZERO, BIG, VIEW); // image is 4000x1000 in a 1000x500 view
        zoom.pan_by(Vec2::new(99_999., -99_999.), BIG, VIEW);
        assert_eq!(zoom.pan(), Vec2::new(1500., -250.));
    }

    #[test]
    fn pan_is_locked_on_axes_where_the_image_fits() {
        let wide = Vec2::new(4000., 100.);
        let mut zoom = Zoom::default();
        zoom.set_scale(1., Vec2::ZERO, wide, VIEW);
        zoom.pan_by(Vec2::new(100., 100.), wide, VIEW);
        assert_eq!(zoom.pan(), Vec2::new(100., 0.));
    }
}
