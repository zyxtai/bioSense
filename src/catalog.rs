#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

use serde::Deserialize;
use std::collections::HashMap;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Language {
    #[default]
    English,
    Hindi,
}

impl Language {
    pub fn pick<'a>(self, english: &'a str, hindi: &'a str) -> &'a str {
        match self {
            Self::English => english,
            Self::Hindi => hindi,
        }
    }

    pub fn code(self) -> &'static str {
        self.pick("en", "hi")
    }
}

#[derive(Deserialize)]
pub struct Entry {
    pub id: String,
    pub en: String,
    pub hi: String,
    pub group: String,
    pub path: String,
    pub thumb: String,
    pub parts: Vec<Part>,
    #[serde(default)]
    pub materials: HashMap<String, String>,
    #[serde(default)]
    pub view: View,
    #[serde(skip)]
    pub details: Details,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Details {
    pub tag: String,
    pub tag_hi: String,
    pub overview: String,
    pub overview_hi: String,
    pub outline: String,
    pub outline_hi: String,
    pub facts: Vec<[String; 3]>,
    pub know: String,
    pub know_hi: String,
    pub parts: HashMap<String, [String; 2]>,
}

#[derive(Deserialize)]
#[serde(default)]
pub struct View {
    pub az: f32,
    pub polar: f32,
    pub dist: f32,
}

impl Default for View {
    fn default() -> Self {
        Self {
            az: 0.0,
            polar: 1.43,
            dist: 5.0,
        }
    }
}

#[derive(Deserialize)]
pub struct Part {
    pub id: String,
    pub en: String,
    pub hi: String,
    #[serde(default)]
    pub kind_en: String,
    #[serde(default)]
    pub kind_hi: String,
    pub kind: String,
    pub color: Option<String>,
    pub at: Option<[f32; 3]>,
}

impl Entry {
    pub fn has_3d(&self) -> bool {
        self.path.ends_with(".glb")
            || matches!(self.group.as_str(), "science" | "diagrams" | "made")
    }

    pub fn name(&self, language: Language) -> &str {
        language.pick(&self.en, &self.hi)
    }

    pub fn group_name(&self, language: Language) -> &'static str {
        group_name(&self.group, language)
    }

    pub fn part_description<'a>(&'a self, part: &'a Part, language: Language) -> &'a str {
        self.details
            .parts
            .get(&part.id)
            .map(|[english, hindi]| language.pick(english, hindi))
            .filter(|text| !text.is_empty())
            .unwrap_or_else(|| part.description(language))
    }

    pub fn outline(&self, language: Language) -> String {
        let original = language.pick(&self.details.outline, &self.details.outline_hi);
        if !original.is_empty() {
            return original.to_owned();
        }
        let description = match self.id.as_str() {
            "animal" => language.pick("This cutaway shows a flexible outer membrane and a large central nucleus. The folded membranes beside the nucleus handle proteins and lipids.", "कटे हुए भाग में लचीली बाहरी झिल्ली और बीच में बड़ा केंद्रक दिखता है। केंद्रक के पास मुड़ी हुई झिल्लियाँ प्रोटीन और लिपिड बनाने में मदद करती हैं।"),
            "plant" => language.pick("A rigid wall surrounds the cell. The vacuole stores water, and the chloroplasts use light to make sugars.", "कोशिका को एक कठोर भित्ति घेरे रहती है। रिक्तिका पानी जमा करती है और हरितलवक प्रकाश से शर्करा बनाते हैं।"),
            "heart" => language.pick("The heart pumps blood through two circuits. The right chambers send blood to the lungs. The left chambers send it through the aorta to the body.", "हृदय दो मार्गों में रक्त पंप करता है। दाएँ कक्ष रक्त फेफड़ों तक भेजते हैं। बाएँ कक्ष महाधमनी से पूरे शरीर तक रक्त भेजते हैं।"),
            "dna" => language.pick("Two sugar-phosphate strands wind around one another. Pairs of bases form the rungs between them.", "दो शर्करा-फ़ॉस्फ़ेट लड़ियाँ एक-दूसरे के चारों ओर लिपटी हैं। उनके बीच क्षारकों की जोड़ियाँ सीढ़ियाँ बनाती हैं।"),
            "neuron" => language.pick("A neuron receives signals near the cell body and sends them down the axon to other cells.", "तंत्रिका कोशिका अपने कोशिका काय के पास संकेत ग्रहण करती है और अक्षतंतु से उन्हें दूसरी कोशिकाओं तक भेजती है।"),
            _ => "",
        };
        let mut text = format!("{}. {}", self.name(language), description);
        if !self.parts.is_empty() {
            let parts = self
                .parts
                .iter()
                .map(|part| part.name(language))
                .collect::<Vec<_>>()
                .join(", ");
            text.push_str(language.pick(" Parts to find: ", " खोजने के भाग: "));
            text.push_str(&parts);
            text.push('.');
        }
        text
    }
}

impl Part {
    pub fn name(&self, language: Language) -> &str {
        language.pick(&self.en, &self.hi)
    }

    pub fn description(&self, language: Language) -> &str {
        match self.id.as_str() {
            "nucleus" => language.pick(
                "Contains most of the cell’s DNA and helps regulate its activity.",
                "इसमें कोशिका का अधिकांश डीएनए होता है और यह उसकी गतिविधि को नियंत्रित करने में मदद करता है।",
            ),
            "er" => language.pick(
                "A network of membranes where many proteins and lipids are made or processed.",
                "झिल्लियों का जाल जहाँ कई प्रोटीन और लिपिड बनते हैं या संसाधित होते हैं।",
            ),
            "mito" => language.pick(
                "Uses energy from nutrients to produce ATP for the cell.",
                "पोषक तत्वों की ऊर्जा से कोशिका के लिए एटीपी बनाता है।",
            ),
            "aorta" => language.pick(
                "Carries oxygen-rich blood from the left ventricle into the body.",
                "बाएँ निलय से ऑक्सीजनयुक्त रक्त शरीर में ले जाती है।",
            ),
            "lv" => language.pick("Pumps blood into the aorta.", "रक्त को महाधमनी में पंप करता है।"),
            "ra" => language.pick(
                "Receives blood returning from the body.",
                "शरीर से लौटता रक्त ग्रहण करता है।",
            ),
            _ => language.pick(&self.kind_en, &self.kind_hi),
        }
    }

    pub fn pattern(&self) -> &'static [u32] {
        match self.kind.as_str() {
            "fluid" => &[28],
            "folds" | "branch" => &[35, 35, 35, 35, 35],
            "boundary" | "wall" | "strand" => &[75],
            "core" | "big" => &[90, 45, 65],
            "grains" | "rung" => &[22, 25, 22, 25, 22],
            _ => &[45, 30, 28],
        }
    }
}

pub fn entries() -> Result<Vec<Entry>, serde_json::Error> {
    let mut entries = model_entries()?;
    let mut details: HashMap<String, Details> =
        serde_json::from_str(include_str!("catalog_details.json"))?;
    for entry in &mut entries {
        entry.details = details.remove(&entry.id).unwrap_or_default();
    }
    Ok(entries)
}

pub fn model_entries() -> Result<Vec<Entry>, serde_json::Error> {
    serde_json::from_str(include_str!("catalog.json"))
}

pub fn group_name(group: &str, language: Language) -> &'static str {
    let (english, hindi) = match group {
        "cells" => ("Cells & molecules", "कोशिकाएँ और अणु"),
        "organs" => ("Human anatomy", "मानव शरीर रचना"),
        "diagrams" => ("Tactile diagrams", "स्पर्श चित्र"),
        "cells-and-viruses" => ("Microbiology", "सूक्ष्मजीव विज्ञान"),
        "animals" => ("Farm & forest animals", "खेत और जंगल के जानवर"),
        "wildlife" => ("Wildlife", "वन्यजीव"),
        "dinosaurs" => ("Dinosaurs", "डायनासोर"),
        "fossils-and-dinosaur-bones" => ("Fossils", "जीवाश्म"),
        "engines-and-motors" => ("Engines & motors", "इंजन और मोटर"),
        "instruments" => ("Musical instruments", "वाद्य यंत्र"),
        "space" => ("Space", "अंतरिक्ष"),
        "trees" | "jungle" => ("Plants & fungi", "पौधे और कवक"),
        "food" => ("Food", "भोजन"),
        "lab-glassware" | "science-lab" => ("Laboratory", "प्रयोगशाला"),
        "sealife" => ("Sea life", "समुद्री जीवन"),
        "windmills-and-watermills" => ("Windmills & watermills", "पवन-चक्की और जल-चक्की"),
        "made" => ("My models", "मेरे मॉडल"),
        "science" => ("Science illustrations", "विज्ञान चित्र"),
        _ => ("All models", "सभी मॉडल"),
    };
    language.pick(english, hindi)
}

pub fn braille(text: &str) -> String {
    const LETTERS: [u8; 26] = [
        1, 3, 9, 25, 17, 11, 27, 19, 10, 26, 5, 7, 13, 29, 21, 15, 31, 23, 14, 30, 37, 39, 58, 45,
        61, 53,
    ];
    let mut output = String::new();
    let mut numeric = false;
    for character in text.chars() {
        if character.is_ascii_digit() {
            if !numeric {
                output.push('⠼');
            }
            let index = (character as usize - '0' as usize + 9) % 10;
            output.push(char::from_u32(0x2800 + u32::from(LETTERS[index])).unwrap());
            numeric = true;
            continue;
        }
        numeric = false;
        let letter = character.to_ascii_lowercase();
        if letter.is_ascii_lowercase() {
            if character.is_ascii_uppercase() {
                output.push('⠠');
            }
            let index = letter as usize - 'a' as usize;
            output.push(char::from_u32(0x2800 + u32::from(LETTERS[index])).unwrap());
        } else {
            output.push(match character {
                '-' | '–' => '⠤',
                ',' => '⠂',
                '.' => '⠲',
                ':' => '⠒',
                '\'' | '’' => '⠄',
                _ => '⠀',
            });
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn catalog_has_unique_ids_and_material_mappings() {
        let catalog = entries().unwrap();
        assert_eq!(catalog[0].id, "animal");
        let mut ids = HashSet::new();
        for item in catalog {
            assert!(ids.insert(item.id));
            assert!(
                item.path.starts_with("models/")
                    || item.path.starts_with("plates/")
                    || item.path.starts_with("cutouts/")
            );
            assert!(
                item.materials
                    .values()
                    .all(|id| item.parts.iter().any(|part| part.id == *id))
            );
        }
    }

    #[test]
    fn english_braille_encodes_capitals_and_numbers() {
        assert_eq!(braille("A 12"), "⠠⠁⠀⠼⠁⠃");
    }
}
