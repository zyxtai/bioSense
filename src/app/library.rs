use super::*;

impl App {
    pub(super) fn render_categories(&self) {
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

    pub(super) fn render_library(&self) {
        if !self.library_open() {
            return;
        }
        let cards = self.document.create_document_fragment();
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
            if !query.is_empty() && !self.search_names[index].contains(&query) {
                continue;
            }
            let button = self.document.create_element("button").unwrap();
            let _ = button.set_attribute("type", "button");
            let _ = button.set_attribute("data-entry", &index.to_string());
            let _ = button.set_attribute("aria-current", flag(index == self.entry));
            let image = self.document.create_element("img").unwrap();
            let _ = image.set_attribute("alt", "");
            let _ = image.set_attribute("loading", "lazy");
            let _ = image.set_attribute("decoding", "async");
            let _ = image.set_attribute("src", &asset(&item.thumb));
            let label = self.document.create_element("span").unwrap();
            label.set_text_content(Some(item.name(self.language)));
            let _ = button.append_child(&image);
            let _ = button.append_child(&label);
            let _ = cards.append_child(&button);
        }
        if cards.has_child_nodes() {
            let _ = host.append_child(&cards);
        } else {
            host.set_text_content(Some(
                self.language
                    .pick("No matching models.", "कोई मॉडल नहीं मिला।"),
            ));
        }
    }

    pub(super) fn library_open(&self) -> bool {
        self.element("library-panel")
            .unchecked_into::<web_sys::HtmlDialogElement>()
            .open()
    }

    pub(super) fn render_library_preview(&self, index: usize) {
        if self.preview_entry.replace(Some(index)) == Some(index) {
            return;
        }
        let entry = &self.entries[index];
        self.attr("preview-thumb", "src", &asset(&entry.thumb));
        self.text("preview-name", entry.name(self.language));
        let overview = self
            .language
            .pick(&entry.details.overview, &entry.details.overview_hi);
        self.text(
            "preview-copy",
            if overview.is_empty() {
                entry.group_name(self.language)
            } else {
                overview
            },
        );
        self.render_facts("preview-facts", &entry.details.facts);
        let visited = if index == self.entry {
            self.visited.len()
        } else {
            self.preference(&format!("progress-{}", entry.id))
                .unwrap_or_default()
                .split(',')
                .filter_map(|value| value.parse::<usize>().ok())
                .filter(|&part| part < entry.parts.len())
                .count()
        };
        self.text(
            "preview-progress",
            &self.progress_text(visited, entry.parts.len()),
        );
    }
}

impl App {
    pub(super) fn render_info(&self) {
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
        self.render_facts("info-facts", &details.facts);
    }

    fn render_facts(&self, id: &str, entries: &[[String; 3]]) {
        let facts = self.element(id);
        facts.set_text_content(None);
        for [en, value, hi] in entries {
            let title = self.document.create_element("dt").unwrap();
            title.set_text_content(Some(self.language.pick(en, hi)));
            let definition = self.document.create_element("dd").unwrap();
            definition.set_text_content(Some(value));
            let _ = facts.append_child(&title);
            let _ = facts.append_child(&definition);
        }
    }

    pub(super) fn render_progress(&self) {
        let total = self.current().parts.len();
        let value = self.progress_text(self.visited.len(), total);
        self.text("exploration-count", &value);
        self.attr("exploration-progress", "max", &total.max(1).to_string());
        self.attr(
            "exploration-progress",
            "value",
            &self.visited.len().to_string(),
        );
    }

    fn progress_text(&self, visited: usize, total: usize) -> String {
        let label = self.language.pick("explored", "खोजे");
        format!("{visited} / {total} {label}")
    }

    pub(super) fn choose_model(&self) {
        self.dialog("library-panel");
        if self.library_open() {
            self.render_categories();
            self.render_library();
            self.preview_entry.set(None);
            self.render_library_preview(self.entry);
            let _ = self
                .element("search")
                .unchecked_into::<HtmlInputElement>()
                .focus();
        }
    }
}

pub(super) fn search_name(entry: &Entry) -> String {
    format!("{} {}", entry.en.to_lowercase(), entry.hi.to_lowercase())
}

fn display_group(group: &str) -> &str {
    match group {
        "jungle" => "trees",
        "lab-glassware" => "science-lab",
        _ => group,
    }
}
