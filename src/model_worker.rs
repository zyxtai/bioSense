use crate::{
    catalog, maker,
    model::{Material, Model},
};
use glam::Vec3;
use js_sys::{Array, Float32Array, Uint8Array, Uint32Array};
use serde::{Deserialize, Serialize};
use wasm_bindgen::{JsCast, prelude::*};

#[wasm_bindgen(module = "/web/decode-client.js")]
extern "C" {
    #[wasm_bindgen(js_name = decodeModel)]
    pub fn decode_model(
        path: &str,
        entry_id: &str,
        signal: &web_sys::AbortSignal,
    ) -> js_sys::Promise;
    #[wasm_bindgen(js_name = decodePhoto)]
    pub fn decode_photo(file: &web_sys::File) -> js_sys::Promise;
}

#[derive(Deserialize, Serialize)]
struct Metadata {
    meshes: Vec<MeshInfo>,
    textures: Vec<[usize; 3]>,
    anchors: Vec<Option<[f32; 3]>>,
    part_colors: Vec<Option<[f32; 3]>>,
}

#[derive(Deserialize, Serialize)]
struct MeshInfo {
    part: Option<usize>,
    color: [f32; 4],
    texture: Option<usize>,
    alpha: u8,
    cutoff: f32,
    unlit: bool,
}

pub struct DecodedModel {
    pub meshes: Vec<(Float32Array, Uint32Array, Material, Option<usize>)>,
    pub textures: Vec<(usize, i32, i32, Uint8Array)>,
    pub anchors: Vec<Option<Vec3>>,
    pub part_colors: Vec<Option<Vec3>>,
}

#[wasm_bindgen]
pub fn decode_glb(id: &str, bytes: Vec<u8>) -> Result<Array, JsValue> {
    let entries = catalog::model_entries().map_err(|error| error.to_string())?;
    let entry = if id.is_empty() {
        let mut entry = entries.into_iter().last().ok_or("Catalog is empty")?;
        entry.parts.clear();
        entry
    } else {
        entries
            .into_iter()
            .find(|entry| entry.id == id)
            .ok_or("Model is missing from the catalog")?
    };
    let model = Model::load(&bytes, &entry)?;
    let mut metadata = Metadata {
        meshes: Vec::with_capacity(model.primitives.len()),
        textures: Vec::with_capacity(model.textures.len()),
        anchors: model
            .anchors
            .into_iter()
            .map(|p| p.map(|p| p.to_array()))
            .collect(),
        part_colors: model
            .part_colors
            .into_iter()
            .map(|p| p.map(|p| p.to_array()))
            .collect(),
    };
    let packet = Array::new();
    packet.push(&JsValue::NULL);
    for mesh in model.primitives {
        let material = mesh.material;
        metadata.meshes.push(MeshInfo {
            part: mesh.part,
            color: material.color,
            texture: material.texture,
            alpha: match material.alpha {
                gltf::material::AlphaMode::Opaque => 0,
                gltf::material::AlphaMode::Mask => 1,
                gltf::material::AlphaMode::Blend => 2,
            },
            cutoff: material.cutoff,
            unlit: material.unlit,
        });
        packet.push(&Float32Array::from(mesh.vertices.as_slice()));
        packet.push(&Uint32Array::from(mesh.indices.as_slice()));
    }
    for (id, texture) in model.textures {
        metadata
            .textures
            .push([id, texture.width() as usize, texture.height() as usize]);
        packet.push(&Uint8Array::from(texture.as_raw().as_slice()));
    }
    packet.set(
        0,
        serde_json::to_string(&metadata)
            .map_err(|error| error.to_string())?
            .into(),
    );
    Ok(packet)
}

#[wasm_bindgen]
pub fn prepare_photo(bytes: Vec<u8>) -> Result<String, JsValue> {
    serde_json::to_string(&maker::photo(&bytes)?).map_err(|error| JsValue::from(error.to_string()))
}

impl DecodedModel {
    pub fn from_packet(packet: JsValue) -> Result<Self, JsValue> {
        let packet = packet.dyn_into::<Array>()?;
        let metadata = packet
            .get(0)
            .as_string()
            .ok_or("Missing decoded model metadata")?;
        let metadata: Metadata =
            serde_json::from_str(&metadata).map_err(|error| error.to_string())?;
        let mut buffers = packet.iter().skip(1);
        let mut meshes = Vec::with_capacity(metadata.meshes.len());
        for mesh in metadata.meshes {
            let vertices = buffers.next().ok_or("Missing vertex buffer")?.dyn_into()?;
            let indices = buffers.next().ok_or("Missing index buffer")?.dyn_into()?;
            meshes.push((
                vertices,
                indices,
                Material {
                    color: mesh.color,
                    texture: mesh.texture,
                    alpha: match mesh.alpha {
                        1 => gltf::material::AlphaMode::Mask,
                        2 => gltf::material::AlphaMode::Blend,
                        _ => gltf::material::AlphaMode::Opaque,
                    },
                    cutoff: mesh.cutoff,
                    unlit: mesh.unlit,
                },
                mesh.part,
            ));
        }
        let mut textures = Vec::with_capacity(metadata.textures.len());
        for [id, width, height] in metadata.textures {
            let data = buffers.next().ok_or("Missing texture")?.dyn_into()?;
            textures.push((id, width as i32, height as i32, data));
        }
        Ok(Self {
            meshes,
            textures,
            anchors: metadata
                .anchors
                .into_iter()
                .map(|p| p.map(Vec3::from_array))
                .collect(),
            part_colors: metadata
                .part_colors
                .into_iter()
                .map(|p| p.map(Vec3::from_array))
                .collect(),
        })
    }
}
