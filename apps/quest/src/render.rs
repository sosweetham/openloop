use std::cell::RefCell;
use std::num::NonZeroU32;

use glow::HasContext;

use crate::gpu::{Pass, Timers};

const GL_TEXTURE_EXTERNAL_OES: u32 = 0x8D65;

/// A full-screen triangle; `v_pos` runs 0..1 from the bottom-left.
pub const VERTEX: &str = r#"#version 300 es
out vec2 v_pos;
void main() {
    vec2 xy = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
    v_pos = xy;
    gl_Position = vec4(xy * 2.0 - 1.0, 0.0, 1.0);
}
"#;

// Decoded video is gamma-encoded and the swapchain is sRGB, which re-encodes on write, so the
// shader linearises first. Video rows run top-down; GL framebuffers run bottom-up.
// Texture coordinates need highp: Adreno runs mediump as fp16, whose 11 bits cannot address the
// texels of a 3000-texel-wide video (in [0.5, 1) it steps 1/2048, so the right eye repeats
// columns). With highp and a swapchain the size of the eye, each pixel lands on a texel centre.
const FRAGMENT: &str = r#"#version 300 es
#extension GL_OES_EGL_image_external_essl3 : require
precision highp float;
uniform samplerExternalOES u_video;
uniform vec2 u_offset;
uniform vec2 u_scale;
// When the picture is drawn into fewer pixels than it has texels, one bilinear tap would skip
// texels and lines would break up; a pixel then takes u_taps taps across and down, u_step apart in
// texture coordinates (at most a texel), weighted by a tent falling to nothing u_reach from its
// centre (`screen::spread`). Every tap is held inside u_clamp, half a texel in from the picture's
// edges, so the padding a decoder adds below a picture never bleeds into its last lines.
uniform vec2 u_step;
uniform ivec2 u_taps;
uniform vec2 u_reach;
uniform vec4 u_clamp;
uniform vec4 u_hold;
in vec2 v_pos;
out vec4 color;
vec3 to_linear(vec3 c) {
    return mix(c / 12.92, pow((c + 0.055) / 1.055, vec3(2.4)), step(0.04045, c));
}
vec3 at(vec2 uv) {
    return to_linear(texture(u_video, clamp(uv, u_clamp.xy, u_clamp.zw)).rgb);
}
float tent(float offset, float reach) {
    return reach > 0.0 ? max(1.0 - abs(offset) / reach, 0.0) : 1.0;
}
void main() {
    vec2 uv = u_offset + vec2(v_pos.x, 1.0 - v_pos.y) * u_scale;
    vec2 centre = 0.5 * vec2(u_taps - 1);
    vec3 c = vec3(0.0);
    float total = 0.0;
    for (int j = 0; j < u_taps.y; j++) {
        for (int i = 0; i < u_taps.x; i++) {
            vec2 offset = (vec2(float(i), float(j)) - centre) * u_step;
            float weight = tent(offset.x, u_reach.x) * tent(offset.y, u_reach.y);
            c += weight * at(uv + offset);
            total += weight;
        }
    }
    c /= total;
    color = vec4(mix(c, u_hold.rgb, u_hold.a), 1.0);
}
"#;

// A photo, uploaded to an sRGB texture with its rows top-down; sampling it linearises.
const PHOTO: &str = r#"#version 300 es
precision highp float;
uniform sampler2D u_photo;
in vec2 v_pos;
out vec4 color;
void main() {
    color = vec4(texture(u_photo, vec2(v_pos.x, 1.0 - v_pos.y)).rgb, 1.0);
}
"#;

/// # Safety
/// The GLES context must be current.
pub unsafe fn program(
    gl: &glow::Context,
    vertex: &str,
    fragment: &str,
) -> Result<glow::Program, String> {
    // SAFETY: forwarded from the caller.
    unsafe {
        let program = gl.create_program()?;
        for (kind, source) in [
            (glow::VERTEX_SHADER, vertex),
            (glow::FRAGMENT_SHADER, fragment),
        ] {
            let shader = gl.create_shader(kind)?;
            gl.shader_source(shader, source);
            gl.compile_shader(shader);
            if !gl.get_shader_compile_status(shader) {
                return Err(format!("shader: {}", gl.get_shader_info_log(shader)));
            }
            gl.attach_shader(program, shader);
            gl.delete_shader(shader);
        }
        gl.link_program(program);
        if !gl.get_program_link_status(program) {
            return Err(format!("program: {}", gl.get_program_info_log(program)));
        }
        Ok(program)
    }
}

/// Linear; the swapchain encodes it.
pub const PLACEHOLDER: [f32; 3] = [0.06, 0.08, 0.11];

pub struct Renderer {
    pub gl: glow::Context,
    framebuffer: glow::Framebuffer,
    program: glow::Program,
    photo: glow::Program,
    vertex_array: glow::VertexArray,
    offset: Option<glow::UniformLocation>,
    scale: Option<glow::UniformLocation>,
    step: Option<glow::UniformLocation>,
    taps: Option<glow::UniformLocation>,
    reach: Option<glow::UniformLocation>,
    clamp: Option<glow::UniformLocation>,
    hold: Option<glow::UniformLocation>,
    timers: Option<RefCell<Timers>>,
}

impl Renderer {
    pub fn new(gl: glow::Context) -> Result<Self, String> {
        // SAFETY: the GLES context is current.
        unsafe {
            let framebuffer = gl.create_framebuffer()?;
            let vertex_array = gl.create_vertex_array()?;
            let program = program(&gl, VERTEX, FRAGMENT)?;
            let photo = self::program(&gl, VERTEX, PHOTO)?;
            let offset = gl.get_uniform_location(program, "u_offset");
            let scale = gl.get_uniform_location(program, "u_scale");
            let step = gl.get_uniform_location(program, "u_step");
            let taps = gl.get_uniform_location(program, "u_taps");
            let reach = gl.get_uniform_location(program, "u_reach");
            let clamp = gl.get_uniform_location(program, "u_clamp");
            let hold = gl.get_uniform_location(program, "u_hold");
            let timers = Timers::new(&gl).map(RefCell::new);
            Ok(Self {
                gl,
                framebuffer,
                program,
                photo,
                vertex_array,
                offset,
                scale,
                step,
                taps,
                reach,
                clamp,
                hold,
                timers,
            })
        }
    }

    /// Runs `draw`, timing what it asks of the GPU as `pass` (`crate::gpu`). `draw` times
    /// nothing itself.
    pub fn timed<T>(&self, pass: Pass, draw: impl FnOnce() -> T) -> T {
        let begun = self
            .timers
            .as_ref()
            .is_some_and(|t| t.borrow_mut().begin(&self.gl, pass));
        let out = draw();
        if let Some(timers) = self.timers.as_ref().filter(|_| begun) {
            timers.borrow_mut().end(&self.gl);
        }
        out
    }

    /// Once a display frame: see [`Timers::frame`].
    pub fn frame_timers(&self) {
        if let Some(timers) = &self.timers {
            timers.borrow_mut().frame(&self.gl);
        }
    }

    /// Shown while there is no video.
    pub fn placeholder(&self, target: u32, width: u32, height: u32) {
        self.clear(target, width, height, PLACEHOLDER);
    }

    /// Fills `target` with `colour`, linear.
    pub fn clear(&self, target: u32, width: u32, height: u32, [r, g, b]: [f32; 3]) {
        let gl = &self.gl;
        // SAFETY: `target` is a live swapchain texture name; the context is current.
        unsafe {
            self.bind_target(target);
            gl.viewport(0, 0, width as i32, height as i32);
            gl.clear_color(r, g, b, 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.flush();
        }
    }

    /// Draws one eye of the side-by-side video into `target`: `picture` is the decoded picture's
    /// `[u, v, width, height]` in the video texture, both eyes together, faded by `hold` (0 to 1)
    /// towards [`PLACEHOLDER`].
    #[allow(clippy::too_many_arguments)]
    pub fn eye(
        &self,
        target: u32,
        width: u32,
        height: u32,
        video: glow::Texture,
        picture: [f32; 4],
        eye: usize,
        hold: f32,
    ) {
        let [u, v, w, h] = picture;
        let gl = &self.gl;
        // SAFETY: live swapchain texture and video texture; the context is current.
        unsafe {
            self.bind_target(target);
            gl.viewport(0, 0, width as i32, height as i32);
            gl.use_program(Some(self.program));
            gl.bind_vertex_array(Some(self.vertex_array));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(GL_TEXTURE_EXTERNAL_OES, Some(video));
            gl.uniform_2_f32(self.offset.as_ref(), u + eye as f32 * w * 0.5, v);
            gl.uniform_2_f32(self.scale.as_ref(), w * 0.5, h);
            gl.uniform_2_f32(self.step.as_ref(), 0.0, 0.0);
            gl.uniform_2_i32(self.taps.as_ref(), 1, 1);
            gl.uniform_2_f32(self.reach.as_ref(), 0.0, 0.0);
            gl.uniform_4_f32(self.clamp.as_ref(), 0.0, 0.0, 1.0, 1.0);
            let [r, g, b] = PLACEHOLDER;
            gl.uniform_4_f32(self.hold.as_ref(), r, g, b, hold);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.flush();
        }
    }

    /// Draws the whole decoded picture `[u, v, width, height]` of `video`, `texels` across and
    /// down, into `target`, sampling only inside `within`, `[u0, v0, u1, v1]`.
    pub fn picture(
        &self,
        target: u32,
        (width, height): (u32, u32),
        video: glow::Texture,
        (picture, within): ([f32; 4], [f32; 4]),
        texels: (u32, u32),
    ) {
        let [u, v, w, h] = picture;
        let spread = crate::screen::spread(picture, texels, (width, height));
        let gl = &self.gl;
        // SAFETY: live swapchain texture and video texture; the context is current.
        unsafe {
            self.bind_target(target);
            gl.viewport(0, 0, width as i32, height as i32);
            gl.use_program(Some(self.program));
            gl.bind_vertex_array(Some(self.vertex_array));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(GL_TEXTURE_EXTERNAL_OES, Some(video));
            gl.uniform_2_f32(self.offset.as_ref(), u, v);
            gl.uniform_2_f32(self.scale.as_ref(), w, h);
            let ([step_u, step_v], [taps_u, taps_v]) = (spread.step, spread.taps);
            gl.uniform_2_f32(self.step.as_ref(), step_u, step_v);
            gl.uniform_2_i32(self.taps.as_ref(), taps_u as i32, taps_v as i32);
            gl.uniform_2_f32(self.reach.as_ref(), spread.reach[0], spread.reach[1]);
            let [u0, v0, u1, v1] = within;
            gl.uniform_4_f32(self.clamp.as_ref(), u0, v0, u1, v1);
            gl.uniform_4_f32(self.hold.as_ref(), 0.0, 0.0, 0.0, 0.0);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.flush();
        }
    }

    /// Draws `photo`, an sRGB texture, over the whole of `target`.
    pub fn photo(&self, target: u32, width: u32, height: u32, photo: glow::Texture) {
        let gl = &self.gl;
        // SAFETY: live swapchain texture and photo texture; the context is current.
        unsafe {
            self.bind_target(target);
            gl.viewport(0, 0, width as i32, height as i32);
            gl.use_program(Some(self.photo));
            gl.bind_vertex_array(Some(self.vertex_array));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(photo));
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.flush();
        }
    }

    pub fn vertex_array(&self) -> glow::VertexArray {
        self.vertex_array
    }

    pub unsafe fn bind_target(&self, target: u32) {
        let gl = &self.gl;
        let texture = NonZeroU32::new(target).map(glow::NativeTexture);
        // SAFETY: forwarded from the caller.
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
            gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                texture,
                0,
            );
        }
    }
}
