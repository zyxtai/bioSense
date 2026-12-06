use crate::{
    catalog::{Details, Entry, Part, View},
    model::{Geometry, Model},
    procedural::Builder,
};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{Request, RequestInit, Response, Window};

#[derive(Serialize, Deserialize, Clone)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub labels: Vec<[String; 2]>,
    pub geometry: Shape,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Shape {
    Primitives {
        parts: Vec<Primitive>,
    },
    Photo {
        width: u32,
        height: u32,
        pixels: Vec<u8>,
    },
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Primitive {
    pub shape: Form,
    pub name: String,
    pub color: u32,
    pub position: [f32; 3],
    pub size: [f32; 3],
}

#[derive(Serialize, Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum Form {
    Sphere,
    Box,
    Cylinder,
    Cone,
    Ring,
}

impl Project {
    pub fn new(name: String, geometry: Shape) -> Self {
        let labels = match &geometry {
            Shape::Primitives { parts } => parts
                .iter()
                .map(|part| [part.name.clone(), part.name.clone()])
                .collect(),
            Shape::Photo { .. } => vec![
                ["Upper left".into(), "ऊपर बायाँ".into()],
                ["Upper right".into(), "ऊपर दायाँ".into()],
                ["Lower left".into(), "नीचे बायाँ".into()],
                ["Lower right".into(), "नीचे दायाँ".into()],
            ],
        };
        let id = format!(
            "made-{:x}-{:x}",
            js_sys::Date::now() as u64,
            (js_sys::Math::random() * 65536.0) as u32
        );
        Self {
            id,
            name,
            labels,
            geometry,
        }
    }

    pub fn entry(&self) -> Entry {
        Entry {
            id: self.id.clone(),
            en: self.name.clone(),
            hi: self.name.clone(),
            path: format!("made:{}", self.id),
            thumb: "favicon.svg".into(),
            group: "made".into(),
            materials: HashMap::new(),
            view: View {
                az: 0.22,
                polar: 1.30,
                dist: 5.1,
            },
            parts: self
                .labels
                .iter()
                .enumerate()
                .map(|(index, [en, hi])| Part {
                    id: index.to_string(),
                    en: en.clone(),
                    hi: hi.clone(),
                    kind_en: "Custom part".into(),
                    kind_hi: "बनाया गया भाग".into(),
                    kind: "core".into(),
                    color: None,
                    at: None,
                })
                .collect(),
            details: Details::default(),
        }
    }

    pub fn model(&self, entry: &Entry) -> Result<Model, String> {
        match &self.geometry {
            Shape::Primitives { parts } => {
                let mut builder = Builder::new(entry);
                for (index, part) in parts.iter().enumerate() {
                    let id = index.to_string();
                    let center = Vec3::from_array(part.position)
                        .clamp(Vec3::splat(-12.0), Vec3::splat(12.0));
                    let size = Vec3::from_array(part.size)
                        .abs()
                        .clamp(Vec3::splat(0.06), Vec3::splat(8.0));
                    let radius = size.x / 2.0;
                    let ends = [
                        center - Vec3::Y * size.y * 0.5,
                        center + Vec3::Y * size.y * 0.5,
                    ];
                    match part.shape {
                        Form::Sphere => builder.sphere(&id, part.color, center, radius),
                        Form::Box => builder.cuboid(&id, part.color, center, size),
                        Form::Cylinder => {
                            builder.cylinder(&id, part.color, ends[0], ends[1], radius)
                        }
                        Form::Cone => builder.lathe(
                            &id,
                            part.color,
                            ends,
                            &[(0.0, 0.0), (radius, 0.0), (0.0, 1.0)],
                            1.0,
                        ),
                        Form::Ring => builder.ring(
                            &id,
                            part.color,
                            center,
                            Vec3::Z,
                            radius,
                            (size.y * 0.18).min(radius * 0.5),
                        ),
                    }
                }
                builder.finish()
            }
            Shape::Photo {
                width,
                height,
                pixels,
            } => photo_mesh(entry, *width, *height, pixels),
        }
    }
}

pub fn describe(prompt: &str) -> Result<Shape, String> {
    const WORDS: &[(Form, &[&str])] = &[
        (
            Form::Sphere,
            &[
                "sphere",
                "ball",
                "globe",
                "oval",
                "planet",
                "कोशिका",
                "गोला",
            ],
        ),
        (
            Form::Box,
            &["box", "block", "cube", "base", "plate", "panel", "घन"],
        ),
        (
            Form::Cylinder,
            &["cylinder", "tube", "rod", "pillar", "नली"],
        ),
        (Form::Cone, &["cone", "funnel", "शंकु"]),
        (Form::Ring, &["ring", "torus", "loop", "halo", "छल्ला"]),
    ];
    const COLORS: &[(&str, u32)] = &[
        ("blue", 0x4b91d1),
        ("red", 0xdd6251),
        ("orange", 0xec9d4d),
        ("yellow", 0xe9cf63),
        ("green", 0x64b680),
        ("purple", 0x9d78c9),
        ("pink", 0xe689b3),
        ("white", 0xe8e7df),
        ("black", 0x36363c),
        ("grey", 0x92a19b),
        ("gray", 0x92a19b),
        ("gold", 0xdab267),
    ];
    let normalized = prompt
        .to_lowercase()
        .replace(" with ", ",")
        .replace(" and ", ",")
        .replace(" plus ", ",")
        .replace(';', ",");
    let mut parts = Vec::new();
    for section in normalized.split(',') {
        let words = section
            .split_whitespace()
            .map(|word| word.trim_matches(|c: char| !c.is_alphanumeric()));
        let mut color = None;
        for word in words {
            if let Some((_, value)) = COLORS.iter().find(|(name, _)| *name == word) {
                color = Some(*value);
            }
            if let Some((shape, _)) = WORDS.iter().find(|(_, keys)| keys.contains(&word)) {
                let index = parts.len();
                let position = if matches!(shape, Form::Ring) {
                    [0.0, 0.0, 0.0]
                } else {
                    [if index == 0 { 0.0 } else { 0.58 * index as f32 }, 0.0, 0.0]
                };
                let width = if index == 0 {
                    1.3
                } else if matches!(shape, Form::Ring) {
                    1.61
                } else {
                    0.69
                };
                parts.push(Primitive {
                    shape: *shape,
                    name: word.to_owned(),
                    color: color.unwrap_or([0x74a5cb, 0xecad56, 0x71b293][index % 3]),
                    position,
                    size: [width, width, width],
                });
            }
        }
    }
    if parts.is_empty() {
        return Err("Describe one or more shapes, such as a green sphere with a gold ring, or enable local AI for an open-ended description.".into());
    }
    Ok(Shape::Primitives { parts })
}

pub fn photo(bytes: &[u8]) -> Result<Shape, String> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|error| error.to_string())?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let image = reader
        .decode()
        .map_err(|error| error.to_string())?
        .thumbnail(58, 58)
        .into_rgba8();
    let (width, height) = image.dimensions();
    if width < 3 || height < 3 {
        return Err("Choose a photograph at least three pixels wide and tall.".into());
    }
    Ok(Shape::Photo {
        width,
        height,
        pixels: image.into_raw(),
    })
}

fn photo_mesh(entry: &Entry, width: u32, height: u32, pixels: &[u8]) -> Result<Model, String> {
    if !(3..=58).contains(&width)
        || !(3..=58).contains(&height)
        || pixels.len() != (width * height * 4) as usize
    {
        return Err("Stored photo geometry is invalid.".into());
    }
    let px = |x: u32, y: u32| -> [u8; 4] {
        let offset = ((y * width + x) * 4) as usize;
        pixels[offset..offset + 4].try_into().unwrap()
    };
    let corner = px(0, 0);
    let alpha = pixels.as_chunks::<4>().0.iter().any(|pixel| pixel[3] < 180);
    let color_mask = |pixel: [u8; 4]| {
        if alpha {
            pixel[3] >= 170
        } else {
            (0..3)
                .map(|i| (i32::from(pixel[i]) - i32::from(corner[i])).pow(2))
                .sum::<i32>()
                > 35 * 35
        }
    };
    let keep = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| color_mask(**pixel))
        .count();
    let full = keep < (width * height / 12) as usize;
    let ratio = height as f32 / width as f32;
    let mut geometry = Vec::new();
    for section in 0..4 {
        let mut points = Vec::new();
        let mut triangles = Vec::new();
        let mut colors = Vec::new();
        for y in 0..height - 1 {
            for x in 0..width - 1 {
                let slot = usize::from(x >= width / 2) + usize::from(y >= height / 2) * 2;
                if slot != section {
                    continue;
                }
                let samples = [px(x, y), px(x + 1, y), px(x + 1, y + 1), px(x, y + 1)];
                if !full && samples.iter().filter(|sample| color_mask(**sample)).count() < 2 {
                    continue;
                }
                let index = points.len() as u32;
                for (index, sample) in samples.into_iter().enumerate() {
                    let col = x + u32::from(index == 1 || index == 2);
                    let row = y + u32::from(index >= 2);
                    let light = (f32::from(sample[0]) * 0.2126
                        + f32::from(sample[1]) * 0.7152
                        + f32::from(sample[2]) * 0.0722)
                        / 255.0;
                    let position = Vec3::new(
                        2.0 * col as f32 / (width - 1) as f32 - 1.0,
                        ratio * (1.0 - 2.0 * row as f32 / (height - 1) as f32),
                        0.07 + light * 0.23,
                    );
                    points.push(position);
                    let [r, g, b, _] = sample.map(|value| (f32::from(value) / 255.0).powf(2.2));
                    colors.push([r, g, b, 1.0]);
                }
                for i in 0..4 {
                    let point = points[index as usize + i];
                    points.push(Vec3::new(point.x, point.y, -0.07));
                    colors.push([0.28, 0.27, 0.24, 1.0]);
                }
                triangles.extend([
                    index,
                    index + 2,
                    index + 1,
                    index,
                    index + 3,
                    index + 2,
                    index + 4,
                    index + 5,
                    index + 6,
                    index + 4,
                    index + 6,
                    index + 7,
                ]);
                for edge in 0..4 {
                    let a = index + edge;
                    let b = index + (edge + 1) % 4;
                    triangles.extend([a, b, a + 4, b, b + 4, a + 4]);
                }
            }
        }
        if !points.is_empty() {
            let mut mesh = Geometry::new(points, triangles, [1.0; 4], Some(section));
            for (vertex, color) in mesh.vertices.as_chunks_mut::<12>().0.iter_mut().zip(colors) {
                vertex[8..12].copy_from_slice(&color);
            }
            geometry.push(mesh);
        }
    }
    Model::from_geometry(geometry, entry)
}

pub async fn local_description(window: &Window, prompt: &str) -> Result<Shape, JsValue> {
    let tags = fetch(window, "http://localhost:11434/api/tags", None).await?;
    let model = tags["models"]
        .as_array()
        .and_then(|models| {
            models
                .iter()
                .find(|model| {
                    model["name"]
                        .as_str()
                        .is_some_and(|name| name.contains("qwen"))
                })
                .or_else(|| models.first())
        })
        .and_then(|model| model["name"].as_str())
        .ok_or("Ollama reports no installed model.")?;
    let body = serde_json::json!({
        "model": model, "stream": false, "format": "json", "think": false,
        "messages": [
            { "role": "system", "content": "Create a 3D scene as a JSON object with a parts array of 1 to 24 items. Each item must have shape (sphere, box, cylinder, cone, or ring), name, color (24-bit decimal RGB integer), position (x,y,z array in -8 to 8), size (x,y,z array in 0.06 to 8). Return JSON only." },
            { "role": "user", "content": prompt }
        ]
    });
    let answer = fetch(
        window,
        "http://localhost:11434/api/chat",
        Some(&body.to_string()),
    )
    .await?;
    let content = answer["message"]["content"]
        .as_str()
        .ok_or("Ollama returned no model geometry.")?;
    #[derive(Deserialize)]
    struct Generated {
        parts: Vec<Primitive>,
    }
    let Generated { mut parts } =
        serde_json::from_str(content).map_err(|error| error.to_string())?;
    if parts.is_empty() || parts.len() > 24 {
        return Err("Ollama returned a model outside the supported part count.".into());
    }
    for part in &mut parts {
        part.name = part.name.chars().take(80).collect();
        if part.name.trim().is_empty()
            || !part
                .position
                .into_iter()
                .chain(part.size)
                .all(f32::is_finite)
        {
            return Err("Ollama returned an invalid part.".into());
        }
    }
    Ok(Shape::Primitives { parts })
}

async fn fetch(
    window: &Window,
    url: &str,
    body: Option<&str>,
) -> Result<serde_json::Value, JsValue> {
    let options = RequestInit::new();
    if let Some(body) = body {
        options.set_method("POST");
        options.set_body(&body.into());
    }
    let request = Request::new_with_str_and_init(url, &options)?;
    if body.is_some() {
        request.headers().set("content-type", "application/json")?;
    }
    let response = JsFuture::from(window.fetch_with_request(&request))
        .await?
        .dyn_into::<Response>()?;
    if !response.ok() {
        return Err(format!("Ollama returned HTTP {}.", response.status()).into());
    }
    let response = JsFuture::from(response.text()?)
        .await?
        .as_string()
        .ok_or("Ollama returned unreadable data.")?;
    serde_json::from_str(&response).map_err(|error| error.to_string().into())
}
