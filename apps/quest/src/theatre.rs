//! The theatre environment: a cinema hall drawn as the world around the wearer by `theatre.frag`
//! in each eye, laid out by `crate::hall` and lit by the picture's glow from `crate::cinema`
//! (docs/ARCHITECTURE.md § Media).

use glam::{Mat3, Quat};
use glow::HasContext;
use openloop_protocol::View;

use crate::hall::Uniforms;
use crate::render::{PLACEHOLDER, Renderer, VERTEX, program};
use crate::screen::Layout;

// `glow(i)` is the picture's third `i`, left to right, as `crate::cinema` keeps it.
const HEADER: &str = r#"#version 300 es
precision highp float;
uniform sampler2D u_glow;
vec3 glow(int i) { return texelFetch(u_glow, ivec2(i, 0), 0).rgb; }
"#;
const BODY: &str = include_str!("theatre.frag");
/// Of each eye's swapchain, which the compositor scales up: the hall is dark and soft, and each of
/// its pixels walks the seats its ray passes.
pub const SCALE: f32 = 0.7;

pub struct Theatre {
    program: glow::Program,
    orient: Option<glow::UniformLocation>,
    eye: Option<glow::UniformLocation>,
    tan: Option<glow::UniformLocation>,
    place: Option<glow::UniformLocation>,
    screen: Option<glow::UniformLocation>,
    radius: Option<glow::UniformLocation>,
    up: Option<glow::UniformLocation>,
    room: Option<glow::UniformLocation>,
    floor: Option<glow::UniformLocation>,
    seats: Option<glow::UniformLocation>,
    fade: Option<glow::UniformLocation>,
    rest: Option<glow::UniformLocation>,
}

impl Theatre {
    pub fn new(gl: &glow::Context) -> Result<Self, String> {
        // SAFETY: the GLES context is current.
        unsafe {
            let program = program(gl, VERTEX, &format!("{HEADER}{BODY}"))?;
            let at = |name: &str| gl.get_uniform_location(program, name);
            gl.use_program(Some(program));
            gl.uniform_1_i32(at("u_glow").as_ref(), 0);
            Ok(Self {
                orient: at("u_orient"),
                eye: at("u_eye"),
                tan: at("u_tan"),
                place: at("u_place"),
                screen: at("u_screen"),
                radius: at("u_radius"),
                up: at("u_up"),
                room: at("u_room"),
                floor: at("u_floor"),
                seats: at("u_seats"),
                fade: at("u_fade"),
                rest: at("u_rest"),
                program,
            })
        }
    }

    /// The part of an eye's swapchain `size` the hall is drawn into, from its bottom-left.
    pub fn extent((width, height): (u32, u32)) -> (u32, u32) {
        let scale = |side: u32| ((side as f32 * SCALE).round() as u32).max(1);
        (scale(width), scale(height))
    }

    /// Draws the hall around `screen` as `view` sees it into [`Theatre::extent`] of `target`, an
    /// eye's swapchain image of `size`, lit by `glow` and `fade` of the way in from the
    /// placeholder, premultiplied. While `up`, the screen's layer lies under the hall, which is
    /// clear where the screen is the nearest thing to the eye; otherwise its place is front wall.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        renderer: &Renderer,
        target: u32,
        size: (u32, u32),
        view: &View,
        screen: &Layout,
        up: bool,
        glow: glow::Texture,
        fade: f32,
    ) {
        let (width, height) = Self::extent(size);
        let orient = Mat3::from_quat(Quat::from_array(view.pose.orientation));
        let fov = &view.fov;
        let hall = Uniforms::new(screen);
        let gl = &renderer.gl;
        // SAFETY: `target` is a live swapchain texture and `glow` a live texture; the context is
        // current.
        unsafe {
            renderer.bind_target(target);
            gl.viewport(0, 0, width as i32, height as i32);
            gl.use_program(Some(self.program));
            gl.bind_vertex_array(Some(renderer.vertex_array()));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(glow));
            gl.uniform_matrix_3_f32_slice(self.orient.as_ref(), false, &orient.to_cols_array());
            let [x, y, z] = view.pose.position;
            gl.uniform_3_f32(self.eye.as_ref(), x, y, z);
            gl.uniform_4_f32(
                self.tan.as_ref(),
                fov.left.tan(),
                fov.right.tan(),
                fov.down.tan(),
                fov.up.tan(),
            );
            gl.uniform_4_f32_slice(self.place.as_ref(), &hall.place);
            gl.uniform_4_f32_slice(self.screen.as_ref(), &hall.screen);
            gl.uniform_1_f32(self.radius.as_ref(), hall.radius);
            gl.uniform_1_f32(self.up.as_ref(), if up { 1.0 } else { 0.0 });
            gl.uniform_4_f32_slice(self.room.as_ref(), &hall.room);
            gl.uniform_4_f32_slice(self.floor.as_ref(), &hall.floor);
            gl.uniform_2_f32_slice(self.seats.as_ref(), &hall.seats);
            gl.uniform_1_f32(self.fade.as_ref(), fade);
            let [r, g, b] = PLACEHOLDER;
            gl.uniform_3_f32(self.rest.as_ref(), r, g, b);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.flush();
        }
    }
}
