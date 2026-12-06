mod authoring;
mod interaction;
mod library;
mod loading;
mod rendering;

use authoring::install_maker;
use interaction::{install_camera, install_viewport};
use library::search_name;
use loading::{go_to_entry, load_glove, open_entry};

use crate::{
    catalog::{self, Entry, Language},
    feedback::{self, Feedback},
    hand::{BONES, HandControl, HandFrame},
    maker::{self, Project},
    model::Model,
    model_worker::{self, DecodedModel},
    offline,
    plate::{self, Plate},
    procedural,
    scene::{PickPoll, Scene},
};
use glam::Vec2;
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet, VecDeque},
    rc::{Rc, Weak},
};
use wasm_bindgen::{JsCast, JsValue, prelude::*};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{
    AbortController, AbortSignal, Document, Element, Event, EventTarget, HtmlCanvasElement,
    HtmlElement, HtmlInputElement, HtmlVideoElement, KeyboardEvent, PointerEvent, Response,
    WheelEvent, Window,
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
    search_names: Vec<String>,
    dom: HashMap<String, Element>,
    handle: Weak<RefCell<App>>,
    frame_requested: Cell<bool>,
    preview_entry: Cell<Option<usize>>,
    scene_dirty: Cell<bool>,
    markers: Vec<Element>,
    overlay_colors: OverlayColors,
    language: Language,
    entry: usize,
    part: Option<usize>,
    scene: Option<Scene>,
    feedback: Feedback,
    request: u64,
    pending: Option<AbortController>,
    offline_started: bool,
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
    auto_tick: Option<(i32, Closure<dyn FnMut()>)>,
    trail: VecDeque<Vec2>,
    glove: Option<Scene>,
    glove_pending: Option<AbortController>,
    finger: usize,
    projects: Vec<Project>,
    maker_selected: Option<usize>,
}

#[derive(Default)]
struct OverlayColors {
    fingertip: String,
    pinch: String,
    trail: String,
}

pub fn start() -> Result<(), JsValue> {
    let window = web_sys::window().ok_or("Window is unavailable")?;
    let document = window.document().ok_or("Document is unavailable")?;
    let root = document
        .document_element()
        .ok_or("Document has no root element")?;
    if root.has_attribute("data-biosense") {
        return Ok(());
    }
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
    let nodes = document.query_selector_all("[id]")?;
    let dom = (0..nodes.length())
        .filter_map(|i| nodes.get(i)?.dyn_into::<Element>().ok())
        .map(|node| (node.id(), node))
        .collect();
    let search_names = entries.iter().map(search_name).collect();
    let app = Rc::new(RefCell::new(App {
        window,
        document,
        entries,
        search_names,
        dom,
        handle: Weak::new(),
        frame_requested: Cell::default(),
        preview_entry: Cell::default(),
        scene_dirty: Cell::default(),
        markers: Vec::new(),
        overlay_colors: OverlayColors::default(),
        language,
        entry: initial,
        part: None,
        scene,
        feedback: Feedback::default(),
        request: 0,
        pending: None,
        offline_started: false,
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
        auto_tick: None,
        trail: VecDeque::new(),
        glove: None,
        glove_pending: None,
        finger: 1,
        projects,
        maker_selected: None,
    }));
    app.borrow_mut().handle = Rc::downgrade(&app);
    install_events(&app)?;
    root.set_attribute("data-biosense", "ready")?;
    app.borrow_mut().restore_settings();
    app.borrow_mut().localize();
    open_entry(&app, initial);
    Ok(())
}

impl App {
    fn element(&self, id: &str) -> Element {
        self.dom.get(id).expect(id).clone()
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

    fn localize(&mut self) {
        let language = self.language;
        if let Some(html) = self.document.document_element() {
            let _ = html.set_attribute("lang", language.code());
        }
        for (id, english, hindi) in [
            ("library-title", "Model library", "मॉडल संग्रह"),
            ("readout-toggle", "Parts", "भाग"),
            ("view-options-label", "View controls", "दृश्य नियंत्रण"),
            ("maker-source-title", "Model input", "मॉडल का स्रोत"),
            ("maker-text-label", "Description", "विवरण"),
            ("maker-photo-mode-label", "Photograph", "फ़ोटो"),
            ("maker-name-label", "Model name", "मॉडल का नाम"),
            ("maker-prompt-label", "Describe a model", "मॉडल का वर्णन करें"),
            (
                "maker-ai-label",
                "Use a local Ollama model",
                "स्थानीय Ollama मॉडल का उपयोग करें",
            ),
            ("maker-upload-label", "Choose a photograph", "फ़ोटो चुनें"),
            ("wear-simulation", "Simulated actuators", "सिमुलेटेड एक्ट्यूएटर"),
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
        if self.library_open() {
            self.render_categories();
            self.render_library();
        }
        self.render_entry();
        self.render_parts();
        self.render_readout();
        self.render_info();
        self.hidden(
            "welcome",
            self.preference("started").as_deref() == Some("yes"),
        );
    }

    fn render_entry(&self) {
        let entry = self.current();
        self.text("model-title", entry.name(self.language));
        self.text("choose-model", entry.name(self.language));
        let library = self.language.pick("Model library", "मॉडल संग्रह");
        self.attr(
            "choose-model",
            "aria-label",
            &format!("{library} · {}", entry.name(self.language)),
        );
        self.attr("choose-model", "title", library);
        self.hidden("loading-poster", self.loaded || self.failed);
        if !self.loaded
            && self
                .element("loading-poster")
                .get_attribute("src")
                .as_deref()
                != Some(&asset(&entry.thumb))
        {
            self.attr("loading-poster", "src", &asset(&entry.thumb));
        }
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

    fn render_parts(&mut self) {
        let host = self.element("parts");
        let markers = self.element("markers");
        host.set_text_content(None);
        markers.set_text_content(None);
        self.markers.clear();
        for (index, part) in self.entries[self.entry].parts.iter().enumerate() {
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

            marker.set_class_name("marker");
            marker.set_text_content(Some(&(index + 1).to_string()));
            let _ = markers.append_child(&marker);
            self.markers.push(marker);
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
            "wear-contact",
            part.map_or_else(
                || self.language.pick("No contact", "स्पर्श नहीं"),
                |part| part.name(self.language),
            ),
        );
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
        self.pick_touch(force);
    }

    fn pick_touch(&mut self, force: bool) {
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
        if anchor.is_some() || self.plate_flat || self.cutout {
            if let Some(scene) = &self.scene {
                scene.cancel_pick();
            }
            self.select_part(anchor, true);
        } else if let Some(scene) = &self.scene {
            if force {
                let selection = scene.pick(self.cursor, self.current());
                self.select_part(selection, true);
            } else {
                match scene.queue_pick(self.cursor, self.current()) {
                    PickPoll::Waiting => self.request_frame(),
                    PickPoll::Ready(_, part) => self.select_part(part, true),
                    PickPoll::Idle => {}
                }
            }
        }
    }

    fn select_part(&mut self, selection: Option<usize>, feedback: bool) {
        if self.part == selection {
            return;
        }
        self.part = selection;
        if selection.is_none() {
            self.feedback.clear_contact(&self.window);
        }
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
}

fn install_events(shared: &Shared) -> Result<(), JsValue> {
    let target = |id| -> EventTarget { shared.borrow().element(id).into() };
    let window: EventTarget = shared.borrow().window.clone().into();

    let app = shared.clone();
    listen(&target("catalog"), "click", move |event: Event| {
        if let Some(index) = data_index(&event, "data-entry") {
            app.borrow().dialog("library-panel");
            go_to_entry(&app, index);
        }
    })?;
    let app = shared.clone();
    listen(&target("catalog"), "focusin", move |event: Event| {
        if let Some(index) = data_index(&event, "data-entry") {
            app.borrow().render_library_preview(index);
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
    let app = shared.clone();
    listen(
        &target("canvas"),
        "webglcontextlost",
        move |event: Event| {
            event.prevent_default();
            let mut app = app.borrow_mut();
            app.request += 1;
            if let Some(pending) = app.pending.take() {
                pending.abort();
            }
            app.scene = None;
            app.loaded = true;
            app.failed = true;
            app.attr("plate", "src", &asset(&app.current().thumb));
            app.hidden("plate", false);
            app.render_entry();
        },
    )?;
    let app = shared.clone();
    listen(
        &target("canvas"),
        "webglcontextrestored",
        move |_: Event| {
            let index = {
                let mut app = app.borrow_mut();
                if let Ok(mut scene) = Scene::new(app.element("canvas").unchecked_into()) {
                    scene.set_look(&app.setting("look"));
                    app.scene = Some(scene);
                }
                app.entry
            };
            open_entry(&app, index);
        },
    )?;
    let app = shared.clone();
    listen(&window, "pagehide", move |_: Event| {
        let mut app = app.borrow_mut();
        if app.camera_enabled {
            app.camera_request += 1;
            app.camera_enabled = false;
            app.camera_ready = false;
            app.hand_visible = false;
            app.show_cursor = false;
            app.hand.reset();
            stop_hand_tracking(&app.video());
            app.render_camera();
            app.render_cursor();
        }
        let window = app.window.clone();
        app.feedback.stop(&window);
    })?;
    install_viewport(shared, &target("viewport"))?;
    install_camera(shared, &target("camera"))?;
    install_offline(shared, &target("offline-download"))?;
    install_toolbar(shared)?;
    install_maker(shared)?;
    Ok(())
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
                    "partial" => format!(
                        "{} {done:.0} / {total:.0}. {}",
                        state.language.pick("Saved", "सहेजे"),
                        state.language.pick(
                            "Retry to download the remaining files.",
                            "बाकी फ़ाइलें डाउनलोड करने के लिए फिर कोशिश करें।"
                        ),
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
                if matches!(kind.as_str(), "done" | "error" | "partial") {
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
    let callback = Closure::<dyn FnMut(E)>::new(callback).into_js_value();
    target.add_event_listener_with_callback(name, callback.unchecked_ref())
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

fn flag(value: bool) -> &'static str {
    if value { "true" } else { "false" }
}

fn point_style(point: Vec2) -> String {
    format!("left:{:.2}%;top:{:.2}%", point.x * 100.0, point.y * 100.0)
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
                    if id == "theme"
                        && let Ok(Some(style)) = self.window.get_computed_style(&html)
                    {
                        let color = |token| style.get_property_value(token).unwrap_or_default();
                        self.overlay_colors = OverlayColors {
                            fingertip: color("--accent-text"),
                            pinch: color("--caution"),
                            trail: color("--touch-trail"),
                        };
                    }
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
    listen(&target("readout-toggle"), "click", move |_: Event| {
        let app = app.borrow();
        let panel = app.element("readout-panel");
        let open = app
            .window
            .get_computed_style(&panel)
            .ok()
            .flatten()
            .and_then(|style| style.get_property_value("display").ok())
            .is_some_and(|display| display != "none");
        app.attr("readout-panel", "data-open", flag(!open));
        app.attr("readout-toggle", "aria-expanded", flag(!open));
        if !open && !app.element("wear-panel").has_attribute("hidden") {
            app.hidden("wear-panel", true);
            app.attr("wear-toggle", "aria-expanded", "false");
        }
    })?;
    let app = shared.clone();
    listen(&target("auto-rotate"), "click", move |_: Event| {
        let mut state = app.borrow_mut();
        state.auto_rotate = !state.auto_rotate;
        state.attr("auto-rotate", "aria-pressed", flag(state.auto_rotate));
        if !state.auto_rotate {
            if let Some((timer, _)) = state.auto_tick.take() {
                state.window.clear_interval_with_handle(timer);
            }
            return;
        }
        let handle = Rc::downgrade(&app);
        let tick = Closure::<dyn FnMut()>::new(move || {
            let Some(shared) = handle.upgrade() else {
                return;
            };
            let mut app = shared.borrow_mut();
            if !app.loaded
                || app.drag.is_some()
                || app.camera_enabled
                || !app.current().has_3d()
                || app.plate_flat
                || app.cutout
                || app.document.hidden()
            {
                return;
            }
            if let Some(scene) = &mut app.scene {
                scene.rotate(-0.23, 0.0);
            }
            app.refresh_scene();
        });
        if let Ok(timer) = state
            .window
            .set_interval_with_callback_and_timeout_and_arguments_0(
                tick.as_ref().unchecked_ref(),
                34,
            )
        {
            state.auto_tick = Some((timer, tick));
        }
    })?;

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
            let state = app.borrow();
            let open = state.element("wear-panel").has_attribute("hidden");
            state.hidden("wear-panel", !open);
            state.attr("wear-toggle", "aria-expanded", flag(open));
            if open {
                state
                    .element("readout-panel")
                    .remove_attribute("data-open")
                    .ok();
                state.attr("readout-toggle", "aria-expanded", "false");
            }
            if open && let Some(glove) = &state.glove {
                glove.draw(None);
            }
            open && state.glove.is_none() && state.glove_pending.is_none()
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
