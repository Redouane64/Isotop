// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! OpenGL 3.1+, OpenGL ES 3.0 and WebGL2.
//!
//! The code sticks to what all three share, so there are no `layout(location)`
//! attributes, sampler objects or instanced attributes. That keeps Intel HD
//! 3000, which stops at OpenGL 3.1, in range.

use glam::{Mat4, Vec3};
use glow::HasContext;
use overlay::OverlayPainter;
use render_api::*;
use std::collections::HashMap;

#[cfg(not(target_arch = "wasm32"))]
mod context;
#[cfg(not(target_arch = "wasm32"))]
#[cfg_attr(target_os = "macos", path = "offscreen_macos.rs")]
mod offscreen;
mod overlay;
#[cfg(not(target_arch = "wasm32"))]
mod window;
#[cfg(not(target_arch = "wasm32"))]
pub use context::{BACKEND, GlModule};

const VERTEX: &str = "
in vec3 a_position;
in vec2 a_uv;
in vec2 a_light_uv;
uniform mat4 u_mvp;
uniform vec3 u_uv; // Offset and scale.
out vec2 v_uv;
out vec2 v_light_uv;
void main() {
    v_uv = a_uv * u_uv.z + u_uv.xy;
    v_light_uv = a_light_uv;
    gl_Position = u_mvp * vec4(a_position, 1.0);
}";

const FRAGMENT: &str = "
in vec2 v_uv;
in vec2 v_light_uv;
uniform sampler2D u_albedo;
uniform sampler2D u_lightmap;
uniform float u_glow;
uniform float u_max_light;
uniform float u_min_alpha;
out vec4 o_color;
void main() {
    vec4 color = texture(u_albedo, v_uv);
    if (color.a < u_min_alpha) discard;
    vec3 light = texture(u_lightmap, v_light_uv).rgb * u_max_light + u_glow;
    // Blending needs a color that a screen can show.
    o_color = vec4(min(color.rgb * light, 1.0), color.a);
}";

struct Mesh {
    vao: glow::VertexArray,
    vertices: glow::Buffer,
    indices: glow::Buffer,
    count: i32,
    middle: Vec3,
}

struct Uniforms {
    mvp: Option<glow::UniformLocation>,
    uv: Option<glow::UniformLocation>,
    glow: Option<glow::UniformLocation>,
    max_light: Option<glow::UniformLocation>,
    min_alpha: Option<glow::UniformLocation>,
}

pub struct GlRenderer {
    gl: glow::Context,
    width: i32,
    height: i32,
    framebuffer: glow::Framebuffer,
    color: glow::Renderbuffer,
    depth: glow::Renderbuffer,
    program: glow::Program,
    uniforms: Uniforms,
    overlay: OverlayPainter,
    /// Bound as the lightmap of unlit materials, so one shader serves both.
    white: glow::Texture,
    meshes: HashMap<MeshId, Mesh>,
    textures: HashMap<TextureId, glow::Texture>,
    next_id: u32,
    max_texture: u32,
    max_target: u32,
    device: String,
}

fn device(e: String) -> RenderError {
    RenderError::Device(e)
}

/// `sources` are the vertex and the fragment shader. The attributes get slots,
/// and the textures units, in their order.
fn build_program(
    gl: &glow::Context,
    header: &str,
    sources: [&str; 2],
    attributes: &[&str],
    textures: &[&str],
) -> Result<glow::Program, RenderError> {
    // SAFETY: every object used here was created from this context just above its use.
    unsafe {
        let program = gl.create_program().map_err(device)?;
        let kinds = [glow::VERTEX_SHADER, glow::FRAGMENT_SHADER];
        for (kind, source) in kinds.into_iter().zip(sources) {
            let shader = gl.create_shader(kind).map_err(device)?;
            gl.shader_source(shader, &format!("{header}{source}"));
            gl.compile_shader(shader);
            if !gl.get_shader_compile_status(shader) {
                return Err(device(gl.get_shader_info_log(shader)));
            }
            gl.attach_shader(program, shader);
            gl.delete_shader(shader);
        }
        for (i, name) in attributes.iter().enumerate() {
            gl.bind_attrib_location(program, i as u32, name);
        }
        gl.link_program(program);
        if !gl.get_program_link_status(program) {
            return Err(device(gl.get_program_info_log(program)));
        }
        gl.use_program(Some(program));
        for (unit, name) in textures.iter().enumerate() {
            gl.uniform_1_i32(gl.get_uniform_location(program, name).as_ref(), unit as i32);
        }
        Ok(program)
    }
}

fn upload_texture(gl: &glow::Context, data: &TextureData) -> Result<glow::Texture, RenderError> {
    let wrap = match data.wrap {
        Wrap::Repeat => glow::REPEAT,
        Wrap::Clamp => glow::CLAMP_TO_EDGE,
    } as i32;
    // SAFETY: callers validated the data, so every version has all its bytes.
    unsafe {
        let texture = gl.create_texture().map_err(device)?;
        gl.bind_texture(glow::TEXTURE_2D, Some(texture));
        let mut last = 0;
        for (level, (width, height, rgba)) in (0..).zip(data.versions()) {
            last = level;
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                level,
                glow::RGBA8 as i32,
                width as i32,
                height as i32,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(rgba)),
            );
        }
        let shrink = match data.has_smaller {
            true => glow::LINEAR_MIPMAP_LINEAR,
            false => glow::LINEAR,
        } as i32;
        for (key, value) in [
            (glow::TEXTURE_MAX_LEVEL, last),
            (glow::TEXTURE_MIN_FILTER, shrink),
            (glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32),
            (glow::TEXTURE_WRAP_S, wrap),
            (glow::TEXTURE_WRAP_T, wrap),
        ] {
            gl.tex_parameter_i32(glow::TEXTURE_2D, key, value);
        }
        Ok(texture)
    }
}

impl GlRenderer {
    /// `gl` must be current on this thread and stay current while this lives.
    pub fn new(gl: glow::Context, width: u32, height: u32) -> Result<Self, RenderError> {
        let version = gl.version().clone();
        let found = (version.major, version.minor);
        let header = match (version.is_embedded, found) {
            (true, v) if v >= (3, 0) => "#version 300 es\nprecision highp float;",
            // macOS only offers 3.2+ core contexts, which reject version 140.
            (false, v) if v >= (3, 2) => "#version 150",
            (false, (3, 1)) => "#version 140",
            _ => {
                return Err(RenderError::Unavailable(format!(
                    "needs OpenGL 3.1 or OpenGL ES 3.0, found {}.{}",
                    found.0, found.1
                )));
            }
        };
        let attributes = ["a_position", "a_uv", "a_light_uv"];
        let textures = ["u_albedo", "u_lightmap"];
        let program = build_program(&gl, header, [VERTEX, FRAGMENT], &attributes, &textures)?;
        let overlay = OverlayPainter::new(&gl, header)?;
        let white = TextureData {
            width: 1,
            height: 1,
            rgba: &[255; 4],
            wrap: Wrap::Clamp,
            has_smaller: false,
        };
        let white = upload_texture(&gl, &white)?;
        // SAFETY: plain calls on a current context, with objects created here.
        unsafe {
            let max_texture = gl.get_parameter_i32(glow::MAX_TEXTURE_SIZE) as u32;
            let max_target = gl.get_parameter_i32(glow::MAX_RENDERBUFFER_SIZE) as u32;
            let framebuffer = gl.create_framebuffer().map_err(device)?;
            let color = gl.create_renderbuffer().map_err(device)?;
            let depth = gl.create_renderbuffer().map_err(device)?;
            let uniform = |name| gl.get_uniform_location(program, name);
            let mut renderer = Self {
                width: 0,
                height: 0,
                framebuffer,
                color,
                depth,
                uniforms: Uniforms {
                    mvp: uniform("u_mvp"),
                    uv: uniform("u_uv"),
                    glow: uniform("u_glow"),
                    max_light: uniform("u_max_light"),
                    min_alpha: uniform("u_min_alpha"),
                },
                program,
                overlay,
                white,
                meshes: HashMap::new(),
                textures: HashMap::new(),
                next_id: 1,
                max_texture,
                max_target,
                device: format!(
                    "{} / {}",
                    gl.get_parameter_string(glow::RENDERER),
                    gl.get_parameter_string(glow::VERSION)
                ),
                gl,
            };
            renderer.resize(width, height)?;
            Ok(renderer)
        }
    }

    fn id(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id - 1
    }

    fn check(&self) -> Result<(), RenderError> {
        // SAFETY: reads the error flag of the current context.
        match unsafe { self.gl.get_error() } {
            glow::NO_ERROR => Ok(()),
            code => Err(RenderError::Device(format!("OpenGL error {code:#x}"))),
        }
    }

    fn delete_mesh(&self, mesh: &Mesh) {
        // SAFETY: the mesh's objects belong to this context.
        unsafe {
            self.gl.delete_vertex_array(mesh.vao);
            self.gl.delete_buffer(mesh.vertices);
            self.gl.delete_buffer(mesh.indices);
        }
    }
}

/// `Vertex` as native-endian floats, in attribute order.
fn vertex_bytes(vertices: &[Vertex]) -> Vec<u8> {
    vertices
        .iter()
        .flat_map(|v| v.position.into_iter().chain(v.uv).chain(v.light_uv))
        .flat_map(f32::to_ne_bytes)
        .collect()
}

impl Renderer for GlRenderer {
    fn info(&self) -> Info {
        Info {
            backend: "gl",
            device: self.device.clone(),
            max_texture_size: self.max_texture,
        }
    }

    fn create_mesh(&mut self, data: &MeshData) -> Result<MeshId, RenderError> {
        data.validate()?;
        let gl = &self.gl;
        let indices: Vec<u8> = data.indices.iter().flat_map(|i| i.to_ne_bytes()).collect();
        // SAFETY: indices were validated, and the attribute layout below matches
        // `vertex_bytes`: 3 + 2 + 2 floats, 28 bytes a vertex.
        let mesh = unsafe {
            let vao = gl.create_vertex_array().map_err(device)?;
            gl.bind_vertex_array(Some(vao));
            let vertex_buffer = gl.create_buffer().map_err(device)?;
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vertex_buffer));
            gl.buffer_data_u8_slice(
                glow::ARRAY_BUFFER,
                &vertex_bytes(data.vertices),
                glow::STATIC_DRAW,
            );
            let index_buffer = gl.create_buffer().map_err(device)?;
            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(index_buffer));
            gl.buffer_data_u8_slice(glow::ELEMENT_ARRAY_BUFFER, &indices, glow::STATIC_DRAW);
            for (slot, size, offset) in [(0, 3, 0), (1, 2, 12), (2, 2, 20)] {
                gl.enable_vertex_attrib_array(slot);
                gl.vertex_attrib_pointer_f32(slot, size, glow::FLOAT, false, 28, offset);
            }
            gl.bind_vertex_array(None);
            Mesh {
                vao,
                vertices: vertex_buffer,
                indices: index_buffer,
                count: data.indices.len() as i32,
                middle: data.middle(),
            }
        };
        self.check()?;
        let id = MeshId(self.id());
        self.meshes.insert(id, mesh);
        Ok(id)
    }

    fn create_texture(&mut self, data: &TextureData) -> Result<TextureId, RenderError> {
        data.validate(self.max_texture)?;
        let texture = upload_texture(&self.gl, data)?;
        self.check()?;
        let id = TextureId(self.id());
        self.textures.insert(id, texture);
        Ok(id)
    }

    fn destroy_mesh(&mut self, id: MeshId) {
        if let Some(mesh) = self.meshes.remove(&id) {
            self.delete_mesh(&mesh);
        }
    }

    fn destroy_texture(&mut self, id: TextureId) {
        if let Some(texture) = self.textures.remove(&id) {
            // SAFETY: the texture belongs to this context.
            unsafe { self.gl.delete_texture(texture) };
        }
    }

    fn render(&mut self, frame: &Frame) -> Result<(), RenderError> {
        frame.overlay.validate()?;
        let gl = &self.gl;
        let cam = &frame.camera;
        let aspect = self.width as f32 / self.height as f32;
        // OpenGL's clip-space depth runs from -1 to 1.
        let view_proj = Mat4::perspective_rh_gl(cam.fov_y, aspect, cam.near, cam.far) * cam.view();
        let texture = |id| {
            self.textures
                .get(&id)
                .copied()
                .ok_or(RenderError::UnknownTexture(id))
        };
        let [r, g, b] = frame.clear;
        // SAFETY: all objects come from this renderer's own tables.
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
            gl.viewport(0, 0, self.width, self.height);
            gl.enable(glow::DEPTH_TEST);
            gl.enable(glow::CULL_FACE);
            gl.color_mask(true, true, true, true);
            gl.depth_mask(true);
            gl.clear_color(r, g, b, 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
            // The picture itself is never see-through, so its alpha stays 1.
            gl.color_mask(true, true, true, false);
            gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
            gl.use_program(Some(self.program));
            for draw in frame.in_order(|id| Some(self.meshes.get(&id)?.middle)) {
                let mesh = self
                    .meshes
                    .get(&draw.mesh)
                    .ok_or(RenderError::UnknownMesh(draw.mesh))?;
                let transparency = draw.material.transparency();
                let (albedo, lightmap, max_light, glow, [x, y], scale) = match draw.material {
                    Material::Unlit { albedo } => {
                        (texture(albedo)?, self.white, 1.0, 0.0, [0.0; 2], 1.0)
                    }
                    Material::Lightmapped {
                        albedo,
                        lightmap,
                        transparency: _,
                        glow,
                        uv_scale,
                        uv_offset,
                    } => (
                        texture(albedo)?,
                        texture(lightmap)?,
                        MAX_LIGHT,
                        glow,
                        uv_offset,
                        uv_scale,
                    ),
                };
                let is_blended = transparency == Transparency::Blended;
                match is_blended {
                    true => gl.enable(glow::BLEND),
                    false => gl.disable(glow::BLEND),
                }
                gl.depth_mask(!is_blended);
                let min_alpha = match transparency {
                    Transparency::CutOut => 0.5,
                    _ => 0.0,
                };
                let uniforms = &self.uniforms;
                gl.uniform_1_f32(uniforms.min_alpha.as_ref(), min_alpha);
                gl.uniform_1_f32(uniforms.glow.as_ref(), glow);
                gl.uniform_1_f32(uniforms.max_light.as_ref(), max_light);
                gl.uniform_3_f32(uniforms.uv.as_ref(), x, y, scale);
                gl.active_texture(glow::TEXTURE1);
                gl.bind_texture(glow::TEXTURE_2D, Some(lightmap));
                gl.active_texture(glow::TEXTURE0);
                gl.bind_texture(glow::TEXTURE_2D, Some(albedo));
                let mvp = (view_proj * draw.transform).to_cols_array();
                gl.uniform_matrix_4_f32_slice(uniforms.mvp.as_ref(), false, &mvp);
                gl.bind_vertex_array(Some(mesh.vao));
                gl.draw_elements(glow::TRIANGLES, mesh.count, glow::UNSIGNED_INT, 0);
            }
            gl.bind_vertex_array(None);
        }
        let size = [self.width, self.height];
        self.overlay.draw(gl, frame.overlay, size, texture)?;
        self.check()
    }

    /// Copies the frame to the context's own framebuffer. The context then
    /// swaps its buffers.
    fn present(&mut self) -> Result<(), RenderError> {
        let (w, h) = (self.width, self.height);
        // SAFETY: both framebuffers belong to this context.
        unsafe {
            let gl = &self.gl;
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(self.framebuffer));
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, None);
            gl.blit_framebuffer(
                0,
                0,
                w,
                h,
                0,
                0,
                w,
                h,
                glow::COLOR_BUFFER_BIT,
                glow::NEAREST,
            );
        }
        self.check()
    }

    fn resize(&mut self, width: u32, height: u32) -> Result<(), RenderError> {
        if width == 0 || height == 0 || width > self.max_target || height > self.max_target {
            return Err(RenderError::InvalidData("target size out of range"));
        }
        let gl = &self.gl;
        (self.width, self.height) = (width as i32, height as i32);
        // SAFETY: the framebuffer and its buffers belong to this renderer.
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
            for (buffer, format, slot) in [
                (self.color, glow::RGBA8, glow::COLOR_ATTACHMENT0),
                (self.depth, glow::DEPTH_COMPONENT24, glow::DEPTH_ATTACHMENT),
            ] {
                gl.bind_renderbuffer(glow::RENDERBUFFER, Some(buffer));
                gl.renderbuffer_storage(glow::RENDERBUFFER, format, self.width, self.height);
                gl.framebuffer_renderbuffer(
                    glow::FRAMEBUFFER,
                    slot,
                    glow::RENDERBUFFER,
                    Some(buffer),
                );
            }
            if gl.check_framebuffer_status(glow::FRAMEBUFFER) != glow::FRAMEBUFFER_COMPLETE {
                return Err(RenderError::Device("framebuffer is incomplete".into()));
            }
        }
        self.check()
    }

    fn capture(&mut self) -> Result<Image, RenderError> {
        let stride = self.width as usize * 4;
        let mut pixels = vec![0; stride * self.height as usize];
        // SAFETY: `pixels` holds exactly width * height RGBA pixels.
        unsafe {
            self.gl
                .bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
            self.gl.read_pixels(
                0,
                0,
                self.width,
                self.height,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelPackData::Slice(Some(&mut pixels)),
            );
        }
        self.check()?;
        // OpenGL returns the bottom row first.
        let rgba = pixels
            .chunks_exact(stride)
            .rev()
            .flatten()
            .copied()
            .collect();
        Ok(Image {
            width: self.width as u32,
            height: self.height as u32,
            rgba,
        })
    }
}

impl Drop for GlRenderer {
    fn drop(&mut self) {
        self.meshes.values().for_each(|m| self.delete_mesh(m));
        // SAFETY: the context is still current, and these objects belong to it.
        unsafe {
            self.textures
                .values()
                .for_each(|t| self.gl.delete_texture(*t));
            self.gl.delete_texture(self.white);
            self.overlay.delete(&self.gl);
            self.gl.delete_program(self.program);
            self.gl.delete_framebuffer(self.framebuffer);
            self.gl.delete_renderbuffer(self.color);
            self.gl.delete_renderbuffer(self.depth);
        }
    }
}
