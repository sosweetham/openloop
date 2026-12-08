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
// An HDR movie's taps are each taken to light in cd/m² by `hdr::GLSL` before they are weighed,
// and the weighed light tone-mapped once and dithered, as 8 bits would band its gradients.
const FRAGMENT: &str = r#"#version 300 es
#extension GL_OES_EGL_image_external_essl3 : require
precision highp float;
precision highp int;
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
{light}
vec3 at(vec2 uv) {
    return light(texture(u_video, clamp(uv, u_clamp.xy, u_clamp.zw)).rgb);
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
    {show}
    {dither}
    color = vec4(mix(c, u_hold.rgb, u_hold.a), 1.0);
}
"#;

const SDR_LIGHT: &str = "vec3 light(vec3 c) { return to_linear(c); }";
const HDR_LIGHT: &str = "vec3 light(vec3 c) { return hdr_nits(c); }";
const HDR_SHOW: &str = "c = hdr_show(c);";
// Triangular noise of two uniforms from a 32-bit integer hash of the pixel (hence highp int): a
// `sin` hash loses its precision on Adreno at the arguments a 2558-pixel-wide surface gives, and
// its noise then forms lines.
const HDR_DITHER: &str = r#"
    uvec2 q = uvec2(gl_FragCoord.xy);
    uint h = q.x * 0x8da6b343u ^ q.y * 0xd8163841u;
    h ^= h >> 16;
    h *= 0x7feb352du;
    h ^= h >> 15;
    h *= 0x846ca68bu;
    h ^= h >> 16;
    float n = float(h & 0xffffu) / 65536.0 + float(h >> 16) / 65536.0 - 1.0;
    vec3 s = mix(c * 12.92, 1.055 * pow(c, vec3(1.0 / 2.4)) - 0.055, step(0.0031308, c));
    c = to_linear(clamp(s + n / 255.0, 0.0, 1.0));
"#;

/// The picture shader, for SDR or HDR movies.
fn fragment(hdr: bool) -> String {
    let (light, show, dither) = if hdr {
        (
            format!("{}\n{HDR_LIGHT}", crate::hdr::GLSL),
            HDR_SHOW,
            HDR_DITHER,
        )
    } else {
        (SDR_LIGHT.to_owned(), "", "")
    };
    FRAGMENT
        .replace("{light}", &light)
        .replace("{show}", show)
        .replace("{dither}", dither)
}

/// How an HDR movie's picture is drawn: its [`crate::hdr::Transfer`], the light of the
/// display's white, cd/m², and the tone-map's table, an `R16F` texture.
#[derive(Clone, Copy)]
pub struct Hdr {
    pub transfer: i32,
    pub white: f32,
    pub lut: glow::Texture,
}

/// The picture shader and where its uniforms are.
struct Picture {
    program: glow::Program,
    offset: Option<glow::UniformLocation>,
    scale: Option<glow::UniformLocation>,
    step: Option<glow::UniformLocation>,
    taps: Option<glow::UniformLocation>,
    reach: Option<glow::UniformLocation>,
    clamp: Option<glow::UniformLocation>,
    hold: Option<glow::UniformLocation>,
    transfer: Option<glow::UniformLocation>,
    white: Option<glow::UniformLocation>,
    lut: Option<glow::UniformLocation>,
}

impl Picture {
    /// # Safety
    /// The GLES context must be current.
    unsafe fn new(gl: &glow::Context, hdr: bool) -> Result<Self, String> {
        // SAFETY: forwarded from the caller.
        unsafe {
            let program = program(gl, VERTEX, &fragment(hdr))?;
            let at = |name: &str| gl.get_uniform_location(program, name);
            Ok(Self {
                offset: at("u_offset"),
                scale: at("u_scale"),
                step: at("u_step"),
                taps: at("u_taps"),
                reach: at("u_reach"),
                clamp: at("u_clamp"),
                hold: at("u_hold"),
                transfer: at("u_hdr"),
                white: at("u_white"),
                lut: at("u_lut"),
                program,
            })
        }
    }
}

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
    sdr: Picture,
    /// None where its shader would not build: HDR movies are then tone-mapped on the Mac.
    hdr: Option<Picture>,
    photo: glow::Program,
    vertex_array: glow::VertexArray,
    timers: Option<RefCell<Timers>>,
}

impl Renderer {
    pub fn new(gl: glow::Context) -> Result<Self, String> {
        // SAFETY: the GLES context is current.
        unsafe {
            let framebuffer = gl.create_framebuffer()?;
            let vertex_array = gl.create_vertex_array()?;
            let sdr = Picture::new(&gl, false)?;
            let hdr = Picture::new(&gl, true)
                .inspect_err(|e| log::warn!("no HDR pictures: {e}"))
                .ok();
            let photo = self::program(&gl, VERTEX, PHOTO)?;
            let timers = Timers::new(&gl).map(RefCell::new);
            Ok(Self {
                gl,
                framebuffer,
                sdr,
                hdr,
                photo,
                vertex_array,
                timers,
            })
        }
    }

    /// HDR movies' pictures can be drawn.
    pub fn draws_hdr(&self) -> bool {
        self.hdr.is_some()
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
        let p = &self.sdr;
        // SAFETY: live swapchain texture and video texture; the context is current.
        unsafe {
            self.bind_target(target);
            gl.viewport(0, 0, width as i32, height as i32);
            gl.use_program(Some(p.program));
            gl.bind_vertex_array(Some(self.vertex_array));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(GL_TEXTURE_EXTERNAL_OES, Some(video));
            gl.uniform_2_f32(p.offset.as_ref(), u + eye as f32 * w * 0.5, v);
            gl.uniform_2_f32(p.scale.as_ref(), w * 0.5, h);
            gl.uniform_2_f32(p.step.as_ref(), 0.0, 0.0);
            gl.uniform_2_i32(p.taps.as_ref(), 1, 1);
            gl.uniform_2_f32(p.reach.as_ref(), 0.0, 0.0);
            gl.uniform_4_f32(p.clamp.as_ref(), 0.0, 0.0, 1.0, 1.0);
            let [r, g, b] = PLACEHOLDER;
            gl.uniform_4_f32(p.hold.as_ref(), r, g, b, hold);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.flush();
        }
    }

    /// Draws the whole decoded picture `[u, v, width, height]` of `video`, `texels` across and
    /// down, into `target`, sampling only inside `within`, `[u0, v0, u1, v1]`; tone-mapped as
    /// `hdr` says, when it is an HDR movie's.
    pub fn picture(
        &self,
        target: u32,
        (width, height): (u32, u32),
        video: glow::Texture,
        (picture, within): ([f32; 4], [f32; 4]),
        texels: (u32, u32),
        hdr: Option<Hdr>,
    ) {
        let [u, v, w, h] = picture;
        let spread = crate::screen::spread(picture, texels, (width, height));
        let gl = &self.gl;
        let (p, hdr) = match (hdr, &self.hdr) {
            (Some(hdr), Some(p)) => (p, Some(hdr)),
            _ => (&self.sdr, None),
        };
        // SAFETY: live swapchain texture, video texture and table; the context is current.
        unsafe {
            self.bind_target(target);
            gl.viewport(0, 0, width as i32, height as i32);
            gl.use_program(Some(p.program));
            gl.bind_vertex_array(Some(self.vertex_array));
            if let Some(hdr) = hdr {
                gl.active_texture(glow::TEXTURE1);
                gl.bind_texture(glow::TEXTURE_2D, Some(hdr.lut));
                gl.uniform_1_i32(p.lut.as_ref(), 1);
                gl.uniform_1_i32(p.transfer.as_ref(), hdr.transfer);
                gl.uniform_1_f32(p.white.as_ref(), hdr.white);
            }
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(GL_TEXTURE_EXTERNAL_OES, Some(video));
            gl.uniform_2_f32(p.offset.as_ref(), u, v);
            gl.uniform_2_f32(p.scale.as_ref(), w, h);
            let ([step_u, step_v], [taps_u, taps_v]) = (spread.step, spread.taps);
            gl.uniform_2_f32(p.step.as_ref(), step_u, step_v);
            gl.uniform_2_i32(p.taps.as_ref(), taps_u as i32, taps_v as i32);
            gl.uniform_2_f32(p.reach.as_ref(), spread.reach[0], spread.reach[1]);
            let [u0, v0, u1, v1] = within;
            gl.uniform_4_f32(p.clamp.as_ref(), u0, v0, u1, v1);
            gl.uniform_4_f32(p.hold.as_ref(), 0.0, 0.0, 0.0, 0.0);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            if hdr.is_some() {
                gl.active_texture(glow::TEXTURE1);
                gl.bind_texture(glow::TEXTURE_2D, None);
                gl.active_texture(glow::TEXTURE0);
            }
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
