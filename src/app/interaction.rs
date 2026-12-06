use super::*;

pub(super) fn install_viewport(shared: &Shared, viewport: &EventTarget) -> Result<(), JsValue> {
    let app = shared.clone();
    listen(viewport, "pointerdown", move |event: PointerEvent| {
        if event.button() != 0 || over_controls(&event) {
            return;
        }
        let mut app = app.borrow_mut();
        let point = pointer_position(&app, &event);
        let viewport = app.element("viewport").unchecked_into::<HtmlElement>();
        let _ = viewport.focus();
        let _ = viewport.set_pointer_capture(event.pointer_id());
        if app.current().has_3d() && !app.plate_flat && !app.cutout {
            app.drag = Some((
                event.pointer_id(),
                Vec2::new(event.client_x() as f32, event.client_y() as f32),
            ));
        }
        app.touch(point, true);
    })?;
    let app = shared.clone();
    listen(viewport, "pointermove", move |event: PointerEvent| {
        if over_controls(&event) {
            return;
        }
        let mut app = app.borrow_mut();
        if let Some((id, previous)) = app.drag {
            if event.pointer_id() != id {
                return;
            }
            let cursor = Vec2::new(event.client_x() as f32, event.client_y() as f32);
            let offset = cursor - previous;
            app.drag = Some((id, cursor));
            if let Some(scene) = &mut app.scene {
                scene.rotate(offset.x, offset.y);
            }
            app.show_cursor = false;
            app.refresh_scene();
        } else {
            let point = pointer_position(&app, &event);
            app.touch(point, false);
        }
    })?;
    for name in ["pointerup", "pointercancel", "lostpointercapture"] {
        let app = shared.clone();
        listen(viewport, name, move |event: PointerEvent| {
            let mut app = app.borrow_mut();
            if app.drag.is_some_and(|(id, _)| id == event.pointer_id()) {
                app.drag = None;
                if name == "pointerup" {
                    let point = pointer_position(&app, &event);
                    app.touch(point, true);
                }
            }
        })?;
    }
    let app = shared.clone();
    listen(viewport, "pointerleave", move |_: Event| {
        let mut app = app.borrow_mut();
        if app.drag.is_none() && !app.camera_ready {
            app.show_cursor = false;
            app.render_cursor();
        }
    })?;
    let app = shared.clone();
    listen(viewport, "wheel", move |event: WheelEvent| {
        let mut app = app.borrow_mut();
        if !app.current().has_3d() || !app.loaded || app.failed || app.plate_flat || app.cutout {
            return;
        }
        event.prevent_default();
        if let Some(scene) = &mut app.scene {
            scene.zoom((event.delta_y() as f32 * 0.002).clamp(-0.25, 0.25).exp());
        }
        app.refresh_scene();
    })?;
    let app = shared.clone();
    listen(viewport, "keydown", move |event: KeyboardEvent| {
        if event
            .target()
            .and_then(|target| target.dyn_into::<Element>().ok())
            .is_some_and(|element| element.id() != "viewport")
        {
            return;
        }
        let mut app = app.borrow_mut();
        let step = if event.shift_key() { 0.012 } else { 0.036 };
        let delta = match event.key().as_str() {
            "ArrowLeft" => Some(Vec2::new(-step, 0.0)),
            "ArrowRight" => Some(Vec2::new(step, 0.0)),
            "ArrowUp" => Some(Vec2::new(0.0, -step)),
            "ArrowDown" => Some(Vec2::new(0.0, step)),
            _ => None,
        };
        if let Some(delta) = delta {
            let point = app.cursor + delta;
            app.touch(point, true);
        } else {
            match event.key().as_str() {
                "Enter" => app.read_selection(),
                "o" | "O" => app.say(&app.current().outline(app.language)),
                "b" | "B" => app.choose_model(),
                "i" | "I" => app.dialog("info-panel"),
                "h" | "H" => app.reset_view(),
                "?" => app.dialog("keys-panel"),
                "+" | "=" | "-" => {
                    if let Some(scene) = &mut app.scene {
                        scene.zoom(if event.key() == "-" { 1.2 } else { 0.83 });
                    }
                    app.refresh_scene();
                }
                "[" | "]" if !app.current().parts.is_empty() => {
                    let count = app.current().parts.len();
                    let index = if event.key() == "]" {
                        app.part.map_or(0, |index| (index + 1) % count)
                    } else {
                        app.part
                            .map_or(count - 1, |index| (index + count - 1) % count)
                    };
                    if let Some(Some(point)) = app.marker_positions().get(index) {
                        app.cursor = *point;
                        app.show_cursor = true;
                    }
                    app.select_part(Some(index), true);
                }
                "Escape" => {
                    app.show_cursor = false;
                    app.select_part(None, false);
                    app.render_cursor();
                }
                _ => return,
            }
        }
        event.prevent_default();
    })?;
    Ok(())
}

pub(super) fn install_camera(shared: &Shared, button: &EventTarget) -> Result<(), JsValue> {
    let app = shared.clone();
    let on_frame = Closure::<dyn FnMut(js_sys::Float32Array, f64, f32)>::new(
        move |coordinates: js_sys::Float32Array, time, aspect| {
            let mut buffer = [0.0; 126];
            if let Some(values) = buffer.get_mut(..coordinates.length() as usize) {
                coordinates.copy_to(values);
                app.borrow_mut().apply_hand_frame(values, time, aspect);
            }
        },
    );
    let app = shared.clone();
    let on_error =
        Closure::<dyn FnMut(JsValue)>::new(move |error| app.borrow_mut().camera_error(error));

    let app = shared.clone();
    listen(button, "click", move |_: Event| {
        let (token, video) = {
            let mut app = app.borrow_mut();
            app.camera_request += 1;
            app.camera_enabled = !app.camera_enabled;
            app.camera_ready = false;
            app.hand.reset();
            app.hand_grab = false;
            app.hand_visible = false;
            app.show_cursor = false;
            app.render_camera();
            app.render_cursor();
            let video = app.video();
            if !app.camera_enabled {
                stop_hand_tracking(&video);
                app.hidden("camera-status", true);
                return;
            }
            (app.camera_request, video)
        };
        let promise = start_hand_tracking(
            &video,
            on_frame.as_ref().unchecked_ref(),
            on_error.as_ref().unchecked_ref(),
        );
        let app = app.clone();
        spawn_local(async move {
            let result = JsFuture::from(promise).await;
            let mut app = app.borrow_mut();
            if token != app.camera_request {
                return;
            }
            match result {
                Ok(value) if value.as_bool() == Some(true) => {
                    app.camera_ready = true;
                    app.render_camera();
                }
                Err(error) => app.camera_error(error),
                _ => {}
            }
        });
    })
}

fn over_controls(event: &PointerEvent) -> bool {
    event
        .target()
        .and_then(|target| target.dyn_into::<Element>().ok())
        .and_then(|element| element.closest(".view-tools").ok().flatten())
        .is_some()
}

fn pointer_position(app: &App, event: &PointerEvent) -> Vec2 {
    let bounds = app.element("viewport").get_bounding_client_rect();
    Vec2::new(
        ((f64::from(event.client_x()) - bounds.left()) / bounds.width()) as f32,
        ((f64::from(event.client_y()) - bounds.top()) / bounds.height()) as f32,
    )
}

impl App {
    pub(super) fn apply_hand_frame(&mut self, coordinates: &[f32], time: f64, aspect: f32) {
        if !self.camera_enabled {
            return;
        }
        let frame = self.hand.frame(coordinates, time, aspect);
        let visible = frame.is_some();
        let lost = self.hand_visible && !visible;
        let grab = frame.as_ref().is_some_and(|input| input.pinched);
        if self.hand_visible != visible || self.hand_grab != grab {
            self.hand_visible = visible;
            self.hand_grab = grab;
            self.render_camera();
        }
        let Some(mut frame) = frame else {
            if lost {
                self.show_cursor = false;
                self.feedback.clear_contact(&self.window);
                self.render_cursor();
            }
            return;
        };
        let bounds = self.element("viewport").get_bounding_client_rect();
        let stage = Vec2::new(bounds.width() as f32, bounds.height() as f32).max(Vec2::ONE);
        let source_aspect = aspect.max(0.01);
        // Match the CSS video cover crop after interpreting gestures in sensor coordinates.
        let covered = Vec2::new(
            stage.x.max(stage.y / source_aspect),
            stage.y.max(stage.x * source_aspect),
        );
        let center = Vec2::splat(0.5);
        let project = |point: Vec2| (point - center) * (covered / stage) + center;
        frame.landmarks = frame.landmarks.map(project);
        frame.tip = project(frame.tip);
        self.draw_hand(&frame);
        if self.finger != 1 {
            self.finger = 1;
            self.render_readout();
        }
        let turning = frame.orbit != Vec2::ZERO || frame.zoom != 1.0;
        if turning && self.current().has_3d() && !self.plate_flat && !self.cutout {
            if let Some(scene) = &mut self.scene {
                let delta = frame.orbit * covered;
                scene.rotate(delta.x, delta.y);
                scene.zoom(frame.zoom);
            }
            self.refresh_scene();
        }
        if frame.pinched || turning {
            self.cursor = frame.tip.clamp(Vec2::ZERO, Vec2::ONE);
            self.show_cursor = true;
            self.render_cursor();
        } else {
            self.touch(frame.tip, false);
        }
    }

    fn draw_hand(&self, frame: &HandFrame) {
        let mode = self.setting("hand-display");
        let canvas = self
            .element("hand-layer")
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
        let color = if frame.pinched {
            &self.overlay_colors.pinch
        } else {
            &self.overlay_colors.fingertip
        };
        context.set_stroke_style_str(color);
        context.set_fill_style_str(color);
        context.set_line_width(if mode == "glove" { 11.0 } else { 1.5 });
        context.begin_path();
        for (a, b) in BONES.into_iter().filter(|_| mode != "tips") {
            let from = frame.landmarks[a] * scale;
            let to = frame.landmarks[b] * scale;
            context.move_to(from.x.into(), from.y.into());
            context.line_to(to.x.into(), to.y.into());
        }
        context.stroke();
        for (index, point) in frame.landmarks.into_iter().enumerate() {
            if mode == "tips" && ![4, 8, 12, 16, 20].contains(&index) {
                continue;
            }
            let point = point * scale;
            context.begin_path();
            let _ = context.arc(
                point.x.into(),
                point.y.into(),
                2.2,
                0.0,
                std::f64::consts::TAU,
            );
            context.fill();
        }
    }

    fn camera_error(&mut self, error: JsValue) {
        self.camera_enabled = false;
        self.camera_ready = false;
        self.hand.reset();
        self.hand_grab = false;
        self.hand_visible = false;
        self.show_cursor = false;
        self.render_cursor();
        self.render_camera();
        self.hidden("camera-status", false);
        self.text("camera-status", self.language.pick(
            "Camera or hand tracking unavailable. Check camera permission or explore with the pointer and keyboard.",
            "कैमरा या हाथ की पहचान उपलब्ध नहीं है। कैमरा अनुमति जाँचें या पॉइंटर और कीबोर्ड से खोजें।",
        ));
        web_sys::console::warn_1(&error);
    }
}
