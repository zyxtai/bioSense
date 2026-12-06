use super::*;

impl App {
    pub(super) fn render_maker(&self) {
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

pub(super) fn install_maker(shared: &Shared) -> Result<(), JsValue> {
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
                .element("maker-mode-photo")
                .unchecked_into::<HtmlInputElement>()
                .checked()
                .then(|| state.element("maker-photo"))
                .and_then(|input| input.unchecked_into::<HtmlInputElement>().files())
                .and_then(|files| files.item(0));
            let ai = state
                .element("maker-ai")
                .unchecked_into::<HtmlInputElement>()
                .checked();
            if state
                .element("maker-mode-photo")
                .unchecked_into::<HtmlInputElement>()
                .checked()
                && photo.is_none()
            {
                state.attr("maker-status", "data-state", "error");
                state.text(
                    "maker-status",
                    state
                        .language
                        .pick("Choose a photograph first.", "पहले फ़ोटो चुनें।"),
                );
                return;
            }
            state.attr("maker-status", "data-state", "working");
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
                    match JsFuture::from(model_worker::decode_photo(file)).await {
                        Ok(json) => {
                            serde_json::from_str(&json.as_string().ok_or("Missing photo relief")?)
                                .map_err(|error| error.to_string())?
                        }
                        Err(_) => {
                            let buffer = JsFuture::from(file.array_buffer()).await?;
                            maker::photo(&js_sys::Uint8Array::new(&buffer).to_vec())
                                .map_err(JsValue::from)?
                        }
                    }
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
                    state.attr("maker-status", "data-state", "done");
                    let index = state.projects.len();
                    let entry = project.entry();
                    state.search_names.push(search_name(&entry));
                    state.entries.push(entry);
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
                Err(error) => {
                    state.attr("maker-status", "data-state", "error");
                    state.text(
                        "maker-status",
                        &error.as_string().unwrap_or_else(|| {
                            "Model creation failed. Check the image or local Ollama connection."
                                .into()
                        }),
                    );
                }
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
