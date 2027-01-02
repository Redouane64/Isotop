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
use sky::SkyPainter;
use std::collections::HashMap;

#[cfg(not(target_arch = "wasm32"))]
mod context;
#[cfg(not(target_arch = "wasm32"))]
#[cfg_attr(target_os = "macos", path = "offscreen_macos.rs")]
mod offscreen;
mod overlay;
mod sky;
#[cfg(not(target_arch = "wasm32"))]
mod window;
#[cfg(not(target_arch = "wasm32"))]
pub use context::{BACKEND, GlModule};

const VERTEX: &str = "
in vec3 a_position;
in vec2 a_uv;
in vec2 a_light_uv;
in vec3 a_normal;
uniform mat4 u_mvp;
uniform vec3 u_uv; // Offset and scale.
uniform float u_depth_bias;
out vec2 v_uv;
out vec2 v_light;
out float v_distance;
#ifdef LIGHTS
uniform mat4 u_transform;
uniform mat3 u_turn;
out vec3 v_place;
out vec3 v_normal;
#endif
void main() {
#ifdef LIGHTS
    v_place = (u_transform * vec4(a_position, 1.0)).xyz;
    v_normal = u_turn * a_normal;
#endif
    v_uv = a_uv * u_uv.z + u_uv.xy;
    v_light = a_light_uv;
    gl_Position = u_mvp * vec4(a_position, 1.0);
    v_distance = gl_Position.w;
    gl_Position.z -= u_depth_bias * gl_Position.w;
}";

const SPRITE_VERTEX: &str = "
in vec3 a_position;
in vec2 a_uv;
uniform mat4 u_mvp;
out vec2 v_uv;
out float v_distance;
void main() {
    v_uv = a_uv;
    gl_Position = u_mvp * vec4(a_position, 1.0);
    v_distance = gl_Position.w;
}";

const SPRITE_FRAGMENT: &str = "
in vec2 v_uv;
in float v_distance;
uniform sampler2D u_albedo;
uniform vec4 u_color;
uniform float u_brightness;
uniform int u_blend;
uniform vec3 u_fog_color;
uniform vec2 u_fog;
out vec4 o_color;
void main() {
    vec4 tex = texture(u_albedo, v_uv);
    vec3 rgb = min(tex.rgb * u_color.rgb * u_brightness, 1.0);
    float alpha = tex.a * u_color.a;
    float fog = min(u_fog.x + v_distance * u_fog.y, 1.0);
    if (u_blend == 1) {
        rgb = mix(rgb, vec3(0.0), fog);
        o_color = vec4(rgb, alpha);
    } else if (u_blend == 2) {
        rgb = mix(rgb, vec3(1.0), fog);
        o_color = vec4(mix(vec3(1.0), rgb, alpha), 1.0);
    } else {
        rgb = mix(rgb, u_fog_color, fog);
        o_color = vec4(rgb, alpha);
    }
}";

/// `u_bones` has room for `MAX_BONES`. It is a uniform block, because OpenGL may
/// have too little room for that many plain uniforms.
const MODEL_VERTEX: &str = "
in vec3 a_position;
in vec3 a_normal;
in vec2 a_uv;
in uvec4 a_bones;
in vec4 a_weights;
in vec4 a_color;
layout(std140) uniform Bones { mat4 u_bones[128]; };
uniform mat4 u_mvp;
uniform vec3 u_towards;
uniform float u_mirrored; // What normals are multiplied with in a mirror.
out vec2 v_uv;
out vec2 v_light;
out vec4 v_color;
out float v_distance;
#ifdef LIGHTS
out vec3 v_place;
out vec3 v_normal;
#endif
void main() {
    mat4 by = (a_weights.y == 0.0 && a_weights.z == 0.0 && a_weights.w == 0.0)
        ? u_bones[a_bones.x] * a_weights.x
        : u_bones[a_bones.x] * a_weights.x + u_bones[a_bones.y] * a_weights.y
            + u_bones[a_bones.z] * a_weights.z + u_bones[a_bones.w] * a_weights.w;
    vec3 x = by[0].xyz, y = by[1].xyz, z = by[2].xyz;
    // Stays at right angles to the surface. In a mirror, the back of a triangle is outside.
    // So the normal stays outside there, but not if both sides show, because those of
    // backs are turned around.
    vec3 normal = mat3(cross(y, z), cross(z, x), cross(x, y)) * a_normal;
    normal *= dot(x, cross(y, z)) < 0.0 ? u_mirrored : 1.0;
    float size = length(normal);
    normal = size > 0.0 ? normal / size : vec3(0.0, 0.0, 1.0);
    v_uv = a_uv;
    v_color = a_color;
    v_light = vec2((dot(normal, u_towards) + 1.0) / 2.0, 0.0);
    vec4 place = by * vec4(a_position, 1.0);
#ifdef LIGHTS
    v_place = place.xyz;
    v_normal = normal;
#endif
    gl_Position = u_mvp * place;
    v_distance = gl_Position.w;
}";

/// With `MODEL`, for models. What only they have costs maps nothing.
const FRAGMENT: &str = "
in vec2 v_uv;
in vec2 v_light;
in float v_distance;
uniform sampler2D u_albedo;
uniform vec4 u_color;
uniform vec3 u_shine; // Added after the light.
uniform vec3 u_fog_color;
uniform vec2 u_fog; // The share at the camera, and for each metre.
out vec4 o_color;
vec2 place();
vec3 light();
#ifdef MODEL
in vec4 v_color;
uniform sampler2D u_glow_map;
#endif
#ifdef LIGHTS
in vec3 v_place;
in vec3 v_normal;
uniform int u_light_count;
uniform vec4 u_light_places[8]; // And 1 / radius.
uniform vec4 u_light_colors[8]; // And the last number of `Light::cone`.
uniform vec3 u_light_ways[8];
// As `Light::at`.
vec3 moving() {
    vec3 normal = v_normal / max(length(v_normal), 0.000001);
#ifdef MODEL
    normal *= gl_FrontFacing ? 1.0 : -1.0;
#endif
    vec3 sum = vec3(0.0);
    for (int i = 0; i < u_light_count; i++) {
        vec3 way = u_light_places[i].xyz - v_place;
        float far = max(length(way), 0.001);
        way /= far;
        float share = far * u_light_places[i].w;
        float square = share * share;
        float left = max(1.0 - square * square, 0.0);
        float inside = clamp(u_light_colors[i].w - dot(u_light_ways[i], way), 0.0, 1.0);
        sum += u_light_colors[i].rgb * (max(dot(normal, way), 0.0) * left * left
            / (1.0 + 25.0 * square) * inside * inside * (3.0 - 2.0 * inside));
    }
    return sum;
}
#endif
void main() {
    vec4 color = texture(u_albedo, place()) * u_color;
    vec3 glow = u_shine;
#ifdef MODEL
    color *= v_color;
    // Before pixels are left out, or their neighbours could not choose a smaller version.
    glow *= texture(u_glow_map, place()).rgb;
#endif
#ifdef CUT_OUT
    if (color.a < 0.5) discard;
#endif
    vec3 shine = light();
#ifdef LIGHTS
    shine = sqrt(shine * shine + moving());
#endif
    // Blending needs a color that a screen can show.
    vec3 lit = min(color.rgb * shine + glow, 1.0);
    o_color = vec4(mix(lit, u_fog_color, min(u_fog.x + v_distance * u_fog.y, 1.0)), color.a);
}";

/// Each program has one of these and one of the lights after `FRAGMENT`.
const STILL: &str = "
vec2 place() { return v_uv; }";
const WAVES: &str = "
uniform float u_wave;
uniform float u_wave_size;
vec2 place() {
    return v_uv + sin((v_uv.yx + u_wave) * 6.2831853) * u_wave_size;
}";

const MAP_LIGHT: &str = "
uniform sampler2D u_lightmap;
uniform vec3 u_glow;
uniform vec3 u_max_light;
vec3 light() {
    return texture(u_lightmap, v_light).rgb * u_max_light + u_glow;
}";
const MODEL_LIGHT: &str = "
uniform vec3 u_shadow;
uniform vec3 u_direct;
vec3 light() {
    float share = gl_FrontFacing ? v_light.x : 1.0 - v_light.x;
    return u_shadow + u_direct * share * share;
}";

struct Mesh {
    vao: glow::VertexArray,
    vertices: glow::Buffer,
    indices: glow::Buffer,
    /// Of a model whose vertices are not all white.
    colors: Option<glow::Buffer>,
    vertex_count: usize,
    bytes: u64,
    pieces: Vec<Piece>,
    /// What `indices` contains, to sort it. Empty for a single piece.
    to_sort: Vec<u32>,
    /// How many a draw needs.
    bones: usize,
}

/// How vertices lie in a buffer.
struct Layout {
    stride: i32,
    /// How many numbers each attribute has, their kind and where they start.
    attributes: &'static [(i32, u32, i32)],
}

impl Layout {
    /// Lets the bound vertex array read the bound buffer in this way.
    fn apply(&self, gl: &glow::Context) {
        // SAFETY: only describes the buffer. Whoever draws checks its size.
        unsafe {
            for (slot, &(size, kind, start)) in (0..).zip(self.attributes) {
                let stride = self.stride;
                gl.enable_vertex_attrib_array(slot);
                // Bytes stay whole numbers, and shorts become shares from 0 to 1.
                match kind {
                    glow::UNSIGNED_BYTE => {
                        gl.vertex_attrib_pointer_i32(slot, size, kind, stride, start);
                    }
                    _ => {
                        let is_share = kind == glow::UNSIGNED_SHORT;
                        gl.vertex_attrib_pointer_f32(slot, size, kind, is_share, stride, start);
                    }
                }
            }
        }
    }
}

/// Matches `vertex_bytes`.
const MAP_LAYOUT: Layout = Layout {
    stride: 40,
    attributes: &[
        (3, glow::FLOAT, 0),
        (2, glow::FLOAT, 12),
        (2, glow::FLOAT, 20),
        (3, glow::FLOAT, 28),
    ],
};

/// Matches `model_vertex_bytes`.
const MODEL_LAYOUT: Layout = Layout {
    stride: 44,
    attributes: &[
        (3, glow::FLOAT, 0),
        (3, glow::FLOAT, 12),
        (2, glow::FLOAT, 24),
        (4, glow::UNSIGNED_BYTE, 32),
        (4, glow::UNSIGNED_SHORT, 36),
    ],
};

/// Matches `push_sprite`.
const SPRITE_LAYOUT: Layout = Layout {
    stride: 20,
    attributes: &[(3, glow::FLOAT, 0), (2, glow::FLOAT, 12)],
};

/// The attribute after those of `MODEL_LAYOUT`. It has a buffer of its own, so that
/// models without colors need no memory for them.
const COLOR_SLOT: u32 = MODEL_LAYOUT.attributes.len() as u32;

/// Lets the bound vertex array read colors from this buffer.
fn read_colors(gl: &glow::Context, colors: glow::Buffer) {
    // SAFETY: only describes the buffer. Whoever draws checks its size.
    unsafe {
        gl.bind_buffer(glow::ARRAY_BUFFER, Some(colors));
        gl.enable_vertex_attrib_array(COLOR_SLOT);
        gl.vertex_attrib_pointer_f32(COLOR_SLOT, 4, glow::UNSIGNED_BYTE, true, 4, 0);
    }
}

/// A shader, and where it takes what differs between draws. OpenGL ignores
/// setting what a shader does not have.
struct Shader {
    program: glow::Program,
    mvp: Option<glow::UniformLocation>,
    uv: Option<glow::UniformLocation>,
    depth_bias: Option<glow::UniformLocation>,
    glow: Option<glow::UniformLocation>,
    max_light: Option<glow::UniformLocation>,
    color: Option<glow::UniformLocation>,
    shine: Option<glow::UniformLocation>,
    brightness: Option<glow::UniformLocation>,
    blend: Option<glow::UniformLocation>,
    towards: Option<glow::UniformLocation>,
    mirrored: Option<glow::UniformLocation>,
    shadow: Option<glow::UniformLocation>,
    direct: Option<glow::UniformLocation>,
    fog_color: Option<glow::UniformLocation>,
    fog: Option<glow::UniformLocation>,
    wave: Option<glow::UniformLocation>,
    wave_size: Option<glow::UniformLocation>,
    transform: Option<glow::UniformLocation>,
    turn: Option<glow::UniformLocation>,
    light_count: Option<glow::UniformLocation>,
    light_places: Option<glow::UniformLocation>,
    light_colors: Option<glow::UniformLocation>,
    light_ways: Option<glow::UniformLocation>,
}

impl Shader {
    fn new(gl: &glow::Context, program: glow::Program) -> Self {
        // SAFETY: the program was just linked in this context.
        let uniform = |name| unsafe { gl.get_uniform_location(program, name) };
        Self {
            mvp: uniform("u_mvp"),
            uv: uniform("u_uv"),
            depth_bias: uniform("u_depth_bias"),
            glow: uniform("u_glow"),
            max_light: uniform("u_max_light"),
            color: uniform("u_color"),
            shine: uniform("u_shine"),
            brightness: uniform("u_brightness"),
            blend: uniform("u_blend"),
            towards: uniform("u_towards"),
            mirrored: uniform("u_mirrored"),
            shadow: uniform("u_shadow"),
            direct: uniform("u_direct"),
            fog_color: uniform("u_fog_color"),
            fog: uniform("u_fog"),
            wave: uniform("u_wave"),
            wave_size: uniform("u_wave_size"),
            transform: uniform("u_transform"),
            turn: uniform("u_turn"),
            light_count: uniform("u_light_count"),
            light_places: uniform("u_light_places"),
            light_colors: uniform("u_light_colors"),
            light_ways: uniform("u_light_ways"),
            program,
        }
    }

    /// For the lights whose bits are set. The program must be the one in use.
    fn set_lights(&self, gl: &glow::Context, lights: &[Light], bits: u8) {
        let chosen = lights.iter().enumerate();
        let chosen = chosen.filter(|(i, _)| bits & 1 << i != 0);
        let (mut places, mut colors, mut ways) = (Vec::new(), Vec::new(), Vec::new());
        for (_, light) in chosen {
            let (along, more) = light.cone();
            places.extend(light.position.extend(1.0 / light.radius).to_array());
            colors.extend(light.color.extend(more).to_array());
            ways.extend(along.to_array());
        }
        // SAFETY: plain values for the program in use, which has room for `MAX_LIGHTS`.
        unsafe {
            gl.uniform_1_i32(self.light_count.as_ref(), bits.count_ones() as i32);
            gl.uniform_4_f32_slice(self.light_places.as_ref(), &places);
            gl.uniform_4_f32_slice(self.light_colors.as_ref(), &colors);
            gl.uniform_3_f32_slice(self.light_ways.as_ref(), &ways);
        }
    }
}

/// For one kind of material: without `Frame::lights`, and with them, plus optional
/// `CUT_OUT` variants so opaque shaders contain no `discard` and keep hardware Early-Z.
struct Shaders {
    plain: Shader,
    lit: Shader,
    cut_out: Option<Shader>,
    lit_cut_out: Option<Shader>,
}

impl Shaders {
    fn new(
        gl: &glow::Context,
        header: &str,
        sources: [&str; 2],
        attributes: &[&str],
        textures: &[&str],
        has_cut_out: bool,
    ) -> Result<Self, RenderError> {
        let shader = |header: &str| {
            let program = build_program(gl, header, sources, attributes, textures)?;
            Ok(Shader::new(gl, program))
        };
        let cut_out = has_cut_out
            .then(|| shader(&format!("{header}\n#define CUT_OUT")))
            .transpose()?;
        let lit_cut_out = has_cut_out
            .then(|| shader(&format!("{header}\n#define LIGHTS\n#define CUT_OUT")))
            .transpose()?;
        Ok(Self {
            plain: shader(header)?,
            lit: shader(&format!("{header}\n#define LIGHTS"))?,
            cut_out,
            lit_cut_out,
        })
    }

    fn all(&self) -> impl Iterator<Item = &Shader> {
        [
            Some(&self.plain),
            Some(&self.lit),
            self.cut_out.as_ref(),
            self.lit_cut_out.as_ref(),
        ]
        .into_iter()
        .flatten()
    }
}

struct Uploaded {
    texture: glow::Texture,
    shape: TextureShape,
    bytes: u64,
}

/// Size of the `Bones` uniform block in bytes.
const BONE_BLOCK: usize = MAX_BONES * size_of::<Mat4>();

pub struct GlRenderer {
    gl: glow::Context,
    width: i32,
    height: i32,
    framebuffer: glow::Framebuffer,
    color: glow::Renderbuffer,
    depth: glow::Renderbuffer,
    map_shaders: Shaders,
    water_shaders: Shaders,
    model_shaders: Shaders,
    sprite_shader: Shader,
    /// Dynamic vertex buffer for all camera-facing sprites in a frame.
    sprite_vao: glow::VertexArray,
    sprite_vertices: glow::Buffer,
    sprite_bytes: Vec<u8>,
    /// The bones of all models drawn in a frame, aligned to `bone_align` so one upload
    /// serves every model draw via `bind_buffer_range`.
    bones: glow::Buffer,
    bone_align: usize,
    bone_bytes: Vec<u8>,
    bone_offsets: Vec<i32>,
    /// The vertices that a draw has instead of those of its mesh, and the vertex
    /// array that reads them. Each such draw fills the buffer again.
    own_vertices: glow::Buffer,
    own_vao: glow::VertexArray,
    /// The indices of all pieces of a frame that are not drawn as they lie in their mesh.
    sorted: glow::Buffer,
    sorted_indices: Vec<u32>,
    sorted_bytes: Vec<u8>,
    overlay: OverlayPainter,
    sky: SkyPainter,
    /// Bound as the lightmap of unlit materials, so one shader serves both, and as the
    /// glow of models that have no picture of it.
    white: glow::Texture,
    meshes: HashMap<MeshId, Mesh>,
    textures: HashMap<TextureId, Uploaded>,
    mesh_bytes: u64,
    texture_bytes: u64,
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
    let (repeat, clamp) = (glow::REPEAT as i32, glow::CLAMP_TO_EDGE as i32);
    let (across, down) = match data.wrap {
        Wrap::Repeat => (repeat, repeat),
        Wrap::Clamp => (clamp, clamp),
        Wrap::Around => (repeat, clamp),
    };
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
            (glow::TEXTURE_WRAP_S, across),
            (glow::TEXTURE_WRAP_T, down),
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
        let attributes = ["a_position", "a_uv", "a_light_uv", "a_normal"];
        let textures = ["u_albedo", "u_lightmap"];
        let map_shaders = |place, has_cut_out| {
            let fragment = format!("{FRAGMENT}{place}{MAP_LIGHT}");
            Shaders::new(
                &gl,
                header,
                [VERTEX, &fragment],
                &attributes,
                &textures,
                has_cut_out,
            )
        };
        let (map_shaders, water_shaders) = (map_shaders(STILL, true)?, map_shaders(WAVES, false)?);
        let attributes = [
            "a_position",
            "a_normal",
            "a_uv",
            "a_bones",
            "a_weights",
            "a_color",
        ];
        let textures = ["u_albedo", "u_glow_map"];
        let model_header = format!("{header}\n#define MODEL");
        let sources = [MODEL_VERTEX, &format!("{FRAGMENT}{STILL}{MODEL_LIGHT}")];
        let model_shaders =
            Shaders::new(&gl, &model_header, sources, &attributes, &textures, true)?;
        let sprite_program = build_program(
            &gl,
            header,
            [SPRITE_VERTEX, SPRITE_FRAGMENT],
            &["a_position", "a_uv"],
            &["u_albedo"],
        )?;
        let sprite_shader = Shader::new(&gl, sprite_program);
        let overlay = OverlayPainter::new(&gl, header)?;
        let sky = SkyPainter::new(&gl, header)?;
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
            let bone_align = gl
                .get_parameter_i32(glow::UNIFORM_BUFFER_OFFSET_ALIGNMENT)
                .max(1) as usize;
            let framebuffer = gl.create_framebuffer().map_err(device)?;
            let color = gl.create_renderbuffer().map_err(device)?;
            let depth = gl.create_renderbuffer().map_err(device)?;
            let bones = gl.create_buffer().map_err(device)?;
            // The block with the bones is the only one, so it has number 0.
            for shader in model_shaders.all() {
                gl.uniform_block_binding(shader.program, 0, 0);
            }
            gl.bind_buffer_base(glow::UNIFORM_BUFFER, 0, Some(bones));
            let own_vao = gl.create_vertex_array().map_err(device)?;
            let own_vertices = gl.create_buffer().map_err(device)?;
            let sorted = gl.create_buffer().map_err(device)?;
            gl.bind_vertex_array(Some(own_vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(own_vertices));
            MODEL_LAYOUT.apply(&gl);
            let sprite_vao = gl.create_vertex_array().map_err(device)?;
            let sprite_vertices = gl.create_buffer().map_err(device)?;
            gl.bind_vertex_array(Some(sprite_vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(sprite_vertices));
            SPRITE_LAYOUT.apply(&gl);
            gl.bind_vertex_array(None);
            let mut renderer = Self {
                width: 0,
                height: 0,
                framebuffer,
                color,
                depth,
                map_shaders,
                water_shaders,
                model_shaders,
                sprite_shader,
                sprite_vao,
                sprite_vertices,
                sprite_bytes: Vec::new(),
                bones,
                bone_align,
                bone_bytes: Vec::new(),
                bone_offsets: Vec::new(),
                own_vertices,
                own_vao,
                sorted,
                sorted_indices: Vec::new(),
                sorted_bytes: Vec::new(),
                overlay,
                sky,
                white,
                meshes: HashMap::new(),
                textures: HashMap::new(),
                mesh_bytes: 0,
                texture_bytes: 0,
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

    /// The indices and colors must be valid for the vertices, and the layout must match them.
    fn add_mesh(
        &mut self,
        vertices: &[u8],
        layout: &Layout,
        colors: &[[u8; 4]],
        indices: &[u32],
        (pieces, bones): (Vec<Piece>, usize),
    ) -> Result<MeshId, RenderError> {
        let gl = &self.gl;
        let bytes = index_bytes(indices);
        // SAFETY: callers checked the indices and chose the layout of the vertices.
        let mesh = unsafe {
            let vao = gl.create_vertex_array().map_err(device)?;
            gl.bind_vertex_array(Some(vao));
            let vertex_buffer = gl.create_buffer().map_err(device)?;
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vertex_buffer));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, vertices, glow::STATIC_DRAW);
            let index_buffer = gl.create_buffer().map_err(device)?;
            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(index_buffer));
            gl.buffer_data_u8_slice(glow::ELEMENT_ARRAY_BUFFER, &bytes, glow::STATIC_DRAW);
            layout.apply(gl);
            let color_buffer = match colors {
                [] => None,
                colors => {
                    let buffer = gl.create_buffer().map_err(device)?;
                    read_colors(gl, buffer);
                    let colors = colors.as_flattened();
                    gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, colors, glow::STATIC_DRAW);
                    Some(buffer)
                }
            };
            gl.bind_vertex_array(None);
            Mesh {
                vao,
                vertices: vertex_buffer,
                indices: index_buffer,
                colors: color_buffer,
                vertex_count: vertices.len() / layout.stride as usize,
                bytes: (vertices.len() + size_of_val(colors) + bytes.len()) as u64,
                to_sort: match pieces.len() {
                    1 => Vec::new(),
                    _ => indices.to_vec(),
                },
                pieces,
                bones,
            }
        };
        self.check()?;
        let id = MeshId(self.id());
        self.mesh_bytes += mesh.bytes;
        self.meshes.insert(id, mesh);
        Ok(id)
    }

    fn delete_mesh(&self, mesh: &Mesh) {
        // SAFETY: the mesh's objects belong to this context.
        unsafe {
            self.gl.delete_vertex_array(mesh.vao);
            self.gl.delete_buffer(mesh.vertices);
            self.gl.delete_buffer(mesh.indices);
            if let Some(colors) = mesh.colors {
                self.gl.delete_buffer(colors);
            }
        }
    }
}

fn index_bytes(indices: &[u32]) -> Vec<u8> {
    indices.iter().flat_map(|i| i.to_ne_bytes()).collect()
}

/// `Vertex` as native-endian floats, in the order of `MAP_LAYOUT`.
fn vertex_bytes(vertices: &[Vertex]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(vertices.len() * MAP_LAYOUT.stride as usize);
    for v in vertices {
        bytes.extend_from_slice(v.position.map(f32::to_ne_bytes).as_flattened());
        bytes.extend_from_slice(v.uv.map(f32::to_ne_bytes).as_flattened());
        bytes.extend_from_slice(v.light_uv.map(f32::to_ne_bytes).as_flattened());
        bytes.extend_from_slice(v.normal.map(f32::to_ne_bytes).as_flattened());
    }
    bytes
}

/// `ModelVertex` in the same way. Whole attributes at a time, because this can
/// run for every draw.
fn model_vertex_bytes(vertices: &[ModelVertex]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(vertices.len() * MODEL_LAYOUT.stride as usize);
    for v in vertices {
        bytes.extend_from_slice(v.position.map(f32::to_ne_bytes).as_flattened());
        bytes.extend_from_slice(v.normal.map(f32::to_ne_bytes).as_flattened());
        bytes.extend_from_slice(v.uv.map(f32::to_ne_bytes).as_flattened());
        bytes.extend_from_slice(&v.bones);
        bytes.extend_from_slice(v.weights.map(u16::to_ne_bytes).as_flattened());
    }
    bytes
}

/// Appends one model's bone matrices aligned to `align` so `bind_buffer_range` can
/// address it inside a single per-frame uniform buffer.
fn push_bones(bytes: &mut Vec<u8>, bones: &[Mat4], transform: Mat4, align: usize) -> Option<i32> {
    let offset = bytes.len();
    let end = offset.checked_add(BONE_BLOCK)?;
    if end > i32::MAX as usize {
        return None;
    }
    bytes.reserve(size_of_val(bones) + align);
    for &bone in bones {
        let moved = transform * bone;
        bytes.extend_from_slice(moved.to_cols_array().map(f32::to_ne_bytes).as_flattened());
    }
    let next = bytes.len().next_multiple_of(align);
    bytes.resize(next, 0);
    Some(offset as i32)
}

/// Appends the 6 vertices (2 CCW triangles) of one camera-facing sprite.
fn push_sprite(bytes: &mut Vec<u8>, sprite: &Sprite, camera: &Camera) {
    let (positions, uvs) = sprite.corners(camera);
    for i in [0, 1, 2, 0, 2, 3] {
        bytes.extend_from_slice(positions[i].to_array().map(f32::to_ne_bytes).as_flattened());
        bytes.extend_from_slice(uvs[i].map(f32::to_ne_bytes).as_flattened());
    }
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
        let vertices = vertex_bytes(data.vertices);
        let details = (data.measured(), 0);
        self.add_mesh(&vertices, &MAP_LAYOUT, &[], data.indices, details)
    }

    fn create_model_mesh(&mut self, data: &ModelMeshData) -> Result<MeshId, RenderError> {
        let bones = data.validate()?;
        let vertices = model_vertex_bytes(data.vertices);
        let details = (data.measured(), bones);
        self.add_mesh(&vertices, &MODEL_LAYOUT, data.colors, data.indices, details)
    }

    fn create_texture(&mut self, data: &TextureData) -> Result<TextureId, RenderError> {
        data.validate(self.max_texture)?;
        let texture = upload_texture(&self.gl, data)?;
        self.check()?;
        let id = TextureId(self.id());
        let bytes = data.rgba.len() as u64;
        self.texture_bytes += bytes;
        let uploaded = Uploaded {
            texture,
            shape: data.shape(),
            bytes,
        };
        self.textures.insert(id, uploaded);
        Ok(id)
    }

    fn update_texture_rows(
        &mut self,
        id: TextureId,
        first_row: u32,
        rgba: &[u8],
    ) -> Result<(), RenderError> {
        let uploaded = self.textures.get(&id);
        let Uploaded { texture, shape, .. } = uploaded.ok_or(RenderError::UnknownTexture(id))?;
        let rows = shape.rows(first_row, rgba)?;
        // SAFETY: the texture belongs to this context, and `rgba` has all bytes of these rows,
        // which the texture has too.
        unsafe {
            self.gl.bind_texture(glow::TEXTURE_2D, Some(*texture));
            self.gl.tex_sub_image_2d(
                glow::TEXTURE_2D,
                0,
                0,
                first_row as i32,
                shape.width as i32,
                rows as i32,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(rgba)),
            );
        }
        #[cfg(debug_assertions)]
        self.check()?;
        Ok(())
    }

    fn destroy_mesh(&mut self, id: MeshId) {
        if let Some(mesh) = self.meshes.remove(&id) {
            self.mesh_bytes -= mesh.bytes;
            self.delete_mesh(&mesh);
        }
    }

    fn destroy_texture(&mut self, id: TextureId) {
        if let Some(uploaded) = self.textures.remove(&id) {
            self.texture_bytes -= uploaded.bytes;
            // SAFETY: the texture belongs to this context.
            unsafe { self.gl.delete_texture(uploaded.texture) };
        }
    }

    fn render(&mut self, frame: &Frame) -> Result<(), RenderError> {
        frame.validate()?;
        let gl = &self.gl;
        let cam = &frame.camera;
        let area = frame.area_in(self.width as u32, self.height as u32);
        let [left, top, width, height] = area.map(|n| n as i32);
        let aspect = width as f32 / height as f32;
        // OpenGL's clip-space depth runs from -1 to 1.
        let view_proj = Mat4::perspective_rh_gl(cam.fov_y, aspect, cam.near, cam.far) * cam.view();
        let textures = &self.textures;
        let texture = |id| {
            textures
                .get(&id)
                .map(|uploaded| uploaded.texture)
                .ok_or(RenderError::UnknownTexture(id))
        };
        // The sky is one triangle that fills the picture.
        let sky = u64::from(frame.visible_sky().is_some());
        let mut order = frame.in_order(|id| Some(&self.meshes.get(&id)?.pieces));
        // Draw solid opaque surfaces before cut-out surfaces, and both roughly front-to-back,
        // so hardware Early-Z rejects occluded walls, props and sky pixels behind them.
        let blended_start = order
            .iter()
            .position(|step| match step {
                Step::Draw { draw, .. } => draw.material.transparency() == Transparency::Blended,
                Step::Sprite(_) => true,
            })
            .unwrap_or(order.len());
        let meshes = &self.meshes;
        let eye = cam.position;
        order[..blended_start].sort_by(|a, b| {
            let key = |step: &Step| {
                let Step::Draw { draw, .. } = step else {
                    unreachable!("only non-blended draws precede blended_start");
                };
                let is_cut_out = draw.material.transparency() == Transparency::CutOut;
                let middle = meshes
                    .get(&draw.mesh)
                    .and_then(|mesh| mesh.pieces.first())
                    .map_or(Vec3::ZERO, |piece| piece.middle);
                let transform = match draw.material {
                    Material::Model { .. } => draw
                        .bones
                        .first()
                        .map_or(draw.transform, |bone| draw.transform * *bone),
                    _ => draw.transform,
                };
                let distance = transform.transform_point3(middle).distance_squared(eye);
                (is_cut_out, distance)
            };
            let (a_cut, a_dist) = key(a);
            let (b_cut, b_dist) = key(b);
            a_cut.cmp(&b_cut).then_with(|| a_dist.total_cmp(&b_dist))
        });
        let draw_calls = sky + (runs(&order).count() + frame.overlay.parts.len()) as u64;
        // Pack all sorted transparent indices, model bone matrices, and sprite quads once per
        // frame so the draw loop makes one upload of each instead of hundreds of reallocations.
        self.sorted_indices.clear();
        self.bone_bytes.clear();
        self.bone_offsets.clear();
        self.sprite_bytes.clear();
        for run in runs(&order) {
            match &run[0] {
                Step::Sprite(sprite) => {
                    texture(sprite.texture)?;
                    push_sprite(&mut self.sprite_bytes, sprite, cam);
                }
                Step::Draw { draw, .. } => {
                    let mesh = self
                        .meshes
                        .get(&draw.mesh)
                        .ok_or(RenderError::UnknownMesh(draw.mesh))?;
                    draw.validate(mesh.vertex_count, mesh.bones)?;
                    if run.len() > 1 {
                        for step in run {
                            let Step::Draw { indices, .. } = step else {
                                unreachable!("runs never mix draws and sprites");
                            };
                            let indices = indices.start as usize..indices.end as usize;
                            self.sorted_indices
                                .extend_from_slice(&mesh.to_sort[indices]);
                        }
                    }
                    if matches!(draw.material, Material::Model { .. }) {
                        let offset = push_bones(
                            &mut self.bone_bytes,
                            draw.bones,
                            draw.transform,
                            self.bone_align,
                        )
                        .ok_or(RenderError::InvalidData("too many model bones in a frame"))?;
                        self.bone_offsets.push(offset);
                    }
                }
            }
        }
        if let Some(&last) = self.bone_offsets.last() {
            // OpenGL requires the full uniform block size past the last bound offset.
            let need = last as usize + BONE_BLOCK;
            if self.bone_bytes.len() < need {
                self.bone_bytes.resize(need, 0);
            }
        }
        let parts = frame.overlay.parts.iter();
        let mut triangles = sky + parts.map(|part| part.indices.len() as u64 / 3).sum::<u64>();
        let [r, g, b] = frame.background();
        let [near_fog, more_fog] = Fog::shares(frame.fog);
        // SAFETY: all objects come from this renderer's own tables.
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
            // OpenGL counts from the bottom.
            gl.viewport(left, self.height - top - height, width, height);
            gl.enable(glow::DEPTH_TEST);
            gl.enable(glow::CULL_FACE);
            gl.color_mask(true, true, true, true);
            gl.depth_mask(true);
            gl.clear_color(r, g, b, 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
            // The picture itself is never see-through, so its alpha stays 1.
            gl.color_mask(true, true, true, false);
            gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
            let sky_panorama = match frame.visible_sky() {
                Some(sky) => Some((sky, sky.panorama.map(|p| texture(p.texture)).transpose()?)),
                None => None,
            };
            if !self.bone_bytes.is_empty() {
                gl.bind_buffer(glow::UNIFORM_BUFFER, Some(self.bones));
                gl.buffer_data_u8_slice(glow::UNIFORM_BUFFER, &self.bone_bytes, glow::STREAM_DRAW);
            }
            if !self.sorted_indices.is_empty() {
                // The vertex array keeps the buffer, and this one gets another before each use.
                gl.bind_vertex_array(Some(self.own_vao));
                gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(self.sorted));
                self.sorted_bytes.clear();
                self.sorted_bytes.reserve(self.sorted_indices.len() * 4);
                for index in &self.sorted_indices {
                    self.sorted_bytes.extend_from_slice(&index.to_ne_bytes());
                }
                gl.buffer_data_u8_slice(
                    glow::ELEMENT_ARRAY_BUFFER,
                    &self.sorted_bytes,
                    glow::STREAM_DRAW,
                );
            }
            if !self.sprite_bytes.is_empty() {
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.sprite_vertices));
                gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &self.sprite_bytes, glow::STREAM_DRAW);
            }
            // Set per-frame uniforms lazily, only for programs actually used in this frame.
            let mut prepared = [false; 11];
            let mut current_program = None;
            let mut current_vao = None;
            let mut current_albedo = None;
            let mut current_second = None;
            let mut current_blend: Option<Blend> = None;
            let mut current_depth_mask = true;
            let mut sky_drawn = false;
            gl.disable(glow::BLEND);
            // How many of `sorted_indices` were drawn, which model bone offset is next,
            // and which sprite vertex is next.
            let mut drawn = 0;
            let mut model_index = 0;
            let mut sprite_vertex = 0;
            // The program that got lights last, and which. Draws beside each other mostly
            // share them.
            let mut lit = None;
            let view_proj_cols = view_proj.to_cols_array();
            let set_blend = |current: &mut Option<Blend>, wanted: Option<Blend>| {
                if *current == wanted {
                    return;
                }
                match wanted {
                    None => gl.disable(glow::BLEND),
                    Some(mode) => {
                        if current.is_none() {
                            gl.enable(glow::BLEND);
                        }
                        match mode {
                            Blend::Alpha => {
                                gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
                            }
                            Blend::Add => gl.blend_func(glow::SRC_ALPHA, glow::ONE),
                            Blend::Multiply => gl.blend_func(glow::DST_COLOR, glow::ZERO),
                        }
                    }
                }
                *current = wanted;
            };
            for run in runs(&order) {
                let starts_blended = match &run[0] {
                    Step::Sprite(_) => true,
                    Step::Draw { draw, .. } => {
                        draw.material.transparency() == Transparency::Blended
                    }
                };
                if !sky_drawn && starts_blended {
                    if let Some((sky, panorama)) = sky_panorama {
                        self.sky.draw(gl, sky, cam.rays(aspect), panorama);
                        current_program = None;
                        current_vao = None;
                        current_albedo = None;
                        current_blend = None;
                        current_depth_mask = true;
                    }
                    sky_drawn = true;
                }
                let draw = match &run[0] {
                    Step::Draw { draw, .. } => *draw,
                    Step::Sprite(sprite) => {
                        let shader = &self.sprite_shader;
                        if current_program != Some(shader.program) {
                            gl.use_program(Some(shader.program));
                            current_program = Some(shader.program);
                        }
                        if !prepared[10] {
                            gl.uniform_matrix_4_f32_slice(
                                shader.mvp.as_ref(),
                                false,
                                &view_proj_cols,
                            );
                            gl.uniform_3_f32(shader.fog_color.as_ref(), r, g, b);
                            gl.uniform_2_f32(shader.fog.as_ref(), near_fog, more_fog);
                            prepared[10] = true;
                        }
                        set_blend(&mut current_blend, Some(sprite.blend));
                        if current_depth_mask {
                            gl.depth_mask(false);
                            current_depth_mask = false;
                        }
                        let [sr, sg, sb, sa] = sprite.color;
                        gl.uniform_4_f32(shader.color.as_ref(), sr, sg, sb, sa);
                        gl.uniform_1_f32(shader.brightness.as_ref(), sprite.brightness);
                        let blend_id = match sprite.blend {
                            Blend::Alpha => 0,
                            Blend::Add => 1,
                            Blend::Multiply => 2,
                        };
                        gl.uniform_1_i32(shader.blend.as_ref(), blend_id);
                        let albedo = texture(sprite.texture)?;
                        if current_albedo != Some(albedo) {
                            gl.active_texture(glow::TEXTURE0);
                            gl.bind_texture(glow::TEXTURE_2D, Some(albedo));
                            current_albedo = Some(albedo);
                        }
                        if current_vao != Some(self.sprite_vao) {
                            gl.bind_vertex_array(Some(self.sprite_vao));
                            current_vao = Some(self.sprite_vao);
                        }
                        gl.disable(glow::CULL_FACE);
                        gl.draw_arrays(glow::TRIANGLES, sprite_vertex, 6);
                        gl.enable(glow::CULL_FACE);
                        sprite_vertex += 6;
                        triangles += 2;
                        continue;
                    }
                };
                let transparency = draw.material.transparency();
                let mesh = &self.meshes[&draw.mesh];
                let (shaders, kind_index) = match draw.material {
                    Material::Unlit { .. }
                    | Material::Lightmapped { .. }
                    | Material::Mark { .. } => (&self.map_shaders, 0),
                    Material::Water { .. } => (&self.water_shaders, 4),
                    Material::Model { .. } => (&self.model_shaders, 6),
                };
                let lights = draw.lit_by(frame.lights);
                let is_cut_out = transparency == Transparency::CutOut;
                let (shader, program_index) = match (lights != 0, is_cut_out) {
                    (false, false) => (&shaders.plain, kind_index),
                    (true, false) => (&shaders.lit, kind_index + 1),
                    (false, true) => (
                        shaders.cut_out.as_ref().unwrap_or(&shaders.plain),
                        kind_index + 2,
                    ),
                    (true, true) => (
                        shaders.lit_cut_out.as_ref().unwrap_or(&shaders.lit),
                        kind_index + 3,
                    ),
                };
                if current_program != Some(shader.program) {
                    gl.use_program(Some(shader.program));
                    current_program = Some(shader.program);
                }
                if !prepared[program_index] {
                    gl.uniform_3_f32(shader.fog_color.as_ref(), r, g, b);
                    gl.uniform_2_f32(shader.fog.as_ref(), near_fog, more_fog);
                    gl.uniform_4_f32(shader.color.as_ref(), 1.0, 1.0, 1.0, 1.0);
                    gl.uniform_3_f32(shader.shine.as_ref(), 0.0, 0.0, 0.0);
                    gl.uniform_1_f32(shader.depth_bias.as_ref(), 0.0);
                    prepared[program_index] = true;
                }
                if lights != 0 {
                    if lit != Some((shader.program, lights)) {
                        shader.set_lights(gl, frame.lights, lights);
                        lit = Some((shader.program, lights));
                    }
                    // Models have all that in their bones.
                    let transform = draw.transform.to_cols_array();
                    gl.uniform_matrix_4_f32_slice(shader.transform.as_ref(), false, &transform);
                    let turn = turn_of(&draw.transform).to_cols_array();
                    gl.uniform_matrix_3_f32_slice(shader.turn.as_ref(), false, &turn);
                }
                let mut mvp = view_proj * draw.transform;
                let mut shows_backs = false;
                let (albedo, second, max_light, glow, [x, y], scale) = match draw.material {
                    Material::Unlit { albedo } => {
                        gl.uniform_4_f32(shader.color.as_ref(), 1.0, 1.0, 1.0, 1.0);
                        gl.uniform_1_f32(shader.depth_bias.as_ref(), 0.0);
                        (
                            texture(albedo)?,
                            self.white,
                            Vec3::ONE,
                            Vec3::ZERO,
                            [0.0; 2],
                            1.0,
                        )
                    }
                    Material::Model {
                        albedo,
                        color: [r, g, b, a],
                        glow,
                        glow_map,
                        both_sides,
                        transparency: _,
                        light,
                    } => {
                        shows_backs = both_sides;
                        let mirrored = if both_sides { 1.0 } else { -1.0 };
                        gl.uniform_1_f32(shader.mirrored.as_ref(), mirrored);
                        gl.uniform_4_f32(shader.color.as_ref(), r, g, b, a);
                        // The bones include the transform, which the light needs.
                        mvp = view_proj;
                        let offset = self.bone_offsets[model_index];
                        model_index += 1;
                        gl.bind_buffer_range(
                            glow::UNIFORM_BUFFER,
                            0,
                            Some(self.bones),
                            offset,
                            BONE_BLOCK as i32,
                        );
                        for (uniform, value) in [
                            (&shader.towards, light.towards),
                            (&shader.shadow, light.shadow),
                            (&shader.direct, light.direct),
                            (&shader.shine, glow),
                        ] {
                            gl.uniform_3_f32(uniform.as_ref(), value.x, value.y, value.z);
                        }
                        if mesh.colors.is_none() {
                            // White for all vertices. OpenGL may forget it in any draw that
                            // reads colors from a buffer, and no vertex array keeps it.
                            gl.vertex_attrib_4_f32(COLOR_SLOT, 1.0, 1.0, 1.0, 1.0);
                        }
                        (
                            texture(albedo)?,
                            glow_map.map_or(Ok(self.white), texture)?,
                            Vec3::ONE,
                            Vec3::ZERO,
                            [0.0; 2],
                            1.0,
                        )
                    }
                    Material::Lightmapped {
                        albedo,
                        lightmap,
                        transparency: _,
                        tint,
                        glow,
                        uv_scale,
                        uv_offset,
                    } => {
                        gl.uniform_4_f32(shader.color.as_ref(), 1.0, 1.0, 1.0, 1.0);
                        gl.uniform_1_f32(shader.depth_bias.as_ref(), 0.0);
                        (
                            texture(albedo)?,
                            texture(lightmap)?,
                            MAX_LIGHT * tint,
                            glow,
                            uv_offset,
                            uv_scale,
                        )
                    }
                    Material::Mark {
                        albedo,
                        lightmap,
                        tint,
                        glow,
                        alpha,
                    } => {
                        gl.uniform_4_f32(shader.color.as_ref(), 1.0, 1.0, 1.0, alpha);
                        // OpenGL clip depth spans [-w, w], twice the [0, w] range of MARK_DEPTH_BIAS.
                        gl.uniform_1_f32(shader.depth_bias.as_ref(), 2.0 * MARK_DEPTH_BIAS);
                        (
                            texture(albedo)?,
                            texture(lightmap)?,
                            MAX_LIGHT * tint,
                            glow,
                            [0.0; 2],
                            1.0,
                        )
                    }
                    Material::Water {
                        albedo,
                        lightmap,
                        glow,
                        uv_scale,
                        uv_offset,
                        wave,
                    } => {
                        gl.uniform_1_f32(shader.wave.as_ref(), wave);
                        gl.uniform_1_f32(shader.wave_size.as_ref(), WAVE);
                        (
                            texture(albedo)?,
                            texture(lightmap)?,
                            Vec3::splat(MAX_LIGHT),
                            Vec3::splat(glow),
                            uv_offset,
                            uv_scale,
                        )
                    }
                };
                let is_blended = transparency == Transparency::Blended;
                set_blend(&mut current_blend, is_blended.then_some(Blend::Alpha));
                if !is_blended != current_depth_mask {
                    gl.depth_mask(!is_blended);
                    current_depth_mask = !is_blended;
                }
                for (uniform, value) in [(&shader.glow, glow), (&shader.max_light, max_light)] {
                    gl.uniform_3_f32(uniform.as_ref(), value.x, value.y, value.z);
                }
                gl.uniform_3_f32(shader.uv.as_ref(), x, y, scale);
                if current_second != Some(second) {
                    gl.active_texture(glow::TEXTURE1);
                    gl.bind_texture(glow::TEXTURE_2D, Some(second));
                    current_second = Some(second);
                }
                if current_albedo != Some(albedo) {
                    gl.active_texture(glow::TEXTURE0);
                    gl.bind_texture(glow::TEXTURE_2D, Some(albedo));
                    current_albedo = Some(albedo);
                }
                let mvp = mvp.to_cols_array();
                gl.uniform_matrix_4_f32_slice(shader.mvp.as_ref(), false, &mvp);
                if draw.vertices.is_empty() {
                    if current_vao != Some(mesh.vao) {
                        gl.bind_vertex_array(Some(mesh.vao));
                        current_vao = Some(mesh.vao);
                    }
                } else {
                    let vertices = model_vertex_bytes(draw.vertices);
                    gl.bind_vertex_array(Some(self.own_vao));
                    current_vao = None;
                    gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(mesh.indices));
                    match mesh.colors {
                        Some(colors) => read_colors(gl, colors),
                        None => gl.disable_vertex_attrib_array(COLOR_SLOT),
                    }
                    gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.own_vertices));
                    // The driver keeps the old contents for draws that still need them.
                    gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &vertices, glow::STREAM_DRAW);
                }
                let count: u32 = run
                    .iter()
                    .map(|step| match step {
                        Step::Draw { indices, .. } => indices.len() as u32,
                        Step::Sprite(_) => 0,
                    })
                    .sum();
                triangles += u64::from(count) / 3;
                let draw_indices = |start: u32| {
                    let (count, start) = (count as i32, start as i32 * 4);
                    gl.draw_elements(glow::TRIANGLES, count, glow::UNSIGNED_INT, start);
                };
                if shows_backs {
                    gl.disable(glow::CULL_FACE);
                }
                if let [Step::Draw { indices, .. }] = run {
                    draw_indices(indices.start);
                } else {
                    gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(self.sorted));
                    draw_indices(drawn);
                    gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(mesh.indices));
                    drawn += count;
                }
                if shows_backs {
                    gl.enable(glow::CULL_FACE);
                }
            }
            if !sky_drawn && let Some((sky, panorama)) = sky_panorama {
                self.sky.draw(gl, sky, cam.rays(aspect), panorama);
            }
            // Restore standard alpha blending before the overlay draws.
            gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
            gl.bind_vertex_array(None);
            gl.viewport(0, 0, self.width, self.height);
        }
        let size = [self.width, self.height];
        self.overlay.draw(gl, frame.overlay, size, texture)?;
        // Submit the offscreen frame right away so the GPU renders it while `present` waits
        // for the screen's frame callback, without touching the window swapchain yet.
        // SAFETY: plain flush on the current context.
        unsafe { gl.flush() };
        measurements::add(measurements::DRAW_CALLS, draw_calls);
        measurements::add(measurements::TRIANGLES, triangles);
        measurements::set_bytes(measurements::TEXTURE_MEMORY, self.texture_bytes);
        measurements::set_bytes(measurements::MESH_MEMORY, self.mesh_bytes);
        #[cfg(debug_assertions)]
        self.check()?;
        Ok(())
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
        #[cfg(debug_assertions)]
        self.check()?;
        Ok(())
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
        let rows: Vec<&[u8]> = pixels.rchunks_exact(stride).collect();
        let rgba = rows.concat();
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
                .for_each(|t| self.gl.delete_texture(t.texture));
            self.gl.delete_texture(self.white);
            self.overlay.delete(&self.gl);
            self.sky.delete(&self.gl);
            for shaders in [&self.map_shaders, &self.water_shaders, &self.model_shaders] {
                for shader in shaders.all() {
                    self.gl.delete_program(shader.program);
                }
            }
            self.gl.delete_program(self.sprite_shader.program);
            self.gl.delete_vertex_array(self.sprite_vao);
            self.gl.delete_buffer(self.sprite_vertices);
            self.gl.delete_buffer(self.bones);
            self.gl.delete_vertex_array(self.own_vao);
            self.gl.delete_buffer(self.own_vertices);
            self.gl.delete_buffer(self.sorted);
            self.gl.delete_framebuffer(self.framebuffer);
            self.gl.delete_renderbuffer(self.color);
            self.gl.delete_renderbuffer(self.depth);
        }
    }
}
