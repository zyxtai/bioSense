use crate::{
    catalog::{self, Entry, Language},
    feedback::{self, Feedback},
    hand::{BONES, HandControl, HandFrame},
    maker::{self, Project},
    model::Model,
    offline,
    plate::{self, Plate},
    procedural,
    scene::Scene,
};
use glam::Vec2;
use std::{
    cell::RefCell,
    collections::{HashSet, VecDeque},
    rc::Rc,
};
use wasm_bindgen::{JsCast, JsValue, prelude::*};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{
    Document, Element, Event, EventTarget, HtmlCanvasElement, HtmlElement, HtmlInputElement,
    HtmlVideoElement, KeyboardEvent, PointerEvent, Response, WheelEvent, Window,
};

#[wasm_bindgen(module = "/web/hand-tracking.js")]
extern "C" {
    #[wasm_bindgen(js_name = startHandTracking)]
    fn start_hand_tracking(
        video: &HtmlVideoElement,
        frame: &js_sys::Function,
        error: &js_sys::Function,
    ) -> js_sys::Promise;
    #[wasm_bindgen(js_name = stopHandTracking)]
    fn stop_hand_tracking(video: &HtmlVideoElement);
}

type Shared = Rc<RefCell<App>>;

struct App {
    window: Window,
    document: Document,
    entries: Vec<Entry>,
    language: Language,
    entry: usize,
    part: Option<usize>,
    scene: Option<Scene>,
    feedback: Feedback,
    request: u64,
    loaded: bool,
    failed: bool,
    diagram_ratio: Option<f32>,
    plate_art: Option<(String, Vec<u8>)>,
    plate_flat: bool,
    cutout: bool,
    drag: Option<(i32, Vec2)>,
    cursor: Vec2,
    show_cursor: bool,
    last_touch: f64,
    camera_request: u64,
    camera_enabled: bool,
    camera_ready: bool,
    hand_visible: bool,
    hand: HandControl,
    hand_grab: bool,
    visited: HashSet<usize>,
    auto_rotate: bool,
    trail: VecDeque<Vec2>,
    glove: Option<Scene>,
    glove_loading: bool,
    finger: usize,
    projects: Vec<Project>,
    maker_selected: Option<usize>,
}

pub fn start() -> Result<(), JsValue> {
    let window = web_sys::window().ok_or("Window is unavailable")?;
    let document = window.document().ok_or("Document is unavailable")?;
    let mut entries = catalog::entries().map_err(|error| error.to_string())?;
    let projects: Vec<Project> = window
        .local_storage()
        .ok()
        .flatten()
        .and_then(|storage| storage.get_item("praya-made-models").ok().flatten())
        .and_then(|value| serde_json::from_str(&value).ok())
        .unwrap_or_default();
    entries.extend(projects.iter().map(Project::entry));
    let language = window
        .local_storage()
        .ok()
        .flatten()
        .and_then(|storage| storage.get_item("praya-language").ok().flatten())
        .filter(|value| value == "hi")
        .map_or(Language::English, |_| Language::Hindi);
    let canvas = document
        .get_element_by_id("canvas")
        .ok_or("Missing viewer canvas")?
        .dyn_into::<HtmlCanvasElement>()?;
    let scene = Scene::new(canvas)
        .map_err(|error| web_sys::console::warn_1(&error))
        .ok();
    let initial = window
        .location()
        .hash()
        .ok()
        .and_then(|hash| {
            entries
                .iter()
                .position(|item| item.id == hash.trim_start_matches('#'))
        })
        .unwrap_or(0);
    offline::register(&window);
    let app = Rc::new(RefCell::new(App {
        window,
        document,
        entries,
        language,
        entry: initial,
        part: None,
        scene,
        feedback: Feedback::default(),
        request: 0,
        loaded: false,
        failed: false,
        diagram_ratio: None,
        plate_art: None,
        plate_flat: false,
        cutout: false,
        drag: None,
        cursor: Vec2::splat(0.5),
        show_cursor: false,
        last_touch: 0.0,
        camera_request: 0,
        camera_enabled: false,
        camera_ready: false,
        hand_visible: false,
        hand: HandControl::default(),
        hand_grab: false,
        visited: HashSet::new(),
        auto_rotate: false,
        trail: VecDeque::new(),
        glove: None,
        glove_loading: false,
        finger: 1,
        projects,
        maker_selected: None,
    }));
    install_events(&app)?;
    app.borrow_mut().restore_settings();
    app.borrow().localize();
    open_entry(&app, initial);
    Ok(())
}

impl App {
    fn element(&self, id: &str) -> Element {
        self.document.get_element_by_id(id).expect(id)
    }

    fn video(&self) -> HtmlVideoElement {
        self.element("camera-video").unchecked_into()
    }

    fn text(&self, id: &str, value: &str) {
        self.element(id).set_text_content(Some(value));
    }

    fn attr(&self, id: &str, attr: &str, value: &str) {
        let _ = self.element(id).set_attribute(attr, value);
    }

    fn hidden(&self, id: &str, hide: bool) {
        self.element(id)
            .unchecked_into::<HtmlElement>()
            .set_hidden(hide);
    }

    fn current(&self) -> &Entry {
        &self.entries[self.entry]
    }

    fn say(&self, text: &str) {
        if Feedback::speak(&self.window, text, self.language).is_err() {
            self.text(
                "status",
                self.language.pick(
                    "Speech is unavailable in this browser.",
                    "इस ब्राउज़र में वाणी उपलब्ध नहीं है।",
                ),
            );
        }
    }

    fn localize(&self) {
        let language = self.language;
        if let Some(html) = self.document.document_element() {
            let _ = html.set_attribute("lang", language.code());
        }
        for (id, english, hindi) in [
            ("library-title", "Model library", "मॉडल संग्रह"),
            (
                "welcome-copy",
                "Explore a model with your pointer, keyboard, or camera.",
                "पॉइंटर, कीबोर्ड या कैमरे से मॉडल खोजें।",
            ),
            ("welcome-start", "Start exploring", "खोजना शुरू करें"),
            ("camera-field-label", "Field of view", "दृश्य का क्षेत्र"),
            ("settings-title", "Settings", "सेटिंग"),
            (
                "keys-title",
                "Explore and control the viewer",
                "मॉडल खोजें और दृश्य नियंत्रित करें",
            ),
            ("maker-title", "Make a model", "मॉडल बनाएँ"),
            ("maker-create", "Make it", "बनाएँ"),
            ("maker-open", "Open model", "मॉडल खोलें"),
            ("maker-export", "Export STL", "एसटीएल निर्यात करें"),
            ("settings-toggle", "Settings", "सेटिंग"),
            ("choose-model", "Choose model", "मॉडल चुनें"),
            ("feel", "Feel", "स्पर्श"),
            ("info-toggle", "Info", "जानकारी"),
            ("wear-toggle", "Wear", "दस्ताना"),
            ("maker-toggle", "Make", "बनाएँ"),
            ("auto-rotate", "Auto-rotate", "स्वतः घुमाएँ"),
            ("offline-title", "Offline library", "ऑफ़लाइन संग्रह"),
            ("offline-download", "Download assets", "एसेट डाउनलोड करें"),
            ("look-label", "Model appearance", "मॉडल का रूप"),
            ("theme-label", "Theme", "थीम"),
            ("size-label", "Text size", "अक्षर आकार"),
            ("hand-display-label", "Hand display", "हाथ दिखाएँ"),
            ("touch-trail-label", "Touch trail", "स्पर्श निशान"),
            ("sign-display-label", "Sign letters", "सांकेतिक अक्षर"),
            ("cutout-toggle", "Cutout view", "कटआउट दृश्य"),
            ("plate-export", "Export STL", "एसटीएल निर्यात करें"),
            ("search-label", "Search models", "मॉडल खोजें"),
            ("category-label", "Category", "श्रेणी"),
            ("outline", "Read outline", "परिचय सुनें"),
            ("reset", "Reset view", "दृश्य रीसेट करें"),
            ("markers-label", "Part markers", "भागों के निशान"),
            ("vibration-label", "Vibration", "कंपन"),
            ("details-title", "Touch readout", "स्पर्श विवरण"),
            ("braille-title", "English Braille", "अंग्रेज़ी ब्रेल"),
            ("asl-title", "ASL fingerspelling", "एएसएल अंगुली वर्तनी"),
            ("haptic-title", "Glove simulation", "दस्ताना सिमुलेशन"),
            ("parts-title", "Parts to explore", "खोजने के भाग"),
        ] {
            self.text(id, language.pick(english, hindi));
        }
        self.attr(
            "search",
            "placeholder",
            language.pick("Search models", "मॉडल खोजें"),
        );
        self.attr("zoom-in", "aria-label", language.pick("Zoom in", "बड़ा करें"));
        self.attr(
            "zoom-out",
            "aria-label",
            language.pick("Zoom out", "छोटा करें"),
        );
        let alternate = language.pick("हिन्दी", "English");
        self.text("language", alternate);
        self.attr("language", "lang", language.pick("hi", "en"));
        self.attr("language", "aria-label", alternate);
        self.element("vibration")
            .unchecked_into::<HtmlInputElement>()
            .set_disabled(!Feedback::vibration_supported(&self.window));
        self.render_sound();
        self.render_camera();
        self.render_categories();
        self.render_library();
        self.render_entry();
        self.render_parts();
        self.render_readout();
        self.render_info();
        self.hidden(
            "welcome",
            self.preference("started").as_deref() == Some("yes"),
        );
    }

    fn render_categories(&self) {
        let select = self
            .element("category")
            .unchecked_into::<web_sys::HtmlSelectElement>();
        let previous = select.value();
        select.set_text_content(None);
        let mut groups = vec![String::new()];
        for item in &self.entries {
            let group = display_group(&item.group);
            if !groups.iter().any(|existing| existing == group) {
                groups.push(group.to_owned());
            }
        }
        for group in groups {
            let option = self.document.create_element("option").unwrap();
            let _ = option.set_attribute("value", &group);
            option.set_text_content(Some(catalog::group_name(&group, self.language)));
            let _ = select.append_child(&option);
        }
        select.set_value(&previous);
        if select.selected_index() < 0 {
            select.set_selected_index(0);
        }
    }

    fn render_library(&self) {
        let host = self.element("catalog");
        let query = self
            .element("search")
            .unchecked_into::<HtmlInputElement>()
            .value()
            .trim()
            .to_lowercase();
        let category = self
            .element("category")
            .unchecked_into::<web_sys::HtmlSelectElement>()
            .value();
        host.set_text_content(None);
        for (index, item) in self.entries.iter().enumerate() {
            if !category.is_empty() && display_group(&item.group) != category {
                continue;
            }
            if !query.is_empty()
                && !item.en.to_lowercase().contains(&query)
                && !item.hi.contains(&query)
            {
                continue;
            }
            let button = self.document.create_element("button").unwrap();
            let _ = button.set_attribute("type", "button");
            let _ = button.set_attribute("data-entry", &index.to_string());
            let _ = button.set_attribute("aria-current", flag(index == self.entry));
            let image = self.document.create_element("img").unwrap();
            let _ = image.set_attribute("alt", "");
            let _ = image.set_attribute("loading", "lazy");
            let _ = image.set_attribute("src", &asset(&item.thumb));
            let label = self.document.create_element("span").unwrap();
            label.set_text_content(Some(item.name(self.language)));
            let _ = button.append_child(&image);
            let _ = button.append_child(&label);
            let _ = host.append_child(&button);
        }
        if !host.has_child_nodes() {
            host.set_text_content(Some(
                self.language
                    .pick("No matching models.", "कोई मॉडल नहीं मिला।"),
            ));
        }
    }

    fn render_entry(&self) {
        let entry = self.current();
        self.text("model-title", entry.name(self.language));
        let tag = self
            .language
            .pick(&entry.details.tag, &entry.details.tag_hi);
        self.text(
            "model-category",
            if tag.is_empty() {
                entry.group_name(self.language)
            } else {
                tag
            },
        );
        self.render_progress();
        self.hidden(
            "lens-toggle",
            !matches!(entry.id.as_str(), "microscope" | "eyeball"),
        );
        self.attr("viewport", "aria-label", entry.name(self.language));
        self.attr("plate", "alt", entry.name(self.language));
        self.text("viewer-help", if entry.has_3d() {
            self.language.pick(
                "Drag to rotate. Move the pointer or use arrow keys to explore. Press Enter to hear a part or [ and ] to move between parts.",
                "घुमाने के लिए खींचें। खोजने के लिए पॉइंटर या तीर कुंजियाँ चलाएँ। भाग सुनने के लिए Enter, और भाग बदलने के लिए [ या ] दबाएँ।",
            )
        } else {
            self.language.pick(
                "Move the pointer or use arrow keys to explore marked parts. Press Enter to read the selection.",
                "चिह्नित भाग खोजने के लिए पॉइंटर या तीर कुंजियाँ चलाएँ। चुना हुआ भाग सुनने के लिए Enter दबाएँ।",
            )
        });
        let controls = entry.has_3d()
            && self.scene.is_some()
            && !self.failed
            && !self.plate_flat
            && !self.cutout;
        self.hidden("plate-toggle", self.plate_art.is_none());
        self.hidden("cutout-toggle", entry.group == "made");
        self.attr("cutout-toggle", "aria-pressed", flag(self.cutout));
        self.hidden("plate-export", self.plate_art.is_none());
        self.attr("plate-toggle", "aria-pressed", flag(self.plate_flat));
        for id in ["zoom-in", "zoom-out", "reset"] {
            self.hidden(id, !controls);
        }
        self.text(
            "status",
            if self.failed {
                self.language.pick(
                    "3D or diagram unavailable. You can still explore the listed parts.",
                    "3D मॉडल या चित्र उपलब्ध नहीं है। आप सूची में दिए गए भाग खोज सकते हैं।",
                )
            } else if !self.loaded {
                self.language.pick("Loading model…", "मॉडल लोड हो रहा है…")
            } else {
                ""
            },
        );
    }

    fn render_parts(&self) {
        let host = self.element("parts");
        let markers = self.element("markers");
        host.set_text_content(None);
        markers.set_text_content(None);
        for (index, part) in self.current().parts.iter().enumerate() {
            let button = self.document.create_element("button").unwrap();
            let _ = button.set_attribute("type", "button");
            let _ = button.set_attribute("data-part", &index.to_string());
            let _ = button.set_attribute("aria-pressed", flag(self.part == Some(index)));
            let swatch = self.document.create_element("i").unwrap();
            let _ = swatch.set_attribute("aria-hidden", "true");
            swatch.set_class_name("swatch");
            if let Some(color) = &part.color {
                let _ = swatch.set_attribute("style", &format!("--part:{color}"));
            }
            let label = self.document.create_element("span").unwrap();
            label.set_text_content(Some(part.name(self.language)));
            let _ = button.append_child(&swatch);
            let _ = button.append_child(&label);
            let _ = host.append_child(&button);
            let marker = self.document.create_element("span").unwrap();
            let _ = marker.set_attribute("id", &format!("marker-{index}"));
            marker.set_class_name("marker");
            marker.set_text_content(Some(&(index + 1).to_string()));
            let _ = markers.append_child(&marker);
        }
        if !host.has_child_nodes() {
            host.set_text_content(Some(self.language.pick(
                "This illustration has no marked parts.",
                "इस चित्र पर कोई भाग चिह्नित नहीं है।",
            )));
        }
    }

    fn render_readout(&self) {
        let entry = self.current();
        let part = self.part.and_then(|index| entry.parts.get(index));
        let label = part.map_or(&entry.en, |part| &part.en);
        self.text(
            "part-name",
            part.map_or_else(
                || entry.name(self.language),
                |part| part.name(self.language),
            ),
        );
        self.text(
            "part-description",
            part.map_or_else(
                || {
                    self.language.pick(
                        "Choose a part to hear and feel its cue.",
                        "किसी भाग की ध्वनि और कंपन के लिए उसे चुनें।",
                    )
                },
                |part| entry.part_description(part, self.language),
            ),
        );
        self.text("braille", &catalog::braille(label));
        if self.element("asl-section").has_attribute("open") {
            self.render_asl(label);
        }
        let lights = part.zip(self.part).map_or([false; 6], |(part, index)| {
            feedback::active_actuators(part, index)
        });
        let mut child = self.element("actuators").first_element_child();
        let fingers = ["Thumb", "Index", "Middle", "Ring", "Little", "Palm"];
        let hindi = ["अंगूठा", "तर्जनी", "मध्यमा", "अनामिका", "कनिष्ठा", "हथेली"];
        for (index, active) in lights.into_iter().enumerate() {
            if let Some(element) = child {
                let active = part.is_some() && (index == self.finger || index == 5 && active);
                element.set_class_name(if active { "on" } else { "" });
                let _ = element.set_attribute("aria-pressed", flag(active));
                element.set_text_content(Some(self.language.pick(fingers[index], hindi[index])));
                child = element.next_element_sibling();
            }
        }
        self.text(
            "haptic-state",
            if let Some(part) = part {
                let pattern = part
                    .pattern()
                    .iter()
                    .enumerate()
                    .map(|(index, value)| {
                        let unit = if index % 2 == 0 { "ms" } else { "ms pause" };
                        format!("{value} {unit}")
                    })
                    .collect::<Vec<_>>();
                if self.language == Language::Hindi {
                    format!("{} स्पंदन", part.pattern().len().div_ceil(2))
                } else {
                    pattern.join(" · ")
                }
            } else {
                self.language
                    .pick("Waiting for contact", "स्पर्श की प्रतीक्षा")
                    .into()
            }
            .as_str(),
        );
        let mut button = self.element("parts").first_element_child();
        for index in 0..entry.parts.len() {
            if let Some(element) = button {
                let _ = element.set_attribute("aria-pressed", flag(self.part == Some(index)));
                button = element.next_element_sibling();
            }
        }
    }

    fn render_asl(&self, label: &str) {
        let host = self.element("asl");
        host.set_text_content(None);
        for character in label.to_ascii_lowercase().chars() {
            let node = if character.is_ascii_lowercase() {
                let image = self.document.create_element("img").unwrap();
                let _ = image.set_attribute("alt", &character.to_ascii_uppercase().to_string());
                let _ = image.set_attribute("src", &asset(&format!("signs/asl/{character}.svg")));
                image
            } else if character.is_whitespace() {
                let gap = self.document.create_element("span").unwrap();
                gap.set_class_name("asl-space");
                gap
            } else {
                continue;
            };
            let _ = host.append_child(&node);
        }
    }

    fn render_sound(&self) {
        self.attr("sound", "aria-pressed", flag(self.feedback.sound));
        self.text(
            "sound",
            if self.feedback.sound {
                self.language.pick("Sound on", "ध्वनि चालू")
            } else {
                self.language.pick("Sound off", "ध्वनि बंद")
            },
        );
    }

    fn render_camera(&self) {
        self.attr("camera", "aria-pressed", flag(self.camera_enabled));
        self.text(
            "camera",
            if self.camera_enabled {
                self.language.pick("Stop camera", "कैमरा बंद करें")
            } else {
                self.language.pick("Hand", "हाथ")
            },
        );
        self.hidden("camera-video", !self.camera_ready);
        self.hidden("camera-field", !self.camera_ready);
        self.hidden("hand-layer", !self.camera_ready || !self.hand_visible);
        self.attr("cursor", "data-grab", flag(self.hand_grab));
        if self.camera_enabled {
            self.hidden("camera-status", false);
            self.text(
                "camera-status",
                if !self.camera_ready {
                    self.language.pick(
                        "Starting camera and hand tracking…",
                        "कैमरा और हाथ की पहचान शुरू हो रही है…",
                    )
                } else if self.hand_grab {
                    self.language.pick(
                        "Model grabbed. Move your hand to rotate.",
                        "मॉडल पकड़ा है। घुमाने के लिए हाथ चलाएँ।",
                    )
                } else if self.hand_visible {
                    self.language.pick(
                        "Point to explore. Pinch your thumb and index finger to rotate.",
                        "खोजने के लिए इशारा करें। घुमाने के लिए अंगूठे और तर्जनी से चुटकी लें।",
                    )
                } else {
                    self.language.pick(
                        "Hold an open hand in the camera frame.",
                        "कैमरे के सामने खुला हाथ रखें।",
                    )
                },
            );
        }
    }

    fn marker_positions(&self) -> Vec<Option<Vec2>> {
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

    fn refresh_scene(&self) {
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

    fn render_markers(&self) {
        let positions = self.marker_positions();
        let available = self.loaded && !self.failed && positions.iter().any(Option::is_some);
        self.hidden("marker-option", !available);
        let enabled = self
            .element("show-markers")
            .unchecked_into::<HtmlInputElement>()
            .checked();
        self.hidden("markers", !enabled || !available);
        if !available {
            return;
        }
        for index in 0..self.current().parts.len() {
            let id = format!("marker-{index}");
            let point = positions.get(index).copied().flatten();
            self.hidden(&id, point.is_none());
            if let Some(point) = point {
                self.attr(&id, "style", &point_style(point));
                self.element(&id)
                    .set_class_name(if self.part == Some(index) {
                        "marker active"
                    } else {
                        "marker"
                    });
            }
        }
    }

    fn render_cursor(&self) {
        self.hidden("cursor", !self.show_cursor);
        if self.show_cursor {
            self.attr("cursor", "style", &point_style(self.cursor));
        }
    }

    fn touch(&mut self, point: Vec2, force: bool) {
        self.cursor = point.clamp(Vec2::ZERO, Vec2::ONE);
        self.show_cursor = true;
        self.render_cursor();
        let trail = self.setting("touch-trail");
        if trail != "off"
            && self
                .trail
                .back()
                .is_none_or(|point| point.distance(self.cursor) > 0.008)
        {
            let limit = if trail == "trail" { 28 } else { 600 };
            while self.trail.len() >= limit {
                self.trail.pop_front();
            }
            self.trail.push_back(self.cursor);
            self.draw_trail();
        }
        let now = js_sys::Date::now();
        if !self.loaded || self.failed || (!force && now - self.last_touch < 35.0) {
            return;
        }
        self.last_touch = now;
        let bounds = self.element("viewport").get_bounding_client_rect();
        let scale = Vec2::new(bounds.width() as f32, bounds.height() as f32);
        let anchor = self
            .marker_positions()
            .into_iter()
            .enumerate()
            .filter_map(|(index, position)| {
                let distance = ((position? - self.cursor) * scale).length_squared();
                (distance < 31.0_f32.powi(2)).then_some((distance, index))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, index)| index);
        let index = anchor.or_else(|| {
            if self.plate_flat || self.cutout {
                return None;
            }
            self.scene
                .as_ref()
                .and_then(|scene| scene.pick(self.cursor, self.current()))
        });
        self.select_part(index, true);
    }

    fn select_part(&mut self, selection: Option<usize>, feedback: bool) {
        if self.part == selection {
            return;
        }
        self.part = selection;
        if let Some(index) = selection
            && self.visited.insert(index)
        {
            let visited = self
                .visited
                .iter()
                .map(usize::to_string)
                .collect::<Vec<_>>()
                .join(",");
            self.save_preference(&format!("progress-{}", self.current().id), &visited);
            self.render_progress();
        }
        if let Some(index) = selection
            && feedback
        {
            self.feedback
                .touch(&self.window, &self.entries[self.entry], index, self.cursor);
        }
        self.render_readout();
        self.refresh_scene();
    }

    fn read_selection(&self) {
        if let Some(part) = self.part.and_then(|index| self.current().parts.get(index)) {
            self.say(&format!(
                "{}. {}",
                part.name(self.language),
                self.current().part_description(part, self.language)
            ));
        } else {
            self.say(&self.current().outline(self.language));
        }
    }

    fn apply_hand_frame(&mut self, coordinates: &[f32], time: f64, aspect: f32) {
        if !self.camera_enabled {
            return;
        }
        let frame = self.hand.frame(coordinates, time, aspect);
        let visible = frame.is_some();
        let grab = frame.as_ref().is_some_and(|input| input.pinched);
        if self.hand_visible != visible || self.hand_grab != grab {
            self.hand_visible = visible;
            self.hand_grab = grab;
            self.render_camera();
        }
        let Some(frame) = frame else {
            self.show_cursor = false;
            self.render_cursor();
            return;
        };
        self.draw_hand(&frame);
        if self.finger != 1 {
            self.finger = 1;
            self.render_readout();
        }
        let turning = frame.orbit != Vec2::ZERO || frame.zoom != 1.0;
        if turning && self.current().has_3d() && !self.plate_flat && !self.cutout {
            let bounds = self.element("viewport").get_bounding_client_rect();
            if let Some(scene) = &mut self.scene {
                scene.rotate(
                    frame.orbit.x * bounds.width() as f32,
                    frame.orbit.y * bounds.height() as f32,
                );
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
        context.set_stroke_style_str(if frame.pinched { "#e9b66c" } else { "#c8f391" });
        context.set_fill_style_str(if frame.pinched { "#e9b66c" } else { "#c8f391" });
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

fn open_entry(shared: &Shared, index: usize) {
    let (request, path, window) = {
        let mut app = shared.borrow_mut();
        app.request += 1;
        app.entry = index;
        app.hand.reset();
        app.trail.clear();
        app.draw_trail();
        app.visited = app
            .preference(&format!("progress-{}", app.current().id))
            .unwrap_or_default()
            .split(',')
            .filter_map(|part| part.parse::<usize>().ok())
            .filter(|index| *index < app.current().parts.len())
            .collect();
        app.part = None;
        app.loaded = false;
        app.failed = false;
        app.diagram_ratio = None;
        app.plate_art = None;
        app.plate_flat = false;
        app.cutout = false;
        app.show_cursor = false;
        let window = app.window.clone();
        app.feedback.stop(&window);
        if let Some(scene) = &mut app.scene {
            scene.clear();
        }
        app.hidden("plate", true);
        app.hidden("canvas", false);
        app.element("plate").remove_attribute("src").ok();
        app.render_entry();
        app.render_info();
        app.render_parts();
        app.render_readout();
        app.refresh_scene();
        let mut child = app.element("catalog").first_element_child();
        while let Some(node) = child {
            let selected = node
                .get_attribute("data-entry")
                .and_then(|index| index.parse::<usize>().ok())
                == Some(index);
            let _ = node.set_attribute("aria-current", flag(selected));
            child = node.next_element_sibling();
        }
        (app.request, app.current().path.clone(), window)
    };
    let shared = shared.clone();
    spawn_local(async move {
        let result = if path.starts_with("made:") {
            Ok(Loaded::Made)
        } else if path.ends_with(".webp") {
            Ok(Loaded::Procedural)
        } else if path.ends_with(".json") {
            load_plate(&window, &path).await.map(Loaded::Diagram)
        } else if shared.borrow().scene.is_none() {
            Err("WebGL 2 is unavailable".into())
        } else {
            load_bytes(&window, &path).await.map(Loaded::Glb)
        };
        let mut app = shared.borrow_mut();
        if app.request != request {
            return;
        }
        let loaded = match result {
            Ok(Loaded::Made) => {
                let App {
                    scene,
                    entries,
                    entry,
                    projects,
                    ..
                } = &mut *app;
                let item = &entries[*entry];
                projects
                    .iter()
                    .find(|project| project.id == item.id)
                    .ok_or_else(|| JsValue::from_str("Model project is unavailable"))
                    .and_then(|project| project.model(item).map_err(JsValue::from))
                    .and_then(|model| {
                        scene
                            .as_mut()
                            .ok_or_else(|| JsValue::from_str("WebGL 2 is unavailable"))?
                            .load(model, &item.view)
                            .map_err(JsValue::from)
                    })
            }
            Ok(Loaded::Procedural) => {
                let App {
                    scene,
                    entries,
                    entry,
                    ..
                } = &mut *app;
                let item = &entries[*entry];
                scene
                    .as_mut()
                    .ok_or_else(|| "WebGL 2 is unavailable".into())
                    .and_then(|scene| {
                        procedural::build(item)
                            .and_then(|model| scene.load(model, &item.view))
                            .map_err(JsValue::from)
                    })
            }
            Ok(Loaded::Diagram(plate)) => {
                let loaded = plate
                    .build(&app.window, app.current())
                    .map_err(JsValue::from);
                loaded.and_then(|plate| {
                    app.diagram_ratio = Some(plate.ratio);
                    app.plate_art = Some((plate.flat, plate.stl));
                    let App {
                        scene,
                        entries,
                        entry,
                        ..
                    } = &mut *app;
                    scene
                        .as_mut()
                        .ok_or_else(|| JsValue::from_str("WebGL 2 is unavailable"))?
                        .load(plate.model, &entries[*entry].view)
                        .map_err(JsValue::from)
                })
            }
            Ok(Loaded::Glb(bytes)) => {
                let App {
                    scene,
                    entries,
                    entry,
                    ..
                } = &mut *app;
                let item = &entries[*entry];
                Model::load(&bytes, item)
                    .and_then(|model| scene.as_mut().unwrap().load(model, &item.view))
                    .map_err(JsValue::from)
            }
            Err(error) => Err(error),
        };
        app.loaded = true;
        if let Err(error) = loaded {
            app.failed = true;
            app.attr("plate", "src", &asset(&app.current().thumb));
            app.hidden("plate", false);
            web_sys::console::error_1(&error);
        }
        app.render_entry();
        app.refresh_scene();
    });
}

enum Loaded {
    Glb(Vec<u8>),
    Made,
    Diagram(Plate),
    Procedural,
}

async fn response(window: &Window, path: &str) -> Result<Response, JsValue> {
    let response = JsFuture::from(window.fetch_with_str(&asset(path)))
        .await?
        .dyn_into::<Response>()?;
    if !response.ok() {
        return Err(format!("Could not retrieve {path} (HTTP {})", response.status()).into());
    }
    Ok(response)
}

async fn load_bytes(window: &Window, path: &str) -> Result<Vec<u8>, JsValue> {
    let buffer = JsFuture::from(response(window, path).await?.array_buffer()?).await?;
    Ok(js_sys::Uint8Array::new(&buffer).to_vec())
}

async fn load_plate(window: &Window, path: &str) -> Result<Plate, JsValue> {
    let json = JsFuture::from(response(window, path).await?.text()?)
        .await?
        .as_string()
        .ok_or("Missing diagram data")?;
    serde_json::from_str(&json).map_err(|error| error.to_string().into())
}

fn install_events(shared: &Shared) -> Result<(), JsValue> {
    let target = |id| -> EventTarget { shared.borrow().element(id).into() };
    let window: EventTarget = shared.borrow().window.clone().into();

    let app = shared.clone();
    listen(&target("catalog"), "click", move |event: Event| {
        if let Some(index) = data_index(&event, "data-entry")
            && index != app.borrow().entry
        {
            let id = app.borrow().entries[index].id.clone();
            let _ = app.borrow().window.location().set_hash(&id);
            open_entry(&app, index);
        }
    })?;
    let app = shared.clone();
    listen(&window, "hashchange", move |_: Event| {
        let index = {
            let app = app.borrow();
            let hash = app.window.location().hash().unwrap_or_default();
            app.entries
                .iter()
                .position(|entry| entry.id == hash.trim_start_matches('#'))
                .filter(|&index| index != app.entry)
        };
        if let Some(index) = index {
            open_entry(&app, index);
        }
    })?;

    for (id, kind) in [("search", "input"), ("category", "change")] {
        let app = shared.clone();
        listen(&target(id), kind, move |_: Event| {
            app.borrow().render_library()
        })?;
    }
    let app = shared.clone();
    listen(&target("language"), "click", move |_: Event| {
        let mut app = app.borrow_mut();
        app.language = if app.language == Language::English {
            Language::Hindi
        } else {
            Language::English
        };
        if let Ok(Some(storage)) = app.window.local_storage() {
            let _ = storage.set_item("praya-language", app.language.code());
        }
        app.localize();
        app.refresh_scene();
    })?;
    let app = shared.clone();
    listen(&target("sound"), "click", move |_: Event| {
        let mut app = app.borrow_mut();
        if let Err(error) = app.feedback.toggle_sound() {
            app.text(
                "status",
                app.language.pick(
                    "Audio is unavailable in this browser.",
                    "इस ब्राउज़र में ऑडियो उपलब्ध नहीं है।",
                ),
            );
            web_sys::console::warn_1(&error);
        }
        app.render_sound();
    })?;
    let app = shared.clone();
    listen(&target("outline"), "click", move |_: Event| {
        let app = app.borrow();
        app.say(&app.current().outline(app.language));
    })?;
    let app = shared.clone();
    listen(&target("parts"), "click", move |event: Event| {
        if let Some(index) = data_index(&event, "data-part") {
            let mut app = app.borrow_mut();
            let marker = app.marker_positions().get(index).copied().flatten();
            if let Some(point) = marker {
                app.cursor = point;
                app.show_cursor = true;
            }
            app.select_part(Some(index), true);
            app.render_cursor();
        }
    })?;
    let app = shared.clone();
    listen(&target("asl-section"), "toggle", move |_: Event| {
        let app = app.borrow();
        if app.element("asl-section").has_attribute("open") {
            let entry = app.current();
            app.render_asl(app.part.map_or(&entry.en, |index| &entry.parts[index].en));
        }
    })?;
    let app = shared.clone();
    listen(&target("vibration"), "change", move |_: Event| {
        let mut app = app.borrow_mut();
        app.feedback.vibration = app
            .element("vibration")
            .unchecked_into::<HtmlInputElement>()
            .checked();
        if !app.feedback.vibration {
            Feedback::stop_vibration(&app.window);
        }
    })?;
    let app = shared.clone();
    listen(&target("show-markers"), "change", move |_: Event| {
        app.borrow().render_markers()
    })?;

    for (id, factor) in [("zoom-in", 0.83), ("zoom-out", 1.2), ("reset", 1.0)] {
        let app = shared.clone();
        listen(&target(id), "click", move |_: Event| {
            let mut app = app.borrow_mut();
            let App {
                scene,
                entries,
                entry,
                ..
            } = &mut *app;
            if let Some(scene) = scene {
                if id == "reset" {
                    scene.reset(&entries[*entry].view);
                } else {
                    scene.zoom(factor);
                }
            }
            app.refresh_scene();
        })?;
    }
    let app = shared.clone();
    listen(&window, "resize", move |_: Event| {
        app.borrow().refresh_scene()
    })?;
    install_viewport(shared, &target("viewport"))?;
    install_camera(shared, &target("camera"))?;
    install_offline(shared, &target("offline-download"))?;
    install_toolbar(shared)?;
    install_maker(shared)?;
    Ok(())
}

fn install_viewport(shared: &Shared, viewport: &EventTarget) -> Result<(), JsValue> {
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

fn install_camera(shared: &Shared, button: &EventTarget) -> Result<(), JsValue> {
    let app = shared.clone();
    let on_frame = Closure::<dyn FnMut(js_sys::Float32Array, f64, f32)>::new(
        move |coordinates: js_sys::Float32Array, time, aspect| {
            app.borrow_mut()
                .apply_hand_frame(&coordinates.to_vec(), time, aspect);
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

fn install_offline(shared: &Shared, target: &EventTarget) -> Result<(), JsValue> {
    let shared = shared.clone();
    listen(target, "click", move |_: Event| {
        let Ok(channel) = web_sys::MessageChannel::new() else {
            return;
        };
        let app = shared.clone();
        let port = channel.port1();
        let receiving = port.clone();
        let on_message = Closure::<dyn FnMut(web_sys::MessageEvent)>::new(
            move |event: web_sys::MessageEvent| {
                let state = app.borrow();
                let data = event.data();
                let field = |key: &str| {
                    js_sys::Reflect::get(&data, &key.into()).unwrap_or(JsValue::UNDEFINED)
                };
                let kind = field("kind").as_string().unwrap_or_default();
                let done = field("count").as_f64().unwrap_or(0.0);
                let total = field("total").as_f64().unwrap_or(0.0);
                let bytes = field("bytes").as_f64().unwrap_or(0.0);
                let message = match kind.as_str() {
                    "start" => format!(
                        "{} · {:.0} MB",
                        state.language.pick("Saving assets", "एसेट सहेज रहे हैं"),
                        bytes / 1_000_000.0
                    ),
                    "progress" => format!(
                        "{} {done:.0} / {total:.0}",
                        state.language.pick("Saving", "सहेजे")
                    ),
                    "done" => state
                        .language
                        .pick(
                            "Full library available offline.",
                            "पूरा संग्रह ऑफ़लाइन उपलब्ध है।",
                        )
                        .into(),
                    _ => state
                        .language
                        .pick(
                            "Download interrupted. Try again while online.",
                            "डाउनलोड रुक गया। ऑनलाइन फिर कोशिश करें।",
                        )
                        .into(),
                };
                state.text("offline-status", &message);
                if matches!(kind.as_str(), "done" | "error") {
                    state
                        .element("offline-download")
                        .remove_attribute("disabled")
                        .ok();
                    receiving.set_onmessage(None);
                    receiving.close();
                }
            },
        )
        .into_js_value();
        port.set_onmessage(Some(on_message.unchecked_ref()));
        let app = shared.clone();
        app.borrow().attr("offline-download", "disabled", "");
        {
            let state = app.borrow();
            state.text(
                "offline-status",
                state
                    .language
                    .pick("Preparing download…", "डाउनलोड तैयार हो रहा है…"),
            );
        }
        spawn_local(async move {
            let window = app.borrow().window.clone();
            if offline::request_pack(&window, &channel.port2())
                .await
                .is_err()
            {
                let state = app.borrow();
                state.text(
                    "offline-status",
                    state.language.pick(
                        "Offline storage is unavailable.",
                        "ऑफ़लाइन स्टोरेज उपलब्ध नहीं है।",
                    ),
                );
                state
                    .element("offline-download")
                    .remove_attribute("disabled")
                    .ok();
                port.set_onmessage(None);
                port.close();
            }
        });
    })
}

fn listen<E>(
    target: &EventTarget,
    name: &str,
    callback: impl FnMut(E) + 'static,
) -> Result<(), JsValue>
where
    E: wasm_bindgen::convert::FromWasmAbi + 'static,
{
    let callback = Closure::<dyn FnMut(E)>::new(callback);
    target.add_event_listener_with_callback(name, callback.as_ref().unchecked_ref())?;
    callback.forget();
    Ok(())
}

fn data_index(event: &Event, attribute: &str) -> Option<usize> {
    event
        .target()?
        .dyn_into::<Element>()
        .ok()?
        .closest(&format!("[{attribute}]"))
        .ok()??
        .get_attribute(attribute)?
        .parse()
        .ok()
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

fn flag(value: bool) -> &'static str {
    if value { "true" } else { "false" }
}

fn point_style(point: Vec2) -> String {
    format!("left:{:.2}%;top:{:.2}%", point.x * 100.0, point.y * 100.0)
}

fn display_group(group: &str) -> &str {
    match group {
        "jungle" => "trees",
        "lab-glassware" => "science-lab",
        _ => group,
    }
}

fn asset(path: &str) -> String {
    format!("upstream/{path}")
}

const SETTINGS: [(&str, &str); 6] = [
    ("look", "studio"),
    ("theme", "dark"),
    ("size", "standard"),
    ("hand-display", "ghost"),
    ("touch-trail", "off"),
    ("sign-display", "asl"),
];

impl App {
    fn preference(&self, id: &str) -> Option<String> {
        self.window
            .local_storage()
            .ok()
            .flatten()?
            .get_item(&format!("praya-{id}"))
            .ok()
            .flatten()
    }

    fn save_preference(&self, id: &str, value: &str) {
        if let Ok(Some(storage)) = self.window.local_storage() {
            let _ = storage.set_item(&format!("praya-{id}"), value);
        }
    }

    fn setting(&self, id: &str) -> String {
        self.element(id)
            .unchecked_into::<web_sys::HtmlSelectElement>()
            .value()
    }

    fn restore_settings(&mut self) {
        for (id, fallback) in SETTINGS {
            let stored = self.preference(id).unwrap_or_else(|| fallback.to_owned());
            let select = self
                .element(id)
                .unchecked_into::<web_sys::HtmlSelectElement>();
            select.set_value(&stored);
            if select.selected_index() < 0 {
                select.set_value(fallback);
            }
            self.apply_setting(id);
        }
    }

    fn apply_setting(&mut self, id: &str) {
        let value = self.setting(id);
        match id {
            "theme" | "size" => {
                if let Some(html) = self.document.document_element() {
                    let _ = html.set_attribute(&format!("data-{id}"), &value);
                }
            }
            "look" => {
                if let Some(scene) = &mut self.scene {
                    scene.set_look(&value);
                }
                self.refresh_scene();
            }
            "touch-trail" => {
                self.trail.clear();
                self.draw_trail();
            }
            "sign-display" => self.hidden("asl-section", value == "off"),
            _ => {}
        }
    }

    fn dialog(&self, id: &str) {
        let dialog = self
            .element(id)
            .unchecked_into::<web_sys::HtmlDialogElement>();
        if dialog.open() {
            dialog.close();
        } else {
            let _ = dialog.show_modal();
        }
    }

    fn render_info(&self) {
        let entry = self.current();
        let details = &entry.details;
        self.text("info-name", entry.name(self.language));
        let overview = self.language.pick(&details.overview, &details.overview_hi);
        self.text(
            "info-overview",
            if overview.is_empty() {
                entry.group_name(self.language)
            } else {
                overview
            },
        );
        self.text(
            "info-note",
            self.language.pick(&details.know, &details.know_hi),
        );
        let facts = self.element("info-facts");
        facts.set_text_content(None);
        for [en, value, hi] in &details.facts {
            let title = self.document.create_element("dt").unwrap();
            title.set_text_content(Some(self.language.pick(en, hi)));
            let definition = self.document.create_element("dd").unwrap();
            definition.set_text_content(Some(value));
            let _ = facts.append_child(&title);
            let _ = facts.append_child(&definition);
        }
    }

    fn render_progress(&self) {
        let progress = self.language.pick("explored", "खोजे");
        self.text(
            "exploration-count",
            &format!(
                "{} / {} {progress}",
                self.visited.len(),
                self.current().parts.len()
            ),
        );
    }

    fn choose_model(&self) {
        let input = self.element("search").unchecked_into::<HtmlInputElement>();
        input.scroll_into_view();
        let _ = input.focus();
    }

    fn reset_view(&mut self) {
        let App {
            scene,
            entries,
            entry,
            ..
        } = self;
        if let Some(scene) = scene {
            scene.reset(&entries[*entry].view);
        }
        self.trail.clear();
        self.draw_trail();
        self.refresh_scene();
    }

    fn draw_trail(&self) {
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
        context.set_stroke_style_str("#c8f3a6a9");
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

    fn draw_lens(&self) {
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
        context.set_fill_style_str("#0a1111");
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

fn install_toolbar(shared: &Shared) -> Result<(), JsValue> {
    let target = |id| -> EventTarget { shared.borrow().element(id).into() };
    let app = shared.clone();
    listen(&target("welcome-start"), "click", move |_: Event| {
        let app = app.borrow();
        app.save_preference("started", "yes");
        app.hidden("welcome", true);
        let _ = app
            .element("viewport")
            .unchecked_into::<HtmlElement>()
            .focus();
        app.say(&app.current().outline(app.language));
    })?;
    let app = shared.clone();
    listen(&target("camera-fov"), "input", move |_: Event| {
        let mut app = app.borrow_mut();
        let degrees = app
            .element("camera-fov")
            .unchecked_into::<HtmlInputElement>()
            .value_as_number() as f32;
        if let Some(scene) = &mut app.scene {
            scene.set_fov(degrees);
        }
        app.refresh_scene();
    })?;
    for (button, panel) in [
        ("settings-toggle", "settings-panel"),
        ("info-toggle", "info-panel"),
        ("help-toggle", "keys-panel"),
        ("maker-toggle", "maker-panel"),
        ("lens-toggle", "lens-panel"),
    ] {
        let app = shared.clone();
        listen(&target(button), "click", move |_: Event| {
            let mut app = app.borrow_mut();
            if panel == "maker-panel" {
                if let Some(index) = app
                    .projects
                    .iter()
                    .position(|project| project.id == app.current().id)
                {
                    app.maker_selected = Some(index);
                }
                app.render_maker();
            }
            app.dialog(panel);
            if panel == "lens-panel" {
                app.draw_lens();
            }
        })?;
    }
    for id in ["magnification", "lens-focus", "lens-light"] {
        let app = shared.clone();
        listen(&target(id), "input", move |_: Event| {
            app.borrow().draw_lens()
        })?;
    }
    for (id, _) in SETTINGS {
        let app = shared.clone();
        listen(&target(id), "change", move |_: Event| {
            let mut app = app.borrow_mut();
            app.save_preference(id, &app.setting(id));
            app.apply_setting(id);
        })?;
    }
    for (id, offset) in [("previous", -1_i32), ("next", 1)] {
        let app = shared.clone();
        listen(&target(id), "click", move |_: Event| {
            let index = {
                let state = app.borrow();
                (state.entry as i32 + offset).rem_euclid(state.entries.len() as i32) as usize
            };
            go_to_entry(&app, index);
        })?;
    }
    let app = shared.clone();
    listen(&target("choose-model"), "click", move |_: Event| {
        app.borrow().choose_model()
    })?;
    let app = shared.clone();
    listen(&target("auto-rotate"), "click", move |_: Event| {
        let mut app = app.borrow_mut();
        app.auto_rotate = !app.auto_rotate;
        app.attr("auto-rotate", "aria-pressed", flag(app.auto_rotate));
    })?;
    let app = shared.clone();
    let tick = Closure::<dyn FnMut()>::new(move || {
        let mut app = app.borrow_mut();
        if !app.auto_rotate
            || !app.loaded
            || app.drag.is_some()
            || app.camera_enabled
            || !app.current().has_3d()
        {
            return;
        }
        if let Some(scene) = &mut app.scene {
            scene.rotate(-0.23, 0.0);
        }
        app.refresh_scene();
    });
    shared
        .borrow()
        .window
        .set_interval_with_callback_and_timeout_and_arguments_0(
            tick.as_ref().unchecked_ref(),
            34,
        )?;
    tick.forget();

    let app = shared.clone();
    listen(&target("feel"), "click", move |_: Event| {
        let mut app = app.borrow_mut();
        let enable = !app.feedback.sound;
        let _ = app.feedback.toggle_sound();
        app.feedback.vibration = enable && Feedback::vibration_supported(&app.window);
        app.element("vibration")
            .unchecked_into::<HtmlInputElement>()
            .set_checked(app.feedback.vibration);
        app.attr("feel", "aria-pressed", flag(enable));
        app.render_sound();
    })?;
    let app = shared.clone();
    listen(&target("wear-toggle"), "click", move |_: Event| {
        let load = {
            let mut state = app.borrow_mut();
            let open = state.element("wear-panel").has_attribute("hidden");
            state.hidden("wear-panel", !open);
            state.attr("wear-toggle", "aria-expanded", flag(open));
            if open && let Some(glove) = &state.glove {
                glove.draw(None);
            }
            let load = open && state.glove.is_none() && !state.glove_loading;
            if load {
                state.glove_loading = true;
            }
            load
        };
        if load {
            load_glove(&app);
        }
    })?;
    let app = shared.clone();
    listen(&target("actuators"), "click", move |event: Event| {
        if let Some(finger) = data_index(&event, "data-finger") {
            let mut state = app.borrow_mut();
            state.finger = finger;
            if let Some(part) = state.part {
                let App {
                    feedback,
                    window,
                    entries,
                    entry,
                    ..
                } = &mut *state;
                feedback.touch(window, &entries[*entry], part, Vec2::splat(0.5));
            }
            state.render_readout();
        }
    })?;
    let app = shared.clone();
    listen(&target("cutout-toggle"), "click", move |_: Event| {
        let mut state = app.borrow_mut();
        state.cutout = !state.cutout;
        state.plate_flat = false;
        state.hidden("canvas", state.cutout);
        state.hidden("plate", !state.cutout);
        if state.cutout {
            state.attr(
                "plate",
                "src",
                &asset(&format!("cutouts/{}.webp", state.current().id)),
            );
        }
        state.render_entry();
        state.refresh_scene();
    })?;
    let app = shared.clone();
    listen(&target("glove-select"), "change", move |_: Event| {
        load_glove(&app)
    })?;
    let app = shared.clone();
    listen(&target("plate-toggle"), "click", move |_: Event| {
        let mut state = app.borrow_mut();
        state.plate_flat = !state.plate_flat;
        state.cutout = false;
        state.hidden("canvas", state.plate_flat);
        state.hidden("plate", !state.plate_flat);
        if let Some((flat, _)) = &state.plate_art {
            state.attr("plate", "src", flat);
        }
        state.render_entry();
        state.refresh_scene();
    })?;
    let app = shared.clone();
    listen(&target("plate-export"), "click", move |_: Event| {
        let state = app.borrow();
        if let Some((_, bytes)) = &state.plate_art {
            let _ = plate::download(
                &state.document,
                bytes,
                &format!("{}.stl", state.current().id),
                "model/stl",
            );
        }
    })?;
    Ok(())
}

fn go_to_entry(shared: &Shared, index: usize) {
    {
        let state = shared.borrow();
        if index == state.entry {
            return;
        }
        let _ = state.window.location().set_hash(&state.entries[index].id);
    }
    open_entry(shared, index);
}

fn load_glove(shared: &Shared) {
    let shared = shared.clone();
    spawn_local(async move {
        let window = shared.borrow().window.clone();
        let selected = shared.borrow().setting("glove-select");
        let result = load_bytes(&window, &format!("models/{selected}.glb")).await;
        if shared.borrow().setting("glove-select") != selected {
            return;
        }
        let mut app = shared.borrow_mut();
        app.glove_loading = false;
        let Ok(bytes) = result else { return };
        let mut entry = catalog::entries()
            .ok()
            .and_then(|mut entries| entries.pop())
            .unwrap();
        entry.parts.clear();
        entry.view = catalog::View {
            az: 0.5,
            polar: 1.16,
            dist: 5.1,
        };
        let canvas = app
            .element("glove-canvas")
            .unchecked_into::<HtmlCanvasElement>();
        let Ok(model) = Model::load(&bytes, &entry) else {
            return;
        };
        if app.glove.is_none() {
            app.glove = Scene::new(canvas).ok();
        }
        if let Some(scene) = &mut app.glove
            && scene.load(model, &entry.view).is_ok()
        {
            scene.draw(None);
        }
    });
}

impl App {
    fn render_maker(&self) {
        let host = self.element("maker-parts");
        host.set_text_content(None);
        let project = self
            .maker_selected
            .and_then(|index| self.projects.get(index));
        for id in ["maker-open", "maker-export"] {
            if project.is_some() {
                let _ = self.element(id).remove_attribute("disabled");
            } else {
                self.attr(id, "disabled", "");
            }
        }
        let Some(project) = project else { return };
        let title = self.document.create_element("h3").unwrap();
        title.set_text_content(Some(&project.name));
        let _ = host.append_child(&title);
        for (index, [english, hindi]) in project.labels.iter().enumerate() {
            let row = self.document.create_element("div").unwrap();
            row.set_class_name("maker-part");
            for (code, name) in [("en", english), ("hi", hindi)] {
                let input = self
                    .document
                    .create_element("input")
                    .unwrap()
                    .unchecked_into::<HtmlInputElement>();
                input.set_value(name);
                input.set_max_length(96);
                let _ = input.set_attribute("data-rename", &index.to_string());
                let _ = input.set_attribute("lang", code);
                let label = if code == "en" {
                    format!("Part {} in English", index + 1)
                } else {
                    format!("भाग {} हिन्दी में", index + 1)
                };
                let _ = input.set_attribute("aria-label", &label);
                let _ = row.append_child(&input);
            }
            let _ = host.append_child(&row);
        }
    }

    fn store_projects(&self) -> Result<(), JsValue> {
        let storage = self
            .window
            .local_storage()?
            .ok_or("This browser is blocking local storage")?;
        let value = serde_json::to_string(&self.projects).map_err(|error| error.to_string())?;
        storage.set_item("praya-made-models", &value)
    }
}

fn install_maker(shared: &Shared) -> Result<(), JsValue> {
    let target = |id| -> EventTarget { shared.borrow().element(id).into() };
    let app = shared.clone();
    listen(&target("maker-create"), "click", move |_: Event| {
        let (window, name, prompt, photo, ai) = {
            let state = app.borrow();
            let name = state
                .element("maker-name")
                .unchecked_into::<HtmlInputElement>()
                .value();
            let prompt = state
                .element("maker-prompt")
                .unchecked_into::<web_sys::HtmlTextAreaElement>()
                .value();
            let photo = state
                .element("maker-photo")
                .unchecked_into::<HtmlInputElement>()
                .files()
                .and_then(|files| files.item(0));
            let ai = state
                .element("maker-ai")
                .unchecked_into::<HtmlInputElement>()
                .checked();
            state.attr("maker-create", "disabled", "");
            state.text(
                "maker-status",
                state
                    .language
                    .pick("Building your model…", "आपका मॉडल बन रहा है…"),
            );
            (state.window.clone(), name, prompt, photo, ai)
        };
        let app = app.clone();
        spawn_local(async move {
            let result = async {
                let geometry = if let Some(file) = &photo {
                    if file.size() > 18_000_000.0 {
                        return Err(JsValue::from_str("Choose a photograph smaller than 18 MB."));
                    }
                    let buffer = JsFuture::from(file.array_buffer()).await?;
                    maker::photo(&js_sys::Uint8Array::new(&buffer).to_vec())
                        .map_err(JsValue::from)?
                } else if ai && !prompt.trim().is_empty() {
                    maker::local_description(&window, &prompt).await?
                } else {
                    maker::describe(&prompt).map_err(JsValue::from)?
                };
                let name = if !name.trim().is_empty() {
                    name.trim().to_owned()
                } else if let Some(file) = photo {
                    file.name()
                        .rsplit_once('.')
                        .map_or_else(|| file.name(), |(stem, _)| stem.to_owned())
                } else {
                    prompt
                        .split_whitespace()
                        .take(7)
                        .collect::<Vec<_>>()
                        .join(" ")
                };
                Ok::<_, JsValue>(Project::new(name.chars().take(96).collect(), geometry))
            }
            .await;
            let mut state = app.borrow_mut();
            let _ = state.element("maker-create").remove_attribute("disabled");
            match result {
                Ok(project) => {
                    let index = state.projects.len();
                    state.entries.push(project.entry());
                    state.projects.push(project);
                    state.maker_selected = Some(index);
                    let stored = state.store_projects().is_ok();
                    state.render_maker();
                    state.render_categories();
                    state.render_library();
                    state.text(
                        "maker-status",
                        if stored {
                            state.language.pick(
                                "Created and saved. Name the parts or open your model.",
                                "बनाया और सहेजा। भागों के नाम दें या मॉडल खोलें।",
                            )
                        } else {
                            state.language.pick(
                                "Created for this session. Local storage is unavailable.",
                                "इस सत्र के लिए बनाया गया। स्थानीय स्टोरेज उपलब्ध नहीं है।",
                            )
                        },
                    );
                }
                Err(error) => state.text(
                    "maker-status",
                    &error.as_string().unwrap_or_else(|| {
                        "Model creation failed. Check the image or local Ollama connection.".into()
                    }),
                ),
            }
        });
    })?;
    let app = shared.clone();
    listen(&target("maker-parts"), "change", move |event: Event| {
        let Some(input) = event
            .target()
            .and_then(|target| target.dyn_into::<HtmlInputElement>().ok())
        else {
            return;
        };
        let Some(part) = input
            .get_attribute("data-rename")
            .and_then(|id| id.parse::<usize>().ok())
        else {
            return;
        };
        let name = input.value().trim().to_owned();
        if name.is_empty() {
            return;
        }
        let language = usize::from(input.lang() == "hi");
        let mut state = app.borrow_mut();
        if let Some(selected) = state.maker_selected
            && let Some(label) = state.projects[selected].labels.get_mut(part)
        {
            label[language] = name;
            let updated = state.projects[selected].entry();
            if let Some(index) = state.entries.iter().position(|item| item.id == updated.id) {
                state.entries[index] = updated;
                if index == state.entry {
                    state.render_parts();
                    state.render_readout();
                    state.render_info();
                    state.refresh_scene();
                }
            }
            let _ = state.store_projects();
        }
    })?;
    let app = shared.clone();
    listen(&target("maker-open"), "click", move |_: Event| {
        let index = {
            let state = app.borrow();
            let Some(project) = state
                .maker_selected
                .and_then(|index| state.projects.get(index))
            else {
                return;
            };
            state.dialog("maker-panel");
            state.entries.iter().position(|item| item.id == project.id)
        };
        if let Some(index) = index {
            go_to_entry(&app, index);
        }
    })?;
    let app = shared.clone();
    listen(&target("maker-export"), "click", move |_: Event| {
        let state = app.borrow();
        if let Some(project) = state
            .maker_selected
            .and_then(|index| state.projects.get(index))
            && let Ok(model) = project.model(&project.entry())
        {
            let scale = 80.0 / 2.8;
            let mut geometry = model.primitives;
            for mesh in &mut geometry {
                for vertex in mesh.vertices.as_chunks_mut::<12>().0 {
                    for component in &mut vertex[..3] {
                        *component *= scale;
                    }
                }
            }
            let bytes = crate::model::stl(&geometry);
            let _ = plate::download(
                &state.document,
                &bytes,
                &format!("{}.stl", project.id),
                "model/stl",
            );
        }
    })
}
