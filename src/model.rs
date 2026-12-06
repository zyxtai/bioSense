use crate::catalog::Entry;
use draco_core::{DataType, DecoderBuffer, Mesh, MeshDecoder};
use glam::{Mat4, Vec2, Vec3, Vec4};
use gltf::{
    Node, Primitive,
    mesh::{Mode, Semantic},
};
use std::collections::HashMap;

pub struct Model {
    pub primitives: Vec<Geometry>,
    pub textures: HashMap<usize, image::RgbaImage>,
    pub anchors: Vec<Option<Vec3>>,
    pub surface: Option<SurfaceMap>,
    pub part_colors: Vec<Option<Vec3>>,
}

pub struct SurfaceMap {
    pub origin: Vec2,
    pub extent: Vec2,
    pub width: u32,
    pub depth: u32,
    pub data: Vec<u8>,
}

impl SurfaceMap {
    pub fn label(&self, point: Vec3) -> Option<u8> {
        let uv = (Vec2::new(point.x, point.z) - self.origin) / self.extent;
        if uv.min_element() < 0.0 || uv.max_element() > 1.0 {
            return None;
        }
        let x = (uv.x * self.width as f32).floor() as u32;
        let y = (uv.y * self.depth as f32).floor() as u32;
        self.data
            .get((y.min(self.depth - 1) * self.width + x.min(self.width - 1)) as usize)
            .copied()
            .filter(|&label| label != 0)
    }
}

pub fn stl(meshes: &[Geometry]) -> Vec<u8> {
    let count: usize = meshes.iter().map(|mesh| mesh.indices.len() / 3).sum();
    let mut output = vec![0; 80];
    output.extend((count as u32).to_le_bytes());
    for mesh in meshes {
        let vertices = mesh.vertices.as_chunks::<STRIDE>().0;
        for &triangle in mesh.indices.as_chunks::<3>().0 {
            let [a, b, c] = triangle.map(|index| position(&vertices[index as usize]));
            let normal = (b - a).cross(c - a).normalize_or_zero();
            for value in [normal, a, b, c]
                .into_iter()
                .flat_map(|vector| vector.to_array())
            {
                output.extend(value.to_le_bytes());
            }
            output.extend([0; 2]);
        }
    }
    output
}

pub struct Geometry {
    pub vertices: Vec<f32>,
    pub indices: Vec<u32>,
    pub material: Material,
    pub part: Option<usize>,
}

pub struct Material {
    pub color: [f32; 4],
    pub texture: Option<usize>,
    pub alpha: gltf::material::AlphaMode,
    pub cutoff: f32,
    pub unlit: bool,
}

#[derive(Default)]
struct Attributes {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
    uv: Vec<[f32; 2]>,
    indices: Vec<u32>,
}

const STRIDE: usize = 12;
pub const VERTEX_STRIDE: i32 = (STRIDE * size_of::<f32>()) as i32;

impl Geometry {
    pub fn new(
        positions: Vec<Vec3>,
        indices: Vec<u32>,
        color: [f32; 4],
        part: Option<usize>,
    ) -> Self {
        let normals = vertex_normals(&positions, &indices);
        let mut vertices = Vec::with_capacity(positions.len() * STRIDE);
        for (position, normal) in positions.into_iter().zip(normals) {
            vertices.extend(position.to_array());
            vertices.extend(normal.to_array());
            vertices.extend([0.0, 0.0, 1.0, 1.0, 1.0, 1.0]);
        }
        Self {
            vertices,
            indices,
            part,
            material: Material {
                color,
                texture: None,
                alpha: if color[3] < 1.0 {
                    gltf::material::AlphaMode::Blend
                } else {
                    gltf::material::AlphaMode::Opaque
                },
                cutoff: 0.5,
                unlit: false,
            },
        }
    }
}

impl Model {
    pub fn from_geometry(primitives: Vec<Geometry>, entry: &Entry) -> Result<Self, String> {
        let mut model = Self {
            primitives,
            textures: HashMap::new(),
            anchors: vec![None; entry.parts.len()],
            surface: None,
            part_colors: entry
                .parts
                .iter()
                .map(|part| part.color.as_deref().and_then(hex_color))
                .collect(),
        };
        model.normalize(entry)?;
        model.batch_adjacent_geometry();
        Ok(model)
    }

    fn batch_adjacent_geometry(&mut self) {
        // Keep triangle order and part anchors identical, including in X-ray mode.
        let meshes = std::mem::take(&mut self.primitives);
        let mut combined: Vec<Geometry> = Vec::with_capacity(meshes.len());
        for mesh in meshes {
            if let Some(previous) = combined.last_mut()
                && previous.part == mesh.part
                && previous.material.color == mesh.material.color
                && previous.material.alpha == mesh.material.alpha
                && previous.material.unlit == mesh.material.unlit
                && previous.material.cutoff == mesh.material.cutoff
                && previous.material.texture == mesh.material.texture
            {
                let offset = (previous.vertices.len() / STRIDE) as u32;
                previous
                    .indices
                    .extend(mesh.indices.into_iter().map(|index| index + offset));
                previous.vertices.extend(mesh.vertices);
            } else {
                combined.push(mesh);
            }
        }
        self.primitives = combined;
    }

    pub fn load(bytes: &[u8], entry: &Entry) -> Result<Self, String> {
        let glb = gltf::binary::Glb::from_slice(bytes).map_err(|error| error.to_string())?;
        let json =
            gltf::json::deserialize::from_slice(&glb.json).map_err(|error| error.to_string())?;
        let document = gltf::Document::from_json_without_validation(json);
        let buffer = glb.bin.as_deref().ok_or("Missing model buffer")?;
        let scene = document
            .default_scene()
            .or_else(|| document.scenes().next())
            .ok_or("Missing model scene")?;
        let mut model = Self {
            primitives: Vec::new(),
            textures: HashMap::new(),
            anchors: vec![None; entry.parts.len()],
            surface: None,
            part_colors: entry
                .parts
                .iter()
                .map(|part| part.color.as_deref().and_then(hex_color))
                .collect(),
        };
        for node in scene.nodes() {
            model.load_node(node, Mat4::IDENTITY, &document, buffer, entry)?;
        }
        model.normalize(entry)?;
        Ok(model)
    }

    fn load_node(
        &mut self,
        node: Node<'_>,
        parent: Mat4,
        document: &gltf::Document,
        buffer: &[u8],
        entry: &Entry,
    ) -> Result<(), String> {
        let transform = parent * Mat4::from_cols_array_2d(&node.transform().matrix());
        if let Some(mesh) = node.mesh() {
            for primitive in mesh.primitives().filter(|p| {
                matches!(
                    p.mode(),
                    Mode::Triangles | Mode::TriangleStrip | Mode::TriangleFan
                )
            }) {
                self.load_primitive(
                    &primitive,
                    node.name().or(mesh.name()),
                    transform,
                    document,
                    buffer,
                    entry,
                )?;
            }
        }
        for child in node.children() {
            self.load_node(child, transform, document, buffer, entry)?;
        }
        Ok(())
    }

    fn load_primitive(
        &mut self,
        primitive: &Primitive<'_>,
        node_name: Option<&str>,
        transform: Mat4,
        document: &gltf::Document,
        buffer: &[u8],
        entry: &Entry,
    ) -> Result<(), String> {
        let material = primitive.material();
        let pbr = material.pbr_metallic_roughness();
        let texture = pbr.base_color_texture();
        let uv_index = texture.as_ref().map_or(0, |info| {
            info.texture_transform()
                .and_then(|value| value.tex_coord())
                .unwrap_or_else(|| info.tex_coord())
        });
        let attributes = read_attributes(primitive, document, buffer, uv_index)?;
        let count = attributes.positions.len();
        if count == 0 {
            return Ok(());
        }
        let source_indices = if attributes.indices.is_empty() {
            (0..count as u32).collect()
        } else {
            attributes.indices
        };
        let indices = triangulate(source_indices, primitive.mode());
        if indices.iter().any(|&index| index as usize >= count) {
            return Err("Invalid model index".into());
        }
        let positions: Vec<_> = attributes
            .positions
            .into_iter()
            .map(|p| transform.transform_point3(Vec3::from_array(p)))
            .collect();
        if !positions.iter().all(|position| position.is_finite()) {
            return Err("Model positions must be finite".into());
        }
        let normal_matrix =
            (attributes.normals.len() == count).then(|| transform.inverse().transpose());
        let generated_normals = normal_matrix
            .is_none()
            .then(|| vertex_normals(&positions, &indices));
        let mut vertices = Vec::with_capacity(count * STRIDE);
        let mapping = texture
            .as_ref()
            .and_then(|info| info.texture_transform())
            .map(|mapping| {
                let [sx, sy] = mapping.scale();
                let [tx, ty] = mapping.offset();
                let (sine, cosine) = mapping.rotation().sin_cos();
                (Vec2::new(sx, sy), Vec2::new(tx, ty), sine, cosine)
            });
        for (index, position) in positions.into_iter().enumerate() {
            let normal = if let Some(matrix) = normal_matrix {
                matrix
                    .transform_vector3(Vec3::from_array(attributes.normals[index]))
                    .normalize_or_zero()
            } else {
                generated_normals.as_ref().expect("Generated normals")[index]
            };
            let mut uv = attributes.uv.get(index).copied().unwrap_or_default();
            if let Some((scale, offset, sine, cosine)) = mapping {
                uv = [
                    cosine * scale.x * uv[0] - sine * scale.y * uv[1] + offset.x,
                    sine * scale.x * uv[0] + cosine * scale.y * uv[1] + offset.y,
                ];
            }
            vertices.extend(position.to_array());
            vertices.extend(normal.to_array());
            vertices.extend(uv);
            vertices.extend(attributes.colors.get(index).copied().unwrap_or([1.0; 4]));
        }
        let part = [material.name(), node_name]
            .into_iter()
            .flatten()
            .find_map(|name| {
                let mapped = entry.materials.get(name).map_or(name, String::as_str);
                entry
                    .parts
                    .iter()
                    .position(|part| part.id.eq_ignore_ascii_case(mapped))
            });
        let texture = texture
            .map(|info| {
                let texture = info.texture();
                let source = texture
                    .extension_value("EXT_texture_webp")
                    .and_then(|extension| extension["source"].as_u64())
                    .and_then(|index| document.images().nth(index as usize))
                    .or_else(|| texture.source())
                    .ok_or("Missing base color image")?;
                let index = source.index();
                if let gltf::image::Source::View { view, .. } = source.source()
                    && let std::collections::hash_map::Entry::Vacant(slot) =
                        self.textures.entry(index)
                {
                    let data = buffer_slice(buffer, view.offset(), view.length())?;
                    let mut reader = image::ImageReader::new(std::io::Cursor::new(data))
                        .with_guessed_format()
                        .map_err(|error| error.to_string())?;
                    let mut limits = image::Limits::default();
                    limits.max_image_width = Some(8192);
                    limits.max_image_height = Some(8192);
                    limits.max_alloc = Some(160 * 1024 * 1024);
                    reader.limits(limits);
                    slot.insert(
                        reader
                            .decode()
                            .map_err(|error| error.to_string())?
                            .into_rgba8(),
                    );
                }
                Ok::<_, String>(index)
            })
            .transpose()?;
        self.primitives.push(Geometry {
            vertices,
            indices,
            part,
            material: Material {
                color: pbr.base_color_factor(),
                texture,
                alpha: material.alpha_mode(),
                cutoff: material.alpha_cutoff().unwrap_or(0.5),
                unlit: material.unlit(),
            },
        });
        Ok(())
    }

    fn normalize(&mut self, entry: &Entry) -> Result<(), String> {
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        for vertex in self
            .primitives
            .iter()
            .flat_map(|mesh| mesh.vertices.as_chunks::<STRIDE>().0.iter())
        {
            let point = position(vertex);
            min = min.min(point);
            max = max.max(point);
        }
        let span = (max - min).max_element();
        if !span.is_finite() || span <= 0.0 {
            return Err("The model has no visible geometry".into());
        }
        let center = (min + max) * 0.5;
        let scale = 2.8 / span;
        let mut best = vec![0; entry.parts.len()];
        for mesh in &mut self.primitives {
            let mut average = Vec3::ZERO;
            for vertex in mesh.vertices.as_chunks_mut::<STRIDE>().0 {
                let point = (position(vertex) - center) * scale;
                vertex[..3].copy_from_slice(&point.to_array());
                average += point;
            }
            let count = mesh.vertices.len() / STRIDE;
            if let Some(part) = mesh.part
                && count > best[part]
            {
                best[part] = count;
                self.anchors[part] = Some(average / count as f32);
            }
        }
        for (anchor, part) in self.anchors.iter_mut().zip(&entry.parts) {
            if let Some(at) = part.at {
                *anchor = Some(Vec3::from_array(at) * (2.8 / 3.8));
            }
        }
        Ok(())
    }
}

fn position(vertex: &[f32]) -> Vec3 {
    Vec3::new(vertex[0], vertex[1], vertex[2])
}

fn buffer_slice(buffer: &[u8], start: usize, length: usize) -> Result<&[u8], String> {
    let end = start
        .checked_add(length)
        .ok_or("Model buffer range overflow")?;
    buffer
        .get(start..end)
        .ok_or_else(|| "Invalid model buffer range".into())
}

fn read_attributes(
    primitive: &Primitive<'_>,
    document: &gltf::Document,
    buffer: &[u8],
    uv_index: u32,
) -> Result<Attributes, String> {
    if let Some(extension) = primitive.extension_value("KHR_draco_mesh_compression") {
        let view_index = extension["bufferView"]
            .as_u64()
            .ok_or("Missing Draco buffer")? as usize;
        let view = document
            .views()
            .nth(view_index)
            .ok_or("Invalid Draco buffer")?;
        let data = buffer_slice(buffer, view.offset(), view.length())?;
        let mut mesh = Mesh::new();
        MeshDecoder::new()
            .decode(&mut DecoderBuffer::new(data), &mut mesh)
            .map_err(|error| format!("Draco decoding failed: {error:?}"))?;
        let attributes = &extension["attributes"];
        return Ok(Attributes {
            positions: draco_attribute(&mesh, &attributes["POSITION"], false),
            normals: draco_attribute(&mesh, &attributes["NORMAL"], false),
            colors: draco_colors(
                &mesh,
                &attributes["COLOR_0"],
                primitive.get(&Semantic::Colors(0)),
            ),
            uv: draco_attribute(
                &mesh,
                &attributes[format!("TEXCOORD_{uv_index}")],
                primitive
                    .get(&Semantic::TexCoords(uv_index))
                    .is_some_and(|accessor| accessor.normalized()),
            ),
            indices: mesh
                .faces()
                .iter()
                .flat_map(|face| face.map(|point| point.0))
                .collect(),
        });
    }
    if primitive
        .get(&Semantic::Positions)
        .and_then(|accessor| accessor.view())
        .is_some_and(|view| view.extension_value("EXT_meshopt_compression").is_some())
    {
        let mut indices = Vec::new();
        if let Some(accessor) = primitive.indices() {
            let data = decode_meshopt(&accessor, buffer)?;
            use gltf::accessor::DataType as Ty;
            indices = match accessor.data_type() {
                Ty::U16 => data
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|chunk| u32::from(u16::from_le_bytes(*chunk)))
                    .collect(),
                Ty::U32 => data
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .copied()
                    .map(u32::from_le_bytes)
                    .collect(),
                _ => return Err("Unsupported compressed index type".into()),
            };
        }
        return Ok(Attributes {
            positions: meshopt_attribute(primitive.get(&Semantic::Positions), buffer)?,
            normals: meshopt_attribute(primitive.get(&Semantic::Normals), buffer)?,
            colors: meshopt_attribute(primitive.get(&Semantic::Colors(0)), buffer)?,
            uv: meshopt_attribute(primitive.get(&Semantic::TexCoords(uv_index)), buffer)?,
            indices,
        });
    }
    let reader = primitive.reader(|source| (source.index() == 0).then_some(buffer));
    Ok(Attributes {
        positions: reader
            .read_positions()
            .map(Iterator::collect)
            .unwrap_or_default(),
        normals: reader
            .read_normals()
            .map(Iterator::collect)
            .unwrap_or_default(),
        colors: reader
            .read_colors(0)
            .map(|colors| colors.into_rgba_f32().collect())
            .unwrap_or_default(),
        uv: reader
            .read_tex_coords(uv_index)
            .map(|uv| uv.into_f32().collect())
            .unwrap_or_default(),
        indices: reader
            .read_indices()
            .map(|indices| indices.into_u32().collect())
            .unwrap_or_default(),
    })
}

fn decode_meshopt(accessor: &gltf::Accessor<'_>, buffer: &[u8]) -> Result<Vec<u8>, String> {
    use draco_gltf::{MeshoptFilter, MeshoptMode, meshopt::decode_buffer_view};
    let view = accessor.view().ok_or("Missing compressed buffer view")?;
    let extension = view
        .extension_value("EXT_meshopt_compression")
        .ok_or("Missing Meshopt extension")?;
    let integer = |name: &str| {
        extension[name]
            .as_u64()
            .map(|value| value as usize)
            .ok_or_else(|| format!("Missing Meshopt field {name}"))
    };
    let compressed = buffer_slice(
        buffer,
        extension["byteOffset"].as_u64().unwrap_or(0) as usize,
        integer("byteLength")?,
    )?;
    let mode = MeshoptMode::from_name(extension["mode"].as_str().unwrap_or_default())
        .map_err(|error| error.to_string())?;
    let filter = MeshoptFilter::from_name(extension["filter"].as_str().unwrap_or("NONE"))
        .map_err(|error| error.to_string())?;
    if view.length() > 128 * 1024 * 1024 {
        return Err("Compressed buffer exceeds the model limit".into());
    }
    let mut data = vec![0; view.length()];
    decode_buffer_view(
        &mut data,
        compressed,
        mode,
        filter,
        integer("count")?,
        integer("byteStride")?,
    )
    .map_err(|error| error.to_string())?;
    Ok(data)
}

fn meshopt_attribute<const N: usize>(
    accessor: Option<gltf::Accessor<'_>>,
    buffer: &[u8],
) -> Result<Vec<[f32; N]>, String> {
    use gltf::accessor::DataType as Ty;
    let Some(accessor) = accessor else {
        return Ok(Vec::new());
    };
    let data = decode_meshopt(&accessor, buffer)?;
    let format = accessor.data_type();
    let stride = accessor
        .view()
        .and_then(|view| view.stride())
        .unwrap_or(accessor.size());
    let width = format.size();
    let count = accessor.dimensions().multiplicity().min(N);
    let mut values = Vec::with_capacity(accessor.count());
    for index in 0..accessor.count() {
        let bytes = buffer_slice(&data, accessor.offset() + stride * index, count * width)?;
        let mut row = [1.0; N];
        for (value, chunk) in row.iter_mut().zip(bytes.chunks_exact(width)) {
            let (scalar, normalization) = match format {
                Ty::I8 => (f32::from(chunk[0] as i8), 127.0),
                Ty::U8 => (f32::from(chunk[0]), 255.0),
                Ty::I16 => (
                    f32::from(i16::from_le_bytes(chunk.try_into().unwrap())),
                    32_767.0,
                ),
                Ty::U16 => (
                    f32::from(u16::from_le_bytes(chunk.try_into().unwrap())),
                    65_535.0,
                ),
                Ty::F32 => (f32::from_le_bytes(chunk.try_into().unwrap()), 1.0),
                Ty::U32 => (u32::from_le_bytes(chunk.try_into().unwrap()) as f32, 1.0),
            };
            *value = if accessor.normalized() {
                (scalar / normalization).max(-1.0)
            } else {
                scalar
            };
        }
        values.push(row);
    }
    Ok(values)
}

fn draco_attribute<const N: usize>(
    mesh: &Mesh,
    id: &serde_json::Value,
    normalized: bool,
) -> Vec<[f32; N]> {
    let Some(attribute) = id
        .as_u64()
        .and_then(|id| mesh.attribute_by_unique_id(id as u32))
    else {
        return Vec::new();
    };
    let scale = if normalized {
        match attribute.data_type() {
            DataType::Uint8 => 1.0 / 255.0,
            DataType::Uint16 => 1.0 / 65_535.0,
            _ => 1.0,
        }
    } else {
        1.0
    };
    attribute
        .read_f32s(mesh.num_points(), N)
        .as_chunks::<N>()
        .0
        .iter()
        .map(|components| components.map(|value| value * scale))
        .collect()
}

fn draco_colors(
    mesh: &Mesh,
    id: &serde_json::Value,
    accessor: Option<gltf::Accessor<'_>>,
) -> Vec<[f32; 4]> {
    let Some(accessor) = accessor else {
        return Vec::new();
    };
    if accessor.dimensions() == gltf::accessor::Dimensions::Vec3 {
        return draco_attribute::<3>(mesh, id, accessor.normalized())
            .into_iter()
            .map(|[r, g, b]| [r, g, b, 1.0])
            .collect();
    }
    draco_attribute(mesh, id, accessor.normalized())
}

fn triangulate(indices: Vec<u32>, mode: Mode) -> Vec<u32> {
    match mode {
        Mode::TriangleStrip => indices
            .windows(3)
            .enumerate()
            .flat_map(|(index, triangle)| {
                if index % 2 == 0 {
                    [triangle[0], triangle[1], triangle[2]]
                } else {
                    [triangle[1], triangle[0], triangle[2]]
                }
            })
            .collect(),
        Mode::TriangleFan if indices.len() >= 3 => indices[1..]
            .windows(2)
            .flat_map(|edge| [indices[0], edge[0], edge[1]])
            .collect(),
        _ => indices,
    }
}

fn vertex_normals(positions: &[Vec3], indices: &[u32]) -> Vec<Vec3> {
    let mut normals = vec![Vec3::ZERO; positions.len()];
    for &[a, b, c] in indices.as_chunks::<3>().0 {
        let [a, b, c] = [a as usize, b as usize, c as usize];
        let normal = (positions[b] - positions[a]).cross(positions[c] - positions[a]);
        for index in [a, b, c] {
            normals[index] += normal;
        }
    }
    normals.into_iter().map(Vec3::normalize_or_zero).collect()
}

pub fn hex_color(value: &str) -> Option<Vec3> {
    let rgb = u32::from_str_radix(value.strip_prefix('#')?, 16).ok()?;
    Some(
        Vec4::new(
            (rgb >> 16) as f32,
            (rgb >> 8 & 255) as f32,
            (rgb & 255) as f32,
            255.0,
        )
        .truncate()
            / 255.0,
    )
}
