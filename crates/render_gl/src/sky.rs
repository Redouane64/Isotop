// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{build_program, device};
use glam::Vec3;
use glow::HasContext;
use render_api::*;

/// One triangle that is larger than the picture.
const VERTEX: &str = "
uniform vec3 u_rays[3];
out vec3 v_way;
void main() {
    vec2 at = vec2(gl_VertexID == 1 ? 3.0 : -1.0, gl_VertexID == 2 ? 3.0 : -1.0);
    v_way = u_rays[0] + u_rays[1] * at.x + u_rays[2] * at.y;
    gl_Position = vec4(at, 0.0, 1.0);
}";

/// The steps that the documentation of `Sky` lists. Straight up and down, a place
/// around the horizon does not exist, but nothing of the panorama is seen there.
const FRAGMENT: &str = "
in vec3 v_way;
uniform vec3 u_horizon;
uniform vec3 u_top;
uniform vec3 u_ground;
uniform float u_haze;
uniform vec3 u_sun;
uniform vec3 u_sun_color;
uniform vec4 u_sun_size; // Its disc, its edge, its glow and the share of that.
uniform float u_height; // 0 without a panorama.
uniform sampler2D u_panorama;
out vec4 o_color;
void main() {
    vec3 way = normalize(v_way);
    float up = max(way.z, 0.0);
    vec3 color = mix(u_top, u_horizon, (1.0 - up) * (1.0 - up));
    float far = distance(way, u_sun);
    float disc = 1.0 - smoothstep(u_sun_size.x, u_sun_size.y, far);
    float glow = max(1.0 - far / u_sun_size.z, 0.0);
    glow *= glow;
    color = min(color + u_sun_color * (disc + glow * glow * u_sun_size.w), 1.0);
    if (u_height > 0.0 && way.z > -u_haze) {
        float down = 1.0 - atan(up, length(way.xy)) / u_height;
        if (down > 0.0) {
            vec2 at = vec2(0.5 - atan(way.y, way.x) / 6.2831853, down);
            vec4 seen = textureLod(u_panorama, at, 0.0);
            color = mix(color, seen.rgb, seen.a * min(down * 4.0, 1.0));
        }
    }
    o_color = vec4(mix(color, u_ground, smoothstep(0.0, u_haze, -way.z)), 1.0);
}";

/// Fills the picture with the sky.
pub struct SkyPainter {
    program: glow::Program,
    /// Holds nothing, but OpenGL wants one.
    vao: glow::VertexArray,
}

impl SkyPainter {
    pub fn new(gl: &glow::Context, header: &str) -> Result<Self, RenderError> {
        let program = build_program(gl, header, [VERTEX, FRAGMENT], &[], &["u_panorama"])?;
        // SAFETY: a plain call on a current context.
        let vao = unsafe { gl.create_vertex_array() }.map_err(device)?;
        Ok(Self { program, vao })
    }

    /// Draws on the bound framebuffer, before anything else is drawn. `rays` is
    /// what `Camera::rays` returns.
    pub fn draw(
        &self,
        gl: &glow::Context,
        sky: &Sky,
        rays: [Vec3; 3],
        panorama: Option<glow::Texture>,
    ) {
        let (towards, sun) = match sky.sun {
            Some(sun) => (sun.towards, sun.color),
            None => (Vec3::Z, [0.0; 3]),
        };
        let height = sky.panorama.map_or(0.0, |panorama| panorama.height);
        // SAFETY: the program and the empty vertex array belong to this context.
        unsafe {
            let uniform = |name| gl.get_uniform_location(self.program, name);
            gl.use_program(Some(self.program));
            let rays = rays.map(|ray| ray.to_array());
            gl.uniform_3_f32_slice(uniform("u_rays").as_ref(), rays.as_flattened());
            for (name, [r, g, b]) in [
                ("u_horizon", sky.horizon),
                ("u_top", sky.top),
                ("u_ground", sky.ground),
                ("u_sun", towards.to_array()),
                ("u_sun_color", sun),
            ] {
                gl.uniform_3_f32(uniform(name).as_ref(), r, g, b);
            }
            gl.uniform_1_f32(uniform("u_haze").as_ref(), Sky::HAZE);
            gl.uniform_1_f32(uniform("u_height").as_ref(), height);
            gl.uniform_4_f32(
                uniform("u_sun_size").as_ref(),
                SkySun::DISC,
                SkySun::EDGE,
                SkySun::GLOW,
                SkySun::GLOW_SHARE,
            );
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, panorama);
            gl.disable(glow::BLEND);
            gl.disable(glow::DEPTH_TEST);
            gl.bind_vertex_array(Some(self.vao));
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.enable(glow::DEPTH_TEST);
        }
    }

    pub fn delete(&self, gl: &glow::Context) {
        // SAFETY: both belong to this context.
        unsafe {
            gl.delete_program(self.program);
            gl.delete_vertex_array(self.vao);
        }
    }
}
