use crate::{
    catalog::{Entry, View},
    model::{Material, Model, SurfaceMap, VERTEX_STRIDE, hex_color},
};
use glam::{Mat4, Vec2, Vec3};
use three_d::Context;
use three_d::context::{self as glow, HasContext};
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{HtmlCanvasElement, WebGl2RenderingContext};

const VERTEX: &str = r#"#version 300 es
layout(location=0) in vec3 position;
layout(location=1) in vec3 normal;
layout(location=2) in vec2 uv;
layout(location=3) in vec4 color;
uniform mat4 matrix;
out vec3 v_normal;
out vec3 v_point;
out vec2 v_uv;
out vec4 v_color;
void main() {
    gl_Position = matrix * vec4(position, 1.0);
    v_normal = normal;
    v_point = position;
    v_uv = uv;
    v_color = color;
}
"#;

const FRAGMENT: &str = r#"#version 300 es
precision highp float;
in vec3 v_normal;
in vec3 v_point;
in vec2 v_uv;
in vec4 v_color;
uniform vec4 factor;
uniform sampler2D map;
uniform bool textured;
uniform bool unlit;
uniform bool selected;
uniform int alpha_mode;
uniform float cutoff;
uniform int pick;
uniform int look;
uniform float part_code;
uniform int highlight_mode;
uniform vec3 highlight_target;
out vec4 result;
void main() {
    vec4 texel = textured ? texture(map, v_uv) : vec4(1.0);
    vec4 base = factor * v_color * vec4(pow(texel.rgb, vec3(2.2)), texel.a);
    if (alpha_mode == 0) base.a = 1.0;
    if (alpha_mode == 1 && base.a < cutoff) discard;
    if (pick == 2) {
        result = vec4(v_point / 2.8 + 0.5, 1.0);
        return;
    }
    if (pick == 1) {
        if (base.a < 0.22) discard;
        result = vec4(pow(base.rgb, vec3(1.0 / 2.2)), part_code);
        return;
    }
    vec3 normal = normalize(v_normal);
    if (!gl_FrontFacing) normal = -normal;
    float key = max(dot(normal, normalize(vec3(-0.4, 0.8, 0.6))), 0.0);
    float fill = max(dot(normal, normalize(vec3(0.6, 0.15, -0.7))), 0.0);
    float lighting = unlit ? 1.0 : (0.53 + 0.52 * key + 0.18 * fill);
    vec3 rgb = pow(max(base.rgb * lighting, vec3(0.0)), vec3(1.0 / 2.2));
    float opacity = alpha_mode == 2 ? base.a : 1.0;
    if (look == 1) rgb = pow(max(base.rgb, vec3(0.0)), vec3(1.0 / 2.2)) * (0.65 + 0.35 * key);
    if (look == 2) rgb = vec3(0.91, 0.87, 0.77) * (0.47 + 0.53 * key);
    if (look == 3) {
        float rim = 1.0 - abs(normal.z);
        rgb = mix(rgb * 0.64, vec3(0.62, 0.85, 0.92), 0.52);
        opacity = 0.21 + 0.58 * rim;
    }
    float emphasis = selected ? 0.35 : 0.0;
    if (highlight_mode == 1) emphasis = max(emphasis, 0.42 * (1.0 - smoothstep(0.14, 0.38, distance(v_point, highlight_target))));
    if (highlight_mode == 2) {
        vec3 raw = pow(max(base.rgb, vec3(0.0)), vec3(1.0 / 2.2));
        vec3 chroma = raw / max(0.12, max(raw.r, max(raw.g, raw.b)));
        emphasis = max(emphasis, 0.36 * (1.0 - smoothstep(0.04, 0.19, distance(chroma, highlight_target))));
    }
    rgb = mix(rgb, vec3(0.78, 0.95, 0.57), emphasis);
    result = vec4(rgb, opacity);
}
"#;

pub struct Scene {
    canvas: HtmlCanvasElement,
    gl: Context,
    pipeline: Pipeline,
    pick_frame: glow::Framebuffer,
    model: Option<GpuModel>,
    camera: Orbit,
    look: i32,
    fov: f32,
}

struct Pipeline {
    program: glow::Program,
    matrix: Option<glow::UniformLocation>,
    factor: Option<glow::UniformLocation>,
    textured: Option<glow::UniformLocation>,
    unlit: Option<glow::UniformLocation>,
    selected: Option<glow::UniformLocation>,
    alpha_mode: Option<glow::UniformLocation>,
    cutoff: Option<glow::UniformLocation>,
    pick: Option<glow::UniformLocation>,
    look: Option<glow::UniformLocation>,
    part_code: Option<glow::UniformLocation>,
    highlight_mode: Option<glow::UniformLocation>,
    highlight_target: Option<glow::UniformLocation>,
}

struct GpuModel {
    meshes: Vec<Mesh>,
    textures: std::collections::HashMap<usize, glow::Texture>,
    anchors: Vec<Option<Vec3>>,
    surface: Option<SurfaceMap>,
    part_colors: Vec<Option<Vec3>>,
}

struct Mesh {
    vao: glow::VertexArray,
    vertices: glow::Buffer,
    indices: glow::Buffer,
    count: i32,
    material: Material,
    part: Option<usize>,
}

#[derive(Default)]
struct Orbit {
    azimuth: f32,
    polar: f32,
    distance: f32,
}

impl Scene {
    pub fn new(canvas: HtmlCanvasElement) -> Result<Self, JsValue> {
        let webgl = canvas
            .get_context("webgl2")?
            .ok_or("WebGL 2 is unavailable")?
            .dyn_into::<WebGl2RenderingContext>()?;
        // three-d takes Arc ownership even for the single-threaded WebGL context.
        #[allow(clippy::arc_with_non_send_sync)]
        let gl = Context::from_gl_context(std::sync::Arc::new(glow::Context::from_webgl2_context(
            webgl,
        )))
        .map_err(|error| error.to_string())?;
        let pipeline = Pipeline::new(&gl)?;
        let pick_frame = picking_framebuffer(&gl)?;
        Ok(Self {
            canvas,
            gl,
            pipeline,
            pick_frame,
            model: None,
            camera: Orbit::default(),
            look: 0,
            fov: 0.71,
        })
    }

    pub fn clear(&mut self) {
        if let Some(model) = self.model.take() {
            model.delete(&self.gl);
        }
        self.draw(None);
    }

    pub fn load(&mut self, model: Model, view: &View) -> Result<(), String> {
        let gpu = GpuModel::new(&self.gl, model)?;
        if let Some(previous) = self.model.replace(gpu) {
            previous.delete(&self.gl);
        }
        self.reset(view);
        Ok(())
    }

    pub fn set_fov(&mut self, degrees: f32) {
        self.fov = degrees.clamp(25.0, 70.0).to_radians();
    }

    pub fn set_look(&mut self, look: &str) {
        self.look = match look {
            "natural" => 1,
            "relief" => 2,
            "xray" => 3,
            _ => 0,
        };
    }

    pub fn reset(&mut self, view: &View) {
        self.camera = Orbit {
            azimuth: view.az,
            polar: view.polar.clamp(0.12, 3.02),
            distance: view.dist.clamp(2.2, 12.0),
        };
    }

    pub fn rotate(&mut self, x: f32, y: f32) {
        self.camera.azimuth -= x * 0.012;
        self.camera.polar = (self.camera.polar - y * 0.012).clamp(0.12, 3.02);
    }

    pub fn zoom(&mut self, factor: f32) {
        self.camera.distance = (self.camera.distance * factor).clamp(2.0, 15.0);
    }

    pub fn draw(&self, selected: Option<usize>) {
        let scale = web_sys::window()
            .map_or(1.0, |window| window.device_pixel_ratio())
            .clamp(1.0, 2.0);
        let width = (f64::from(self.canvas.client_width()) * scale).max(1.0) as u32;
        let height = (f64::from(self.canvas.client_height()) * scale).max(1.0) as u32;
        if self.canvas.width() != width || self.canvas.height() != height {
            self.canvas.set_width(width);
            self.canvas.set_height(height);
        }
        let gl = &self.gl;
        // All handles, buffers and uniforms here belong to this canvas context.
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.viewport(0, 0, width as i32, height as i32);
            gl.clear_color(0.0, 0.0, 0.0, 0.0);
            gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
        }
        if let Some(model) = &self.model {
            self.render(model, self.matrix(), selected, 0);
        }
    }

    fn matrix(&self) -> Mat4 {
        let Orbit {
            azimuth,
            polar,
            distance,
        } = self.camera;
        let eye = distance
            * Vec3::new(
                polar.sin() * azimuth.sin(),
                polar.cos(),
                polar.sin() * azimuth.cos(),
            );
        let aspect = self.canvas.width() as f32 / self.canvas.height().max(1) as f32;
        let fov = if aspect < 1.0 {
            2.0 * ((self.fov * 0.5).tan() / aspect.max(0.55)).atan()
        } else {
            self.fov
        };
        Mat4::perspective_rh_gl(fov, aspect, 0.05, 80.0)
            * Mat4::look_at_rh(eye, Vec3::ZERO, Vec3::Y)
    }

    pub fn markers(&self) -> Vec<Option<Vec2>> {
        let Some(model) = &self.model else {
            return Vec::new();
        };
        let matrix = self.matrix();
        model
            .anchors
            .iter()
            .map(|point| {
                let projected = matrix.project_point3((*point)?);
                (projected.is_finite() && projected.abs().max_element() <= 1.0).then_some(
                    Vec2::new((projected.x + 1.0) * 0.5, (1.0 - projected.y) * 0.5),
                )
            })
            .collect()
    }

    pub fn pick(&self, pointer: Vec2, entry: &Entry) -> Option<usize> {
        let model = self.model.as_ref()?;
        if entry.parts.is_empty() {
            return None;
        }
        let gl = &self.gl;
        let crop = Mat4::from_scale(Vec3::new(
            self.canvas.width() as f32,
            self.canvas.height() as f32,
            1.0,
        )) * Mat4::from_translation(Vec3::new(
            1.0 - 2.0 * pointer.x,
            2.0 * pointer.y - 1.0,
            0.0,
        ));
        let mut sample = [0; 4];
        // A one-pixel framebuffer samples exactly the geometry under the fingertip.
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.pick_frame));
            gl.viewport(0, 0, 1, 1);
            gl.clear_color(0.0, 0.0, 0.0, 0.0);
            gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
            self.render(
                model,
                crop * self.matrix(),
                None,
                if model.surface.is_some() || entry.group == "organs" {
                    2
                } else {
                    1
                },
            );
            gl.read_pixels(
                0,
                0,
                1,
                1,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelPackData::Slice(Some(&mut sample)),
            );
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
        }
        if let Some(surface) = &model.surface {
            if sample[3] == 0 {
                return None;
            }
            let point = (Vec3::new(sample[0].into(), sample[1].into(), sample[2].into()) / 255.0
                - 0.5)
                * 2.8;
            let label = surface.label(point)?;
            return entry.parts.iter().position(|part| {
                part.id
                    .strip_prefix('p')
                    .and_then(|id| id.parse::<u8>().ok())
                    == Some(label)
            });
        }
        if entry.group == "organs" && sample[3] != 0 {
            let point = (Vec3::new(sample[0].into(), sample[1].into(), sample[2].into()) / 255.0
                - 0.5)
                * 2.8;
            return model
                .anchors
                .iter()
                .enumerate()
                .filter_map(|(index, anchor)| {
                    let distance = point.distance_squared((*anchor)?);
                    (distance < (0.85_f32 * 2.8 / 3.8).powi(2)).then_some((distance, index))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, index)| index)
                .or(Some(0));
        }
        match sample[3] {
            0 => None,
            1 => nearest_color(sample, entry).or(Some(0)),
            index => Some(usize::from(index - 2)),
        }
    }

    fn render(&self, model: &GpuModel, matrix: Mat4, selection: Option<usize>, pick: i32) {
        use gltf::material::AlphaMode;
        let gl = &self.gl;
        let uniforms = &self.pipeline;
        let (highlight_mode, highlight_target) = selection
            .filter(|index| !model.meshes.iter().any(|mesh| mesh.part == Some(*index)))
            .map_or((0, Vec3::ZERO), |index| {
                if let Some(target) = model.anchors.get(index).copied().flatten() {
                    (1, target)
                } else if let Some(color) = model.part_colors.get(index).copied().flatten() {
                    (2, color / color.max_element().max(0.12))
                } else {
                    (0, Vec3::ZERO)
                }
            });
        unsafe {
            gl.use_program(Some(uniforms.program));
            gl.enable(glow::DEPTH_TEST);
            gl.disable(glow::DITHER);
            gl.depth_mask(true);
            gl.disable(glow::BLEND);
            gl.uniform_matrix_4_f32_slice(uniforms.matrix.as_ref(), false, &matrix.to_cols_array());
            gl.uniform_1_i32(uniforms.pick.as_ref(), pick);
            gl.uniform_1_i32(uniforms.look.as_ref(), self.look);
            gl.uniform_1_i32(uniforms.highlight_mode.as_ref(), highlight_mode);
            gl.uniform_3_f32_slice(
                uniforms.highlight_target.as_ref(),
                &highlight_target.to_array(),
            );
            gl.active_texture(glow::TEXTURE0);
            for mesh in &model.meshes {
                let material = &mesh.material;
                let texture = material
                    .texture
                    .and_then(|index| model.textures.get(&index).copied());
                let alpha = match material.alpha {
                    AlphaMode::Opaque => 0,
                    AlphaMode::Mask => 1,
                    AlphaMode::Blend => 2,
                };
                if pick == 0 && (alpha == 2 || self.look == 3) {
                    gl.depth_mask(false);
                    gl.enable(glow::BLEND);
                    gl.blend_func_separate(
                        glow::SRC_ALPHA,
                        glow::ONE_MINUS_SRC_ALPHA,
                        glow::ONE,
                        glow::ONE_MINUS_SRC_ALPHA,
                    );
                }
                gl.bind_texture(glow::TEXTURE_2D, texture);
                gl.uniform_4_f32_slice(uniforms.factor.as_ref(), &material.color);
                gl.uniform_1_i32(uniforms.textured.as_ref(), i32::from(texture.is_some()));
                gl.uniform_1_i32(uniforms.alpha_mode.as_ref(), alpha);
                gl.uniform_1_f32(uniforms.cutoff.as_ref(), material.cutoff);
                gl.uniform_1_i32(uniforms.unlit.as_ref(), i32::from(material.unlit));
                gl.uniform_1_i32(
                    uniforms.selected.as_ref(),
                    i32::from(selection.is_some() && mesh.part == selection),
                );
                gl.uniform_1_f32(
                    uniforms.part_code.as_ref(),
                    mesh.part.map_or(1, |index| index + 2) as f32 / 255.0,
                );
                gl.bind_vertex_array(Some(mesh.vao));
                gl.draw_elements(glow::TRIANGLES, mesh.count, glow::UNSIGNED_INT, 0);
            }
            gl.bind_vertex_array(None);
            gl.depth_mask(true);
            gl.disable(glow::BLEND);
        }
    }
}

fn nearest_color(pixel: [u8; 4], entry: &Entry) -> Option<usize> {
    if entry.group != "cells" {
        return None;
    }
    fn chroma(color: Vec3) -> Vec3 {
        color / color.max_element().max(0.12)
    }
    let color = chroma(Vec3::new(pixel[0].into(), pixel[1].into(), pixel[2].into()));
    entry
        .parts
        .iter()
        .enumerate()
        .filter_map(|(index, part)| {
            let reference = hex_color(part.color.as_deref()?)?;
            Some((color.distance_squared(chroma(reference)), index))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, index)| index)
}

impl Pipeline {
    fn new(gl: &Context) -> Result<Self, String> {
        unsafe {
            let program = gl.create_program()?;
            for (kind, code) in [
                (glow::VERTEX_SHADER, VERTEX),
                (glow::FRAGMENT_SHADER, FRAGMENT),
            ] {
                let shader = gl.create_shader(kind)?;
                gl.shader_source(shader, code);
                gl.compile_shader(shader);
                if !gl.get_shader_compile_status(shader) {
                    let error = gl.get_shader_info_log(shader);
                    gl.delete_shader(shader);
                    gl.delete_program(program);
                    return Err(error);
                }
                gl.attach_shader(program, shader);
                gl.delete_shader(shader);
            }
            gl.link_program(program);
            if !gl.get_program_link_status(program) {
                let error = gl.get_program_info_log(program);
                gl.delete_program(program);
                return Err(error);
            }
            let location = |name| gl.get_uniform_location(program, name);
            Ok(Self {
                program,
                matrix: location("matrix"),
                factor: location("factor"),
                textured: location("textured"),
                unlit: location("unlit"),
                selected: location("selected"),
                alpha_mode: location("alpha_mode"),
                cutoff: location("cutoff"),
                pick: location("pick"),
                look: location("look"),
                part_code: location("part_code"),
                highlight_mode: location("highlight_mode"),
                highlight_target: location("highlight_target"),
            })
        }
    }
}

impl GpuModel {
    fn new(gl: &Context, model: Model) -> Result<Self, String> {
        let mut gpu = Self {
            meshes: Vec::new(),
            textures: std::collections::HashMap::new(),
            anchors: model.anchors,
            surface: model.surface,
            part_colors: model.part_colors,
        };
        let result = (|| {
            for (key, image) in model.textures {
                let width = image.width() as i32;
                let height = image.height() as i32;
                unsafe {
                    let texture = gl.create_texture()?;
                    gl.bind_texture(glow::TEXTURE_2D, Some(texture));
                    gl.tex_image_2d(
                        glow::TEXTURE_2D,
                        0,
                        glow::RGBA8 as i32,
                        width,
                        height,
                        0,
                        glow::RGBA,
                        glow::UNSIGNED_BYTE,
                        glow::PixelUnpackData::Slice(Some(image.as_raw())),
                    );
                    gl.tex_parameter_i32(
                        glow::TEXTURE_2D,
                        glow::TEXTURE_MIN_FILTER,
                        glow::LINEAR_MIPMAP_LINEAR as i32,
                    );
                    gl.tex_parameter_i32(
                        glow::TEXTURE_2D,
                        glow::TEXTURE_MAG_FILTER,
                        glow::LINEAR as i32,
                    );
                    gl.generate_mipmap(glow::TEXTURE_2D);
                    gpu.textures.insert(key, texture);
                }
            }
            for primitive in model.primitives {
                unsafe {
                    let vao = gl.create_vertex_array()?;
                    let vertices = gl.create_buffer()?;
                    let indices = gl.create_buffer()?;
                    gl.bind_vertex_array(Some(vao));
                    gl.bind_buffer(glow::ARRAY_BUFFER, Some(vertices));
                    gl.buffer_data_u8_slice(
                        glow::ARRAY_BUFFER,
                        primitive.vertices.as_slice().as_bytes(),
                        glow::STATIC_DRAW,
                    );
                    gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(indices));
                    gl.buffer_data_u8_slice(
                        glow::ELEMENT_ARRAY_BUFFER,
                        primitive.indices.as_slice().as_bytes(),
                        glow::STATIC_DRAW,
                    );
                    for (location, size, offset) in [(0, 3, 0), (1, 3, 12), (2, 2, 24), (3, 4, 32)]
                    {
                        gl.enable_vertex_attrib_array(location);
                        gl.vertex_attrib_pointer_f32(
                            location,
                            size,
                            glow::FLOAT,
                            false,
                            VERTEX_STRIDE,
                            offset,
                        );
                    }
                    gpu.meshes.push(Mesh {
                        vao,
                        vertices,
                        indices,
                        count: primitive.indices.len() as i32,
                        material: primitive.material,
                        part: primitive.part,
                    });
                }
            }
            gpu.meshes
                .sort_by_key(|mesh| mesh.material.alpha == gltf::material::AlphaMode::Blend);
            Ok::<_, String>(())
        })();
        if let Err(error) = result {
            gpu.delete(gl);
            return Err(error);
        }
        Ok(gpu)
    }

    fn delete(self, gl: &Context) {
        unsafe {
            for mesh in self.meshes {
                gl.delete_vertex_array(mesh.vao);
                gl.delete_buffer(mesh.vertices);
                gl.delete_buffer(mesh.indices);
            }
            for texture in self.textures.into_values() {
                gl.delete_texture(texture);
            }
        }
    }
}

fn picking_framebuffer(gl: &Context) -> Result<glow::Framebuffer, String> {
    unsafe {
        let frame = gl.create_framebuffer()?;
        let color = gl.create_renderbuffer()?;
        let depth = gl.create_renderbuffer()?;
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(frame));
        gl.bind_renderbuffer(glow::RENDERBUFFER, Some(color));
        gl.renderbuffer_storage(glow::RENDERBUFFER, glow::RGBA8, 1, 1);
        gl.framebuffer_renderbuffer(
            glow::FRAMEBUFFER,
            glow::COLOR_ATTACHMENT0,
            glow::RENDERBUFFER,
            Some(color),
        );
        gl.bind_renderbuffer(glow::RENDERBUFFER, Some(depth));
        gl.renderbuffer_storage(glow::RENDERBUFFER, glow::DEPTH_COMPONENT16, 1, 1);
        gl.framebuffer_renderbuffer(
            glow::FRAMEBUFFER,
            glow::DEPTH_ATTACHMENT,
            glow::RENDERBUFFER,
            Some(depth),
        );
        let complete = gl.check_framebuffer_status(glow::FRAMEBUFFER) == glow::FRAMEBUFFER_COMPLETE;
        gl.bind_framebuffer(glow::FRAMEBUFFER, None);
        if complete {
            Ok(frame)
        } else {
            Err("Unable to create touch buffer".into())
        }
    }
}

trait BufferBytes {
    fn as_bytes(&self) -> &[u8];
}

impl BufferBytes for [f32] {
    fn as_bytes(&self) -> &[u8] {
        // f32 is a four-byte scalar with no padding.
        unsafe { std::slice::from_raw_parts(self.as_ptr().cast(), std::mem::size_of_val(self)) }
    }
}

impl BufferBytes for [u32] {
    fn as_bytes(&self) -> &[u8] {
        // u32 is a four-byte scalar with no padding.
        unsafe { std::slice::from_raw_parts(self.as_ptr().cast(), std::mem::size_of_val(self)) }
    }
}
