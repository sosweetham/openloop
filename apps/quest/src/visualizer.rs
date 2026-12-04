//! The music's visualizers, drawn as the world around the wearer by `visualizer.frag` in each
//! eye (docs/ARCHITECTURE.md § Media).

use glam::{Mat3, Quat};
use glow::HasContext;
use openloop_protocol::View;

use crate::pictures::Colour;
use crate::render::{PLACEHOLDER, Renderer, VERTEX, program};
use crate::scope::Spectrum;

const FRAGMENT: &str = include_str!("visualizer.frag");
/// Of each eye's swapchain, which the compositor scales up: the scenes are soft, and every pixel
/// of them costs up to nine octaves of 3D noise.
pub const SCALE: f32 = 0.6;

/// What a visualizer shows in one frame.
pub struct Scene<'a> {
    /// Which of the shader's scenes.
    pub mode: i32,
    /// Seconds; the scenes drift with it.
    pub time: f32,
    pub spectrum: &'a Spectrum,
    pub palette: [Colour; 3],
    /// 0 shows the placeholder, 1 the scene.
    pub fade: f32,
}

pub struct Visualizer {
    program: glow::Program,
    orient: Option<glow::UniformLocation>,
    eye: Option<glow::UniformLocation>,
    tan: Option<glow::UniformLocation>,
    time: Option<glow::UniformLocation>,
    bands: Option<glow::UniformLocation>,
    peaks: Option<glow::UniformLocation>,
    levels: Option<glow::UniformLocation>,
    palette: Option<glow::UniformLocation>,
    mode: Option<glow::UniformLocation>,
    fade: Option<glow::UniformLocation>,
    rest: Option<glow::UniformLocation>,
}

impl Visualizer {
    pub fn new(gl: &glow::Context) -> Result<Self, String> {
        // SAFETY: the GLES context is current.
        unsafe {
            let program = program(gl, VERTEX, FRAGMENT)?;
            let at = |name: &str| gl.get_uniform_location(program, name);
            Ok(Self {
                orient: at("u_orient"),
                eye: at("u_eye"),
                tan: at("u_tan"),
                time: at("u_time"),
                bands: at("u_bands[0]"),
                peaks: at("u_peaks[0]"),
                levels: at("u_levels"),
                palette: at("u_palette[0]"),
                mode: at("u_mode"),
                fade: at("u_fade"),
                rest: at("u_rest"),
                program,
            })
        }
    }

    /// The part of an eye's swapchain `size` the scene is drawn into, from its bottom-left.
    pub fn extent((width, height): (u32, u32)) -> (u32, u32) {
        let scale = |side: u32| ((side as f32 * SCALE).round() as u32).max(1);
        (scale(width), scale(height))
    }

    /// Draws `scene` as `view` sees it into [`Visualizer::extent`] of `target`, an eye's
    /// swapchain image of `size`.
    pub fn draw(
        &self,
        renderer: &Renderer,
        target: u32,
        size: (u32, u32),
        view: &View,
        scene: &Scene<'_>,
    ) {
        let (width, height) = Self::extent(size);
        let orient = Mat3::from_quat(Quat::from_array(view.pose.orientation));
        let fov = &view.fov;
        let spectrum = scene.spectrum;
        let palette = scene.palette.as_flattened();
        let gl = &renderer.gl;
        // SAFETY: `target` is a live swapchain texture; the context is current.
        unsafe {
            renderer.bind_target(target);
            gl.viewport(0, 0, width as i32, height as i32);
            gl.use_program(Some(self.program));
            gl.bind_vertex_array(Some(renderer.vertex_array()));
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
            gl.uniform_1_f32(self.time.as_ref(), scene.time);
            gl.uniform_1_f32_slice(self.bands.as_ref(), &spectrum.bands);
            gl.uniform_1_f32_slice(self.peaks.as_ref(), &spectrum.peaks);
            gl.uniform_4_f32(
                self.levels.as_ref(),
                spectrum.bass,
                spectrum.mid,
                spectrum.treble,
                spectrum.beat,
            );
            gl.uniform_3_f32_slice(self.palette.as_ref(), palette);
            gl.uniform_1_i32(self.mode.as_ref(), scene.mode);
            gl.uniform_1_f32(self.fade.as_ref(), scene.fade);
            let [r, g, b] = PLACEHOLDER;
            gl.uniform_3_f32(self.rest.as_ref(), r, g, b);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.flush();
        }
    }
}
