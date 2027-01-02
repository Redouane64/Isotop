// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{build_program, device};
use glow::HasContext;
use render_api::*;

const VERTEX: &str = "
in vec2 a_position;
in vec2 a_uv;
in vec4 a_color;
uniform vec2 u_size;
out vec2 v_uv;
out vec4 v_color;
void main() {
    v_uv = a_uv;
    v_color = a_color;
    vec2 place = a_position / u_size * 2.0 - 1.0;
    gl_Position = vec4(place.x, -place.y, 0.0, 1.0);
}";

const FRAGMENT: &str = "
in vec2 v_uv;
in vec4 v_color;
uniform sampler2D u_texture;
out vec4 o_color;
void main() {
    o_color = texture(u_texture, v_uv) * v_color;
}";

/// Draws overlays from buffers that every frame fills anew.
pub struct OverlayPainter {
    program: glow::Program,
    size: Option<glow::UniformLocation>,
    vao: glow::VertexArray,
    vertices: glow::Buffer,
    indices: glow::Buffer,
    vertex_bytes: Vec<u8>,
    index_bytes: Vec<u8>,
}

impl OverlayPainter {
    pub fn new(gl: &glow::Context, header: &str) -> Result<Self, RenderError> {
        let attributes = ["a_position", "a_uv", "a_color"];
        let sources = [VERTEX, FRAGMENT];
        let program = build_program(gl, header, sources, &attributes, &["u_texture"])?;
        // SAFETY: plain calls on a current context, with objects created here.
        // The layout matches `write_vertices`: 2 + 2 floats and 4 bytes, 20 in all.
        unsafe {
            let vao = gl.create_vertex_array().map_err(device)?;
            let vertices = gl.create_buffer().map_err(device)?;
            let indices = gl.create_buffer().map_err(device)?;
            gl.bind_vertex_array(Some(vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vertices));
            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(indices));
            for (slot, size, kind, offset) in [
                (0, 2, glow::FLOAT, 0),
                (1, 2, glow::FLOAT, 8),
                (2, 4, glow::UNSIGNED_BYTE, 16),
            ] {
                let is_color = kind == glow::UNSIGNED_BYTE;
                gl.enable_vertex_attrib_array(slot);
                gl.vertex_attrib_pointer_f32(slot, size, kind, is_color, 20, offset);
            }
            gl.bind_vertex_array(None);
            Ok(Self {
                size: gl.get_uniform_location(program, "u_size"),
                program,
                vao,
                vertices,
                indices,
                vertex_bytes: Vec::new(),
                index_bytes: Vec::new(),
            })
        }
    }

    /// Draws on the bound framebuffer of this size. `overlay` must be valid.
    pub fn draw(
        &mut self,
        gl: &glow::Context,
        overlay: &Overlay,
        [width, height]: [i32; 2],
        texture: impl Fn(TextureId) -> Result<glow::Texture, RenderError>,
    ) -> Result<(), RenderError> {
        if overlay.parts.is_empty() {
            return Ok(());
        }
        write_vertices(&mut self.vertex_bytes, &overlay.vertices);
        self.index_bytes.clear();
        self.index_bytes.reserve(overlay.indices.len() * 4);
        for index in &overlay.indices {
            self.index_bytes.extend_from_slice(&index.to_ne_bytes());
        }
        // SAFETY: every index and every part's range was validated.
        unsafe {
            gl.disable(glow::DEPTH_TEST);
            gl.disable(glow::CULL_FACE);
            gl.enable(glow::BLEND);
            gl.enable(glow::SCISSOR_TEST);
            gl.use_program(Some(self.program));
            gl.uniform_2_f32(self.size.as_ref(), width as f32, height as f32);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_vertex_array(Some(self.vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.vertices));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &self.vertex_bytes, glow::STREAM_DRAW);
            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(self.indices));
            gl.buffer_data_u8_slice(
                glow::ELEMENT_ARRAY_BUFFER,
                &self.index_bytes,
                glow::STREAM_DRAW,
            );
            let mut result = Ok(());
            let mut bound_texture = None;
            for part in &overlay.parts {
                match texture(part.texture) {
                    Ok(texture) => {
                        if bound_texture != Some(texture) {
                            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
                            bound_texture = Some(texture);
                        }
                    }
                    Err(error) => {
                        result = Err(error);
                        break;
                    }
                }
                let bound = |at: u32, size: i32| at.min(size as u32) as i32;
                let [left, top, right, bottom] = part.clip;
                let (left, right) = (bound(left, width), bound(right, width));
                let (top, bottom) = (bound(top, height), bound(bottom, height));
                // OpenGL counts rows from the bottom.
                gl.scissor(
                    left,
                    height - bottom,
                    (right - left).max(0),
                    (bottom - top).max(0),
                );
                let count = part.indices.len() as i32;
                let start = part.indices.start as i32 * 4;
                gl.draw_elements(glow::TRIANGLES, count, glow::UNSIGNED_INT, start);
            }
            gl.disable(glow::SCISSOR_TEST);
            gl.bind_vertex_array(None);
            result
        }
    }

    pub fn delete(&self, gl: &glow::Context) {
        // SAFETY: the objects belong to this context.
        unsafe {
            gl.delete_program(self.program);
            gl.delete_vertex_array(self.vao);
            gl.delete_buffer(self.vertices);
            gl.delete_buffer(self.indices);
        }
    }
}

fn write_vertices(bytes: &mut Vec<u8>, vertices: &[OverlayVertex]) {
    bytes.clear();
    bytes.reserve(vertices.len() * 20);
    for v in vertices {
        bytes.extend_from_slice(v.position.map(f32::to_ne_bytes).as_flattened());
        bytes.extend_from_slice(v.uv.map(f32::to_ne_bytes).as_flattened());
        bytes.extend_from_slice(&v.color);
    }
}
