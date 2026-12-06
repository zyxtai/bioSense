use crate::{
    catalog::Entry,
    model::{Geometry, Model, SurfaceMap},
};
use glam::{Vec2, Vec3};
use serde::Deserialize;
use wasm_bindgen::JsValue;
use web_sys::Window;

#[derive(Deserialize)]
pub struct Plate {
    #[serde(flatten)]
    main: Relief,
    #[serde(rename = "keyCard")]
    key_card: Option<Relief>,
    map: LabelImage,
}

#[derive(Deserialize)]
struct Relief {
    w: f32,
    d: f32,
    h: f32,
    png: String,
}

#[derive(Deserialize)]
struct LabelImage {
    png: String,
}

pub struct LoadedPlate {
    pub model: Model,
    pub stl: Vec<u8>,
    pub flat: String,
    pub ratio: f32,
}

impl Plate {
    pub fn build(self, window: &Window, entry: &Entry) -> Result<LoadedPlate, String> {
        let height = decode_png(window, &self.main.png)?;
        let main = &self.main;
        let label = decode_png(window, &self.map.png)?;
        let mut meshes = vec![relief_geometry(
            main,
            &height,
            Vec3::ZERO,
            [0.84, 0.80, 0.72, 1.0],
        )?];
        let mut max_x = main.w * 0.5;
        let mut max_y = main.h;
        if let Some(key) = &self.key_card {
            let center = Vec3::new(
                main.w * 0.5 + 16.0 + key.w * 0.5,
                0.0,
                (main.d - key.d) * 0.5,
            );
            meshes.push(relief_geometry(
                key,
                &decode_png(window, &key.png)?,
                center,
                [0.83, 0.30, 0.11, 1.0],
            )?);
            max_x = center.x + key.w * 0.5;
            max_y = max_y.max(key.h);
        }
        let stl = crate::model::stl(&meshes);
        let extents = [
            Vec3::new(-main.w * 0.5, -1.2, -main.d * 0.5),
            Vec3::new(max_x, max_y, main.d * 0.5),
        ];
        let mut model = Model::from_geometry(meshes, entry)?;
        let origin = (extents[0] + extents[1]) * 0.5;
        let scale = 2.8 / (extents[1] - extents[0]).max_element();
        let min = (extents[0] - origin) * scale;
        model.surface = Some(SurfaceMap {
            origin: Vec2::new(min.x, min.z),
            extent: Vec2::new(main.w, main.d) * scale,
            width: label.width(),
            depth: label.height(),
            data: label.pixels().map(|pixel| pixel[0]).collect(),
        });
        for (anchor, part) in model.anchors.iter_mut().zip(&entry.parts) {
            *anchor = part.at.map(|[x, y, _]| {
                let y = 1.0 - y;
                (Vec3::new(main.w * (x - 0.5), main.h + 2.0, main.d * (y - 0.5)) - origin) * scale
            });
        }
        let flat = flat_image(window, &height)?;
        Ok(LoadedPlate {
            model,
            stl,
            flat,
            ratio: main.w / main.d,
        })
    }
}

fn decode_png(window: &Window, uri: &str) -> Result<image::RgbaImage, String> {
    let encoded = uri
        .strip_prefix("data:image/png;base64,")
        .ok_or("Expected a PNG data URL")?;
    let raw = window.atob(encoded).map_err(|_| "Invalid Base64 image")?;
    let bytes = raw.chars().map(|value| value as u8).collect::<Vec<_>>();
    let image = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
        .map_err(|error| error.to_string())?;
    Ok(image.into_rgba8())
}

fn flat_image(window: &Window, image: &image::RgbaImage) -> Result<String, String> {
    let mut output = image::RgbImage::new(image.width(), image.height());
    let at = |x, y| height_at(image, x, y);
    for (x, y, pixel) in output.enumerate_pixels_mut() {
        let light = 0.55 * (at(x, y) - at(x.saturating_sub(1), y))
            + 0.55 * (at(x, y) - at(x, y.saturating_sub(1)));
        let shade = (0.59 + at(x, y) * 0.32 + light).clamp(0.2, 1.0);
        *pixel = image::Rgb([244.0, 235.0, 212.0].map(|value| (value * shade) as u8));
    }
    let mut result = std::io::Cursor::new(Vec::new());
    output
        .write_to(&mut result, image::ImageFormat::Png)
        .map_err(|error| error.to_string())?;
    let raw = result
        .into_inner()
        .into_iter()
        .map(char::from)
        .collect::<String>();
    let base64 = window
        .btoa(&raw)
        .map_err(|_| "Could not encode the flat diagram")?;
    Ok(format!("data:image/png;base64,{base64}"))
}

fn height_at(image: &image::RgbaImage, x: u32, y: u32) -> f32 {
    let pixel = image.get_pixel(x, y);
    f32::from(u16::from_be_bytes([pixel[0], pixel[1]])) / 65_535.0
}

fn relief_geometry(
    relief: &Relief,
    image: &image::RgbaImage,
    offset: Vec3,
    color: [f32; 4],
) -> Result<Geometry, String> {
    let (width, height) = image.dimensions();
    if width < 2
        || height < 2
        || ![relief.w, relief.d, relief.h]
            .into_iter()
            .all(|value| value.is_finite() && value > 0.0)
    {
        return Err("Invalid tactile plate dimensions".into());
    }
    let mut points = Vec::with_capacity((width * height + 4 * (width + height)) as usize);
    let mut triangles = Vec::with_capacity(((width - 1) * (height - 1) * 6) as usize);
    for y in 0..height {
        for x in 0..width {
            points.push(
                offset
                    + Vec3::new(
                        relief.w * (x as f32 / (width - 1) as f32 - 0.5),
                        relief.h * height_at(image, x, y),
                        relief.d * (y as f32 / (height - 1) as f32 - 0.5),
                    ),
            );
        }
    }
    for y in 0..height - 1 {
        for x in 0..width - 1 {
            let a = y * width + x;
            let b = a + 1;
            triangles.extend([a, a + width, b, b, a + width, b + width]);
        }
    }
    let mut edge = (0..width).collect::<Vec<_>>();
    edge.extend((1..height).map(|y| y * width + width - 1));
    edge.extend((0..width - 1).rev().map(|x| (height - 1) * width + x));
    edge.extend((1..height - 1).rev().map(|y| y * width));
    let wall = points.len() as u32;
    for &index in &edge {
        let point = points[index as usize];
        points.push(point);
        points.push(Vec3::new(point.x, offset.y - 1.2, point.z));
    }
    let floor = points.len() as u32;
    points.push(offset - Vec3::Y * 1.2);
    for i in 0..edge.len() as u32 {
        let a = wall + i * 2;
        let b = wall + (i + 1) % edge.len() as u32 * 2;
        triangles.extend([a, b, a + 1, b, b + 1, a + 1, floor, a + 1, b + 1]);
    }
    Ok(Geometry::new(points, triangles, color, None))
}

pub fn download(
    document: &web_sys::Document,
    bytes: &[u8],
    filename: &str,
    mime: &str,
) -> Result<(), JsValue> {
    use wasm_bindgen::JsCast;
    let options = web_sys::BlobPropertyBag::new();
    options.set_type(mime);
    let parts = js_sys::Array::of1(js_sys::Uint8Array::from(bytes).as_ref());
    let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &options)?;
    let url = web_sys::Url::create_object_url_with_blob(&blob)?;
    let anchor = document
        .create_element("a")?
        .dyn_into::<web_sys::HtmlAnchorElement>()?;
    anchor.set_href(&url);
    anchor.set_download(filename);
    anchor.click();
    if let Some(window) = document.default_view() {
        let done = wasm_bindgen::closure::Closure::once_into_js(move || {
            let _ = web_sys::Url::revoke_object_url(&url);
        });
        window.set_timeout_with_callback_and_timeout_and_arguments_0(done.unchecked_ref(), 1000)?;
    }
    Ok(())
}
