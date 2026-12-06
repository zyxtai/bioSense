use super::*;

impl App {
    pub(super) fn marker_positions(&self) -> Vec<Option<Vec2>> {
        if self.cutout {
            return Vec::new();
        }
        if let Some(ratio) = self.diagram_ratio
            && self.plate_flat
        {
            let bounds = self.element("viewport").get_bounding_client_rect();
            let (w, h) = (bounds.width() as f32, bounds.height() as f32);
            let max_size = (Vec2::new(w, h) - Vec2::splat(44.0)).max(Vec2::ONE);
            let width = max_size.x.min(max_size.y * ratio);
            let height = width / ratio;
            let scale = Vec2::new(width / w.max(1.0), height / h.max(1.0));
            return self
                .current()
                .parts
                .iter()
                .map(|part| {
                    let [x, y, _] = part.at?;
                    Some((Vec2::new(x, y) - Vec2::splat(0.5)) * scale + Vec2::splat(0.5))
                })
                .collect();
        }
        self.scene.as_ref().map_or_else(Vec::new, Scene::markers)
    }

    pub(super) fn refresh_scene(&self) {
        self.scene_dirty.set(true);
        self.request_frame();
    }

    pub(super) fn request_frame(&self) {
        if self.frame_requested.replace(true) {
            return;
        }
        let handle = self.handle.clone();
        let callback = Closure::once_into_js(move || {
            if let Some(shared) = handle.upgrade() {
                let mut app = shared.borrow_mut();
                app.frame_requested.set(false);
                app.poll_touch();
                if app.scene_dirty.replace(false) {
                    app.render_frame();
                }
            }
        });
        if self
            .window
            .request_animation_frame(callback.unchecked_ref())
            .is_err()
        {
            self.frame_requested.set(false);
            self.render_frame();
        }
    }

    fn poll_touch(&mut self) {
        let Some(scene) = &self.scene else { return };
        if !self.show_cursor
            || self.hand_grab
            || self.drag.is_some()
            || self.plate_flat
            || self.cutout
        {
            scene.cancel_pick();
            return;
        }
        match scene.poll_pick(self.current()) {
            PickPoll::Idle => {}
            PickPoll::Waiting => self.request_frame(),
            PickPoll::Ready(point, part) => {
                if point.distance_squared(self.cursor) < 0.035_f32.powi(2) {
                    self.select_part(part, true);
                }
                if point != self.cursor {
                    self.pick_touch(false);
                }
            }
        }
    }

    fn render_frame(&self) {
        if let Some(scene) = &self.scene
            && self.current().has_3d()
            && !self.plate_flat
            && !self.cutout
            && self.loaded
            && !self.failed
        {
            scene.draw(self.part);
        }
        self.render_markers();
        self.render_cursor();
    }

    pub(super) fn render_markers(&self) {
        let positions = self.marker_positions();
        let available = self.loaded && !self.failed && positions.iter().any(Option::is_some);
        self.hidden("marker-option", !available);
        let enabled = self
            .element("show-markers")
            .unchecked_into::<HtmlInputElement>()
            .checked();
        self.hidden("markers", !enabled || !available);
        if !available || !enabled {
            return;
        }
        for (index, marker) in self.markers.iter().enumerate() {
            let point = positions.get(index).copied().flatten();
            marker
                .unchecked_ref::<HtmlElement>()
                .set_hidden(point.is_none());
            if let Some(point) = point {
                let _ = marker.set_attribute("style", &point_style(point));
                marker.set_class_name(if self.part == Some(index) {
                    "marker active"
                } else {
                    "marker"
                });
            }
        }
    }

    pub(super) fn render_cursor(&self) {
        self.hidden("cursor", !self.show_cursor);
        if self.show_cursor {
            self.attr("cursor", "style", &point_style(self.cursor));
        }
    }
}

impl App {
    pub(super) fn draw_trail(&self) {
        let mode = self.setting("touch-trail");
        self.hidden("trail-layer", mode == "off" || self.trail.len() < 2);
        if mode == "off" || self.trail.len() < 2 {
            return;
        }
        let canvas = self
            .element("trail-layer")
            .unchecked_into::<HtmlCanvasElement>();
        let width = canvas.client_width().max(1) as u32;
        let height = canvas.client_height().max(1) as u32;
        if canvas.width() != width {
            canvas.set_width(width);
        }
        if canvas.height() != height {
            canvas.set_height(height);
        }
        let Ok(Some(context)) = canvas.get_context("2d") else {
            return;
        };
        let context = context.unchecked_into::<web_sys::CanvasRenderingContext2d>();
        let scale = Vec2::new(width as f32, height as f32);
        context.clear_rect(0.0, 0.0, f64::from(width), f64::from(height));
        context.set_line_width(2.1);
        context.set_stroke_style_str(&self.overlay_colors.trail);
        context.begin_path();
        for (index, point) in self.trail.iter().enumerate() {
            let point = *point * scale;
            if index == 0 {
                context.move_to(point.x.into(), point.y.into());
            } else {
                context.line_to(point.x.into(), point.y.into());
            }
        }
        context.stroke();
    }

    pub(super) fn draw_lens(&self) {
        let canvas = self
            .element("lens-canvas")
            .unchecked_into::<HtmlCanvasElement>();
        let Ok(Some(context)) = canvas.get_context("2d") else {
            return;
        };
        let context = context.unchecked_into::<web_sys::CanvasRenderingContext2d>();
        let value = |id| {
            self.element(id)
                .unchecked_into::<HtmlInputElement>()
                .value_as_number()
        };
        let zoom = value("magnification");
        let light = value("lens-light") / 100.0;
        let blur = ((value("lens-focus") - 48.0).abs() / 12.0).min(4.0);
        context.set_fill_style_str("#0a0b0d");
        context.fill_rect(0.0, 0.0, 380.0, 260.0);
        context.save();
        context.begin_path();
        let _ = context.arc(190.0, 130.0, 119.0, 0.0, std::f64::consts::TAU);
        context.clip();
        let shade = (130.0 + light * 104.0) as u16;
        context.set_fill_style_str(&format!("rgb({shade},{},{})", shade * 3 / 4, shade * 4 / 5));
        context.fill_rect(60.0, 0.0, 260.0, 260.0);
        context.set_filter(&format!("blur({blur}px)"));
        for row in -5..=5 {
            for column in -6..=6 {
                let x = 190.0 + zoom * (f64::from(column) * 21.0 + f64::from(row % 2) * 9.0);
                let y = 130.0 + zoom * f64::from(row) * 16.0;
                context.set_fill_style_str("#b55b79");
                context.set_stroke_style_str("#733a55");
                context.begin_path();
                let _ = context.ellipse(
                    x,
                    y,
                    11.4 * zoom,
                    8.6 * zoom,
                    0.2,
                    0.0,
                    std::f64::consts::TAU,
                );
                context.fill();
                context.stroke();
                context.set_fill_style_str("#733650");
                context.begin_path();
                let _ = context.arc(x + 2.0 * zoom, y, 2.1 * zoom, 0.0, std::f64::consts::TAU);
                context.fill();
            }
        }
        context.restore();
    }
}
