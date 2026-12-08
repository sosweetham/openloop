//! The screen photos and movies are shown on, and a movie's subtitles, as quad or cylinder layers
//! before the wearer (docs/ARCHITECTURE.md § Media). A photo is drawn into the screen's swapchain
//! once, and a movie's picture each time a new one is due; the compositor shows the last image
//! released. The picture's glow, its colour by thirds, follows it for the theatre to be lit by.

use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Instant;

use glam::Vec3;
use glow::HasContext;
use openloop_protocol::{
    ClientTime, MediaClock, MediaHealth, MediaStarted, MediaVideo, MediaVideoFormat, Pose,
    VideoInfo,
};
use openxr as xr;

use crate::caption_image::{self, IMAGE_PIXELS};
use crate::debug::{self, Switches};
use crate::gpu::Pass;
use crate::hall::{self, Lift};
use crate::hdr::{self, LUT_SIZE, Peak, Transfer};
use crate::media::{Media, Unit};
use crate::movie::Movie;
use crate::panel::Panel;
use crate::pictures::Picture;
use crate::render::{Hdr, Renderer, VERTEX, program};
use crate::screen::{self, CAPTION_PIXELS, Layout, Rect, View};
use crate::ui::Canvas;
use crate::video::{Bound, VideoTexture};

const GL_SRGB8_ALPHA8: u32 = 0x8C43;
const GL_RGBA16F: u32 = 0x881A;
const GL_R16F: u32 = 0x822D;
const GL_HALF_FLOAT: u32 = 0x140B;
/// How often a movie's health is reported to the Mac.
const HEALTH_EVERY_NS: i64 = 1_000_000_000;
/// The glow's texels: the picture's thirds, left to right.
const GLOW_TEXELS: i32 = 3;
/// The glow follows the picture over about this long, so that a cut does not flash the hall.
const GLOW_FOLLOW_S: f32 = 0.25;
/// The house lights go down over about this long once there is a picture to light the hall, and
/// come up again over as long while there is none.
const HOUSE_FOLLOW_S: f32 = 0.6;
/// How far the house lights stay up under a picture: enough that the seats and the room read in
/// a dark scene.
const HOUSE_DOWN: f32 = 0.12;

// Each texel of the glow is the mean of a grid over its third of the picture, in linear light.
// `{sampler}` and `{fetch}` take a movie's external texture or a photo's sRGB one.
const GLOW: &str = r#"#version 300 es
{extension}
precision highp float;
uniform {sampler} u_picture;
// The picture in the texture: its offset and its size, in texture coordinates.
uniform vec4 u_rect;
out vec4 color;
vec3 to_linear(vec3 c) {
    return mix(c / 12.92, pow((c + 0.055) / 1.055, vec3(2.4)), step(0.04045, c));
}
{hdr}
void main() {
    float third = floor(gl_FragCoord.x);
    vec3 sum = vec3(0.0);
    for (int i = 0; i < 6; i++) {
        for (int j = 0; j < 4; j++) {
            vec2 at = vec2((third + (float(i) + 0.5) / 6.0) / 3.0, (float(j) + 0.5) / 4.0);
            vec3 c = texture(u_picture, u_rect.xy + at * u_rect.zw).rgb;
            sum += {fetch};
        }
    }
    color = vec4(sum / 24.0, 1.0);
}
"#;

/// The screen's swapchain. A photo's is the photo's size with a full chain of mipmaps: the screen
/// often has fewer pixels on the display than a photo has texels, and from level 0 alone the
/// compositor's bilinear sampling would shimmer as the head moves. A movie's is drawn at the
/// display pixels the screen covers (`screen::footprint`), filtered by the app's tent, with no
/// mipmaps: a chain at that size only blends in a blurred level (docs/ARCHITECTURE.md § Media).
struct Surface {
    swapchain: xr::Swapchain<xr::OpenGlEs>,
    images: Vec<u32>,
    width: u32,
    height: u32,
    /// The levels each image has; the ones past 0 are made from it after each draw.
    levels: u32,
    /// An image has been released, so the layer has something to show.
    drawn: bool,
}

impl Surface {
    fn new(
        session: &xr::Session<xr::OpenGlEs>,
        format: u32,
        (width, height): (u32, u32),
        mips: bool,
    ) -> Result<Self, xr::sys::Result> {
        let create = |levels| {
            session.create_swapchain(&xr::SwapchainCreateInfo {
                create_flags: xr::SwapchainCreateFlags::EMPTY,
                usage_flags: xr::SwapchainUsageFlags::COLOR_ATTACHMENT
                    | xr::SwapchainUsageFlags::SAMPLED,
                format,
                sample_count: 1,
                width,
                height,
                face_count: 1,
                array_size: 1,
                mip_count: levels,
            })
        };
        let levels = if mips {
            screen::mip_levels(width, height)
        } else {
            1
        };
        let (swapchain, levels) = match create(levels) {
            Ok(swapchain) => (swapchain, levels),
            Err(e) if levels > 1 => {
                log::warn!("screen swapchain without mipmaps: {e}");
                (create(1)?, 1)
            }
            Err(e) => return Err(e),
        };
        let images = swapchain.enumerate_images()?;
        Ok(Self {
            swapchain,
            images,
            width,
            height,
            levels,
            drawn: false,
        })
    }

    /// `draw(target, width, height)` into the next image's level 0, and the levels below made
    /// from it.
    fn draw(
        &mut self,
        gl: &glow::Context,
        draw: impl FnOnce(u32, u32, u32),
    ) -> Result<(), xr::sys::Result> {
        let image = self.swapchain.acquire_image()?;
        self.swapchain.wait_image(xr::Duration::INFINITE)?;
        let target = self.images[image as usize];
        draw(target, self.width, self.height);
        if self.levels > 1 {
            // SAFETY: a live swapchain texture of `levels` levels; the context is current.
            unsafe {
                gl.bind_texture(
                    glow::TEXTURE_2D,
                    NonZeroU32::new(target).map(glow::NativeTexture),
                );
                gl.generate_mipmap(glow::TEXTURE_2D);
                gl.bind_texture(glow::TEXTURE_2D, None);
                gl.flush();
            }
        }
        self.swapchain.release_image()?;
        self.drawn = true;
        Ok(())
    }
}

/// What the screen shows.
#[derive(Clone, PartialEq)]
enum Showing {
    Nothing,
    Photo(Arc<Picture>),
    /// The movie of this session.
    Movie(u32),
}

impl Showing {
    /// What `media` asks the screen to show, passing over a photo that is `refused`.
    fn wanted(media: &Media, movie: Option<u32>, refused: Option<&Arc<Picture>>) -> Self {
        let photo = media.viewer().and_then(|v| v.picture.clone());
        if let Some(picture) = photo.filter(|p| refused.is_none_or(|r| !Arc::ptr_eq(r, p))) {
            return Self::Photo(picture);
        }
        match media.playback() {
            Some(playback) if playback.is_movie() && movie == Some(playback.session) => {
                Self::Movie(playback.session)
            }
            _ => Self::Nothing,
        }
    }

    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Photo(a), Self::Photo(b)) => Arc::ptr_eq(a, b),
            (a, b) => a == b,
        }
    }
}

/// The picture's colour by thirds, kept in a tiny texture that each new look blends into. It is
/// half-float, colour-renderable since GLES 3.2: at 8 bits a frame's few-percent step rounds
/// away, and the glow would stall short of where it heads, far short of black. A driver without
/// it gets 8 bits and that stall.
struct Glow {
    texture: glow::Texture,
    framebuffer: glow::Framebuffer,
    movie: glow::Program,
    movie_rect: Option<glow::UniformLocation>,
    /// An HDR movie's, with where its rectangle, transfer, white and table go; none where it
    /// would not build.
    hdr: Option<(glow::Program, [Option<glow::UniformLocation>; 4])>,
    photo: glow::Program,
    last: Option<Instant>,
    /// 0..1: how far the house lights are up.
    house: f32,
    /// The last frame [`Glow::follow`] was told of.
    frame_at: Option<Instant>,
}

impl Glow {
    fn new(gl: &glow::Context) -> Result<Self, String> {
        let source = |sampler: &str, extension: &str, fetch: &str, hdr: &str| {
            GLOW.replace("{sampler}", sampler)
                .replace("{extension}", extension)
                .replace("{fetch}", fetch)
                .replace("{hdr}", hdr)
        };
        let external = "#extension GL_OES_EGL_image_external_essl3 : require";
        // SAFETY: the GLES context is current.
        unsafe {
            let framebuffer = gl.create_framebuffer()?;
            let texture = match target(gl, framebuffer, GL_RGBA16F) {
                Ok(texture) => texture,
                Err(e) => {
                    log::warn!("glow at 8 bits: {e}");
                    target(gl, framebuffer, GL_SRGB8_ALPHA8)?
                }
            };
            let movie = program(
                gl,
                VERTEX,
                &source("samplerExternalOES", external, "to_linear(c)", ""),
            )?;
            let hdr = program(
                gl,
                VERTEX,
                &source("samplerExternalOES", external, "hdr_light(c)", hdr::GLSL),
            )
            .inspect_err(|e| log::warn!("no HDR glow: {e}"))
            .ok()
            .map(|p| {
                let at = |name: &str| gl.get_uniform_location(p, name);
                (p, [at("u_rect"), at("u_hdr"), at("u_white"), at("u_lut")])
            });
            let photo = program(gl, VERTEX, &source("sampler2D", "", "c", ""))?;
            let glow = Self {
                texture,
                framebuffer,
                movie_rect: gl.get_uniform_location(movie, "u_rect"),
                movie,
                hdr,
                photo,
                last: None,
                house: 1.0,
                frame_at: None,
            };
            let whole = gl.get_uniform_location(photo, "u_rect");
            gl.use_program(Some(photo));
            gl.uniform_4_f32(whole.as_ref(), 0.0, 0.0, 1.0, 1.0);
            glow.darken(gl);
            Ok(glow)
        }
    }

    /// Back to black, as before any picture.
    fn darken(&self, gl: &glow::Context) {
        // SAFETY: the framebuffer is complete; the context is current.
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
            gl.viewport(0, 0, GLOW_TEXELS, 1);
            gl.clear_color(0.0, 0.0, 0.0, 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
        }
    }

    /// Blends a look at `picture` in, by as much as the time since the last look calls for. The
    /// first look after none takes the picture's colour outright, never a stale one's. The house
    /// lights go down while there is a picture and come up while there is none.
    fn follow(&mut self, renderer: &Renderer, picture: Option<Look>) {
        let now = Instant::now();
        let dt = self
            .frame_at
            .replace(now)
            .map_or(0.0, |at| now.duration_since(at).as_secs_f32());
        let house = if picture.is_some() { HOUSE_DOWN } else { 1.0 };
        self.house += (house - self.house) * (1.0 - (-dt / HOUSE_FOLLOW_S).exp());
        let last = self.last.take();
        let Some(look) = picture else {
            return;
        };
        self.last = Some(now);
        let share = last.map_or(1.0, |at| {
            1.0 - (-now.duration_since(at).as_secs_f32() / GLOW_FOLLOW_S).exp()
        });
        let gl = &renderer.gl;
        // SAFETY: the textures in `look` are live; the context is current.
        renderer.timed(Pass::Glow, || unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
            gl.viewport(0, 0, GLOW_TEXELS, 1);
            gl.active_texture(glow::TEXTURE0);
            match look {
                Look::Movie(texture, [u, v, w, h], Some(light)) if self.hdr.is_some() => {
                    let Some((program, [rect, transfer, white, lut])) = &self.hdr else {
                        return;
                    };
                    gl.use_program(Some(*program));
                    gl.uniform_4_f32(rect.as_ref(), u, v, w, h);
                    gl.uniform_1_i32(transfer.as_ref(), light.transfer);
                    gl.uniform_1_f32(white.as_ref(), light.white);
                    gl.uniform_1_i32(lut.as_ref(), 1);
                    gl.active_texture(glow::TEXTURE1);
                    gl.bind_texture(glow::TEXTURE_2D, Some(light.lut));
                    gl.active_texture(glow::TEXTURE0);
                    gl.bind_texture(GL_TEXTURE_EXTERNAL_OES, Some(texture));
                }
                Look::Movie(texture, [u, v, w, h], _) => {
                    gl.use_program(Some(self.movie));
                    gl.uniform_4_f32(self.movie_rect.as_ref(), u, v, w, h);
                    gl.bind_texture(GL_TEXTURE_EXTERNAL_OES, Some(texture));
                }
                Look::Photo(texture) => {
                    gl.use_program(Some(self.photo));
                    gl.bind_texture(glow::TEXTURE_2D, Some(texture));
                }
            }
            gl.enable(glow::BLEND);
            gl.blend_color(0.0, 0.0, 0.0, share);
            gl.blend_func(glow::CONSTANT_ALPHA, glow::ONE_MINUS_CONSTANT_ALPHA);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.disable(glow::BLEND);
            match look {
                Look::Movie(_, _, Some(_)) => {
                    gl.bind_texture(GL_TEXTURE_EXTERNAL_OES, None);
                    gl.active_texture(glow::TEXTURE1);
                    gl.bind_texture(glow::TEXTURE_2D, None);
                    gl.active_texture(glow::TEXTURE0);
                }
                Look::Movie(..) => gl.bind_texture(GL_TEXTURE_EXTERNAL_OES, None),
                Look::Photo(_) => gl.bind_texture(glow::TEXTURE_2D, None),
            }
            gl.use_program(None);
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
        });
    }
}

/// A texture of `format` for the glow, attached to `framebuffer`.
///
/// # Safety
/// The GLES context is current.
unsafe fn target(
    gl: &glow::Context,
    framebuffer: glow::Framebuffer,
    format: u32,
) -> Result<glow::Texture, String> {
    // SAFETY: the caller's.
    unsafe {
        let texture = gl.create_texture()?;
        gl.bind_texture(glow::TEXTURE_2D, Some(texture));
        gl.tex_storage_2d(glow::TEXTURE_2D, 1, format, GLOW_TEXELS, 1);
        gl.bind_texture(glow::TEXTURE_2D, None);
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
        gl.framebuffer_texture_2d(
            glow::FRAMEBUFFER,
            glow::COLOR_ATTACHMENT0,
            glow::TEXTURE_2D,
            Some(texture),
            0,
        );
        let status = gl.check_framebuffer_status(glow::FRAMEBUFFER);
        gl.bind_framebuffer(glow::FRAMEBUFFER, None);
        if status == glow::FRAMEBUFFER_COMPLETE {
            Ok(texture)
        } else {
            gl.delete_texture(texture);
            Err(format!(
                "framebuffer incomplete at {format:#x}: {status:#x}"
            ))
        }
    }
}

/// What the glow looks at.
#[derive(Clone, Copy)]
enum Look {
    /// The video texture, the picture in it, `[u, v, width, height]`, and how to light it when
    /// it is HDR.
    Movie(glow::Texture, [f32; 4], Option<Hdr>),
    Photo(glow::Texture),
}

const GL_TEXTURE_EXTERNAL_OES: u32 = 0x8D65;

/// The screen's layer, flat or curved.
pub enum ScreenLayer<'a> {
    Quad(xr::CompositionLayerQuad<'a, xr::OpenGlEs>),
    Cylinder(xr::CompositionLayerCylinderKHR<'a, xr::OpenGlEs>),
}

impl<'a> ScreenLayer<'a> {
    pub fn base(&self) -> &xr::CompositionLayerBase<'a, xr::OpenGlEs> {
        match self {
            Self::Quad(quad) => quad,
            Self::Cylinder(cylinder) => cylinder,
        }
    }
}

/// What the theatre's seats are doing this frame, for the screen to keep clear of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seats {
    /// The theatre shows, or is coming in: the screen rises clear of its seats. Coming in from
    /// nothing, while the hall is still faint, the screen goes straight there.
    Up,
    /// The theatre is fading out: the screen stays where it stands, over the seats still drawn,
    /// until they have gone.
    Going,
    /// No seats are drawn, as with the stream, passthrough or a song's visualizer: the screen
    /// eases back to where it was placed.
    Gone,
}

pub struct Cinema {
    format: u32,
    surface: Option<Surface>,
    /// Surfaces replaced, each kept until a fence after the last work that drew it has
    /// signalled. xrDestroySwapchain: "All submitted graphics API commands that refer to
    /// swapchain must have completed execution"; a glFinish for that stalled the frame loop
    /// behind a whole 4K HDR picture pass at every change of rung.
    retired: Vec<(Surface, glow::Fence)>,
    showing: Showing,
    /// Where the wearer watches from; `None` until the screen is next placed before them.
    anchor: Option<Pose>,
    /// Of the picture on show, wide to high.
    aspect: f32,
    view: View,
    /// How far the screen has risen to stay clear of the theatre's seats.
    lift: Lift,
    /// The screen was placed, sized or curved: it goes straight to the lift it needs.
    relift: bool,
    /// As [`Cinema::follow_eyes`] was last told.
    seats: Seats,
    /// The runtime has cylinder layers (XR_KHR_composition_layer_cylinder).
    curves: bool,
    glow: Glow,
    photo: Option<glow::Texture>,
    /// The photo whose texture could not be made: it is not tried again, and the screen shows
    /// what it would without it.
    refused: Option<Arc<Picture>>,
    movie: Option<(u32, Movie)>,
    /// When the movie's `MediaStarted` came, and what of its start has been logged.
    movie_start: Option<(Instant, Started)>,
    video: VideoTexture,
    /// The movie's picture in [`Cinema::video`], `[u, v, width, height]`, and where its taps are
    /// held, `[u0, v0, u1, v1]`, once there is one.
    picture: Option<([f32; 4], [f32; 4])>,
    /// The movie's picture's size, in texels.
    texels: (u32, u32),
    /// The next decoder's pictures' size, taken on once its first picture is bound: until then
    /// the screen keeps the last decoder's last picture.
    next_texels: Option<(u32, u32)>,
    /// The movie's last clock, which a decoder made for its next segment starts from.
    last_clock: Option<MediaClock>,
    /// The display's period, nanoseconds, as the headset last said.
    period_ns: i64,
    tone: Tone,
    /// Units received since the last health report, their bytes, the newest one's segment and
    /// time, and when the last report was made.
    received: (u32, u64),
    newest: Option<(u32, i64)>,
    reported_at: Option<ClientTime>,
    caption: Panel,
    caption_canvas: Canvas,
    /// The subtitle drawn into the caption's swapchain; empty for none.
    caption_text: String,
    /// Picture subtitles' layer, and where on the picture it goes while one shows.
    image_caption: Panel,
    image_canvas: Canvas,
    /// The picture subtitle drawn, by session, segment and start.
    image_drawn: Option<(u32, u32, i64)>,
    image_uv: Option<[f32; 4]>,
    switches: Switches,
}

/// How an HDR movie's light is mapped to the display: the transfer, the peak it is mapped from,
/// and the table that does it, kept in a texture.
struct Tone {
    transfer: Transfer,
    static_peak: f32,
    peak: Peak,
    /// The peak and the white the texture's table was made for.
    made_for: Option<(f32, f32)>,
    table: Box<[f32; LUT_SIZE]>,
    halves: Box<[u16; LUT_SIZE]>,
    texture: Option<glow::Texture>,
}

impl Tone {
    fn new(gl: &glow::Context) -> Self {
        // SAFETY: the GLES context is current.
        let texture = unsafe { lut_texture(gl) }
            .inspect_err(|e| log::warn!("no tone-map table: {e}"))
            .ok();
        Self {
            transfer: Transfer::Sdr,
            static_peak: 1000.0,
            peak: Peak::new(1000.0),
            made_for: None,
            table: Box::new([0.0; LUT_SIZE]),
            halves: Box::new([0; LUT_SIZE]),
            texture,
        }
    }

    /// The movie's pictures are as `info` says; for `same_movie`, a new segment's of the movie
    /// playing, the scene's peak goes on from where it was rather than from the static peak, so
    /// a converted segment's first pictures, before their HDR10+ comes, are not darker.
    fn follow(&mut self, info: &VideoInfo, same_movie: bool) {
        let transfer = Transfer::of(&info.color);
        let static_peak = if transfer == Transfer::Hlg {
            hdr::HLG_PEAK
        } else {
            hdr::static_peak(info)
        };
        let keep = same_movie && transfer == self.transfer && static_peak == self.static_peak;
        self.transfer = transfer;
        self.static_peak = static_peak;
        if !keep {
            self.peak = Peak::new(static_peak);
        }
        log::info!(
            "movie light: {:?}, peak {} cd/m²{}",
            self.transfer,
            self.static_peak,
            if info.hdr10plus { ", HDR10+" } else { "" }
        );
    }

    /// How to draw a new picture whose HDR10+ peak is `scene`, with the display's white at
    /// `white` cd/m²; none for an SDR movie.
    fn next(&mut self, gl: &glow::Context, scene: Option<f32>, white: f32) -> Option<Hdr> {
        if self.transfer == Transfer::Sdr {
            return None;
        }
        let texture = self.texture?;
        let peak = self.peak.next(scene, white);
        let stale = self
            .made_for
            .is_none_or(|(p, w)| (p - peak).abs() > 1.0 || w != white);
        if stale {
            hdr::lut(peak, white, &mut self.table);
            for (half, value) in self.halves.iter_mut().zip(self.table.iter()) {
                *half = hdr::half(*value);
            }
            // SAFETY: the texture is LUT_SIZE texels of R16F; the context is current.
            unsafe {
                gl.bind_texture(glow::TEXTURE_2D, Some(texture));
                gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 2);
                gl.tex_sub_image_2d(
                    glow::TEXTURE_2D,
                    0,
                    0,
                    0,
                    LUT_SIZE as i32,
                    1,
                    glow::RED,
                    GL_HALF_FLOAT,
                    glow::PixelUnpackData::Slice(Some(bytemuck_halves(&self.halves))),
                );
                gl.bind_texture(glow::TEXTURE_2D, None);
            }
            self.made_for = Some((peak, white));
        }
        Some(Hdr {
            transfer: self.transfer as i32,
            white,
            lut: texture,
        })
    }

    /// How the last picture was drawn.
    fn last(&self) -> Option<Hdr> {
        let (_, white) = self.made_for?;
        (self.transfer != Transfer::Sdr).then_some(Hdr {
            transfer: self.transfer as i32,
            white,
            lut: self.texture?,
        })
    }
}

fn bytemuck_halves(halves: &[u16; LUT_SIZE]) -> &[u8] {
    // SAFETY: u16 has no padding, and u8's alignment is 1.
    unsafe { std::slice::from_raw_parts(halves.as_ptr().cast(), LUT_SIZE * 2) }
}

/// # Safety
/// The GLES context must be current.
unsafe fn lut_texture(gl: &glow::Context) -> Result<glow::Texture, String> {
    // SAFETY: the caller's.
    unsafe {
        let texture = gl.create_texture()?;
        gl.bind_texture(glow::TEXTURE_2D, Some(texture));
        gl.tex_storage_2d(glow::TEXTURE_2D, 1, GL_R16F, LUT_SIZE as i32, 1);
        for (name, value) in [
            (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
            (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
            (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
            (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
        ] {
            gl.tex_parameter_i32(glow::TEXTURE_2D, name, value as i32);
        }
        gl.bind_texture(glow::TEXTURE_2D, None);
        Ok(texture)
    }
}

/// What of a movie's start has been logged.
#[derive(Default)]
struct Started {
    received: bool,
    bound: bool,
}

impl Cinema {
    pub fn new(
        session: &xr::Session<xr::OpenGlEs>,
        renderer: &Renderer,
        video: VideoTexture,
        format: u32,
        curves: bool,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let (width, height) = CAPTION_PIXELS;
        Ok(Self {
            format,
            surface: None,
            retired: Vec::new(),
            showing: Showing::Nothing,
            anchor: None,
            aspect: 16.0 / 9.0,
            view: View::default(),
            lift: Lift::default(),
            relift: true,
            seats: Seats::Gone,
            curves,
            glow: Glow::new(&renderer.gl)?,
            photo: None,
            refused: None,
            movie: None,
            movie_start: None,
            video,
            picture: None,
            texels: (0, 0),
            next_texels: None,
            last_clock: None,
            period_ns: 0,
            tone: Tone::new(&renderer.gl),
            received: (0, 0),
            newest: None,
            reported_at: None,
            caption: Panel::new(session, &renderer.gl, format, CAPTION_PIXELS)?,
            caption_canvas: Canvas::new(width, height, 1.0),
            caption_text: String::new(),
            image_caption: Panel::new(session, &renderer.gl, format, IMAGE_PIXELS)?,
            image_canvas: Canvas::new(IMAGE_PIXELS.0, IMAGE_PIXELS.1, 1.0),
            image_drawn: None,
            image_uv: None,
            switches: Switches::default(),
        })
    }

    /// A playback started: a movie gets a decoder, and anything else ends the movie before it.
    pub fn started(&mut self, started: &MediaStarted) {
        self.end_movie();
        let Some(format) = &started.video else {
            return;
        };
        self.last_clock = None;
        if self.open_movie(started.session, format, &started.video_info, 0, false) {
            self.texels = (format.width, format.height);
        }
    }

    /// The playing movie's pictures change at a segment: a decoder for them replaces the last,
    /// whose last picture stays on the screen until the new one's first.
    pub fn video_changed(&mut self, video: &MediaVideo) {
        if self.movie.as_ref().is_none_or(|(s, _)| *s != video.session) {
            return;
        }
        // The picture goes before its reader does.
        self.video.release();
        self.picture = None;
        self.movie = None;
        let format = &video.format;
        if self.open_movie(video.session, format, &video.info, video.segment, true) {
            self.next_texels = Some((format.width, format.height));
        }
    }

    fn open_movie(
        &mut self,
        session: u32,
        format: &MediaVideoFormat,
        info: &VideoInfo,
        segment: u32,
        same_movie: bool,
    ) -> bool {
        let now = Instant::now();
        match Movie::new(format, info, segment, self.last_clock, now) {
            Ok(movie) => {
                log::info!(
                    "movie {}x{} {:?} from segment {segment}: {info:?}",
                    format.width,
                    format.height,
                    format.codec
                );
                self.movie = Some((session, movie));
                self.movie_start = Some((now, Started::default()));
                self.tone.follow(info, same_movie);
                true
            }
            Err(e) => {
                log::error!("movie decoder: {e}");
                false
            }
        }
    }

    pub fn submit(&mut self, unit: Unit) {
        if let Some((session, movie)) = &self.movie
            && *session == unit.session
        {
            self.received.0 += 1;
            self.received.1 += unit.data.len() as u64;
            if self.newest.is_none_or(|(segment, pts)| {
                unit.segment > segment || (unit.segment == segment && unit.pts_us > pts)
            }) {
                self.newest = Some((unit.segment, unit.pts_us));
            }
            if let Some((at, told)) = &mut self.movie_start
                && !std::mem::replace(&mut told.received, true)
            {
                log::info!(
                    "movie start: first unit received {} ms in",
                    at.elapsed().as_millis()
                );
            }
            movie.submit(unit);
        }
    }

    pub fn clocked(&mut self, clock: MediaClock) {
        if let Some((session, movie)) = &self.movie
            && *session == clock.session
        {
            movie.clock(clock);
            self.last_clock = Some(clock);
        }
    }

    /// The playing movie's health since the last report, once [`HEALTH_EVERY_NS`] has passed;
    /// `media_us` is where the movie is at `now`.
    pub fn health(&mut self, now: ClientTime, media_us: i64) -> Option<MediaHealth> {
        let (session, movie) = self.movie.as_ref()?;
        let since = *self.reported_at.get_or_insert(now);
        let interval_ns = now.0 - since.0;
        if interval_ns < HEALTH_EVERY_NS {
            return None;
        }
        self.reported_at = Some(now);
        let h = movie.health();
        let (received, bytes) = std::mem::take(&mut self.received);
        let (segment, newest) = self.newest.unwrap_or((0, media_us));
        Some(MediaHealth {
            session: *session,
            segment,
            at: now,
            interval_ns,
            received,
            fed: h.fed,
            decoded: h.decoded,
            shown: h.shown,
            passed: h.passed,
            late: h.late,
            late_out: h.late_out,
            starved: h.starved,
            waiting_max: h.waiting_max,
            ahead_max: h.ahead_max,
            buffered_ms: ((newest - media_us) / 1000).clamp(i32::MIN as i64, i32::MAX as i64)
                as i32,
            decode_ms_mean: h.decode_ms_mean,
            decode_ms_max: h.decode_ms_max,
            bytes,
            display_period_ms: self.period_ns as f32 / 1e6,
            frames_missed: 0,
            thermal_status: 0,
        })
    }

    /// Playback `session` is over, or every playback is when `None`.
    pub fn ended(&mut self, session: Option<u32>) {
        if session.is_none_or(|s| self.movie.as_ref().is_some_and(|(m, _)| *m == s)) {
            self.end_movie();
        }
    }

    fn end_movie(&mut self) {
        // The picture goes before its reader does.
        self.video.release();
        self.picture = None;
        self.movie = None;
        self.movie_start = None;
        self.next_texels = None;
        self.received = (0, 0);
        self.newest = None;
        self.reported_at = None;
    }

    /// See [`Movie::set_lead`]; the display's frames are `period_ns` apart.
    pub fn set_lead(&mut self, ns: i64, period_ns: i64) {
        self.period_ns = period_ns;
        if let Some((_, movie)) = &self.movie {
            movie.set_lead(ns);
        }
    }

    /// The screen goes before the wearer again the next time it shows.
    pub fn replace(&mut self) {
        self.anchor = None;
    }

    /// How large, how curved and in what the screen shows from now on.
    pub fn set_view(&mut self, view: View) {
        self.relift |= view != self.view;
        self.view = view;
    }

    /// Where the screen is, while it shows.
    pub fn layout(&self) -> Option<Layout> {
        let anchor = self.anchor.as_ref()?;
        self.surface.as_ref().filter(|s| s.drawn)?;
        let placed = Layout::new(anchor, self.view, self.aspect, self.curves);
        Some(placed.lifted(self.lift.now()))
    }

    /// Raises the screen, `dt` seconds on, as far as the theatre's `seats` ask from `eyes`, both
    /// in the tracking space and level ([`hall::level_eyes`]), or lowers it when they ask less;
    /// see [`Lift`]. While `hold` it only finishes a move it began.
    pub fn follow_eyes(&mut self, eyes: &[Vec3; 2], dt: f32, hold: bool, seats: Seats) {
        let came = seats == Seats::Up && self.seats == Seats::Gone;
        self.seats = seats;
        let Some(screen) = self.layout() else {
            return;
        };
        let most = hall::most_lift(&screen);
        match seats {
            Seats::Up => {
                let asked = hall::lift(&screen, eyes);
                if std::mem::take(&mut self.relift) || came {
                    self.lift.snap(asked, most);
                } else {
                    self.lift.follow(asked, most, dt, hold);
                }
            }
            Seats::Going => self.lift.follow(0.0, most, dt, true),
            Seats::Gone => {
                self.relift = false;
                self.lift.ease_to(0.0, most, dt);
            }
        }
    }

    /// The picture's colour by thirds, linear, in texels 0 to 2 of row 0.
    pub fn glow(&self) -> glow::Texture {
        self.glow.texture
    }

    /// 0..1: how far the theatre's house lights are up, as they are while there is no picture to
    /// light it. While a movie is paused its picture stays, and so does its light.
    pub fn house(&self) -> f32 {
        self.glow.house
    }

    /// Brings the screen up to date with `media` for a frame seen at `now`, placing it before
    /// `head` when it first shows; the glow follows the picture only while `lit`, as the theatre
    /// it lights shows.
    pub fn frame(
        &mut self,
        renderer: &Renderer,
        session: &xr::Session<xr::OpenGlEs>,
        media: &Media,
        head: Option<&Pose>,
        now: ClientTime,
        lit: bool,
    ) -> Result<(), xr::sys::Result> {
        // The photo before stays up while the next one comes, and the screen where it is.
        let next_photo = media
            .viewer()
            .is_some_and(|v| v.picture.is_none() && !v.missing);
        let wanted = if next_photo && matches!(self.showing, Showing::Photo(_)) {
            self.showing.clone()
        } else {
            let movie = self.movie.as_ref().map(|(s, _)| *s);
            Showing::wanted(media, movie, self.refused.as_ref())
        };
        self.switches.poll();
        self.retire(&renderer.gl);
        if let Some(e) = self.movie.as_mut().and_then(|(_, movie)| movie.failed()) {
            log::error!("movie decoder: {e}");
            self.movie = None;
            self.next_texels = None;
        }
        if !wanted.same(&self.showing) {
            self.show(renderer, session, &wanted, media)?;
        } else if matches!(self.showing, Showing::Movie(_))
            && let Some(surface) = &self.surface
            && (surface.width, surface.height) != self.movie_size()
        {
            // Resized or curved: drawn again at its new footprint.
            self.show(renderer, session, &wanted, media)?;
        }
        // Taken even while a photo covers the movie, or the picture is frozen, so that its
        // decoder never waits on the reader, and the movie's picture is there when the photo goes.
        let image = self.movie.as_ref().and_then(|(_, movie)| movie.latest());
        if let Some((_, movie)) = &self.movie
            && self.period_ns > 0
        {
            movie.took_for(now, self.period_ns);
        }
        let image = image.filter(|_| !debug::freeze());
        let image_ns = image.as_ref().and_then(|image| image.timestamp().ok());
        let crop = self.movie.as_ref().and_then(|(_, movie)| movie.crop());
        if image.is_some()
            && let Some(texels) = self.next_texels.take()
        {
            self.texels = texels;
        }
        let bound = image.map(|image| {
            self.video
                .bind_movie(&renderer.gl, image, crop, self.texels)
        });
        let fresh = match bound {
            Some(Ok(bound)) => {
                self.bound(&bound, crop);
                self.picture = Some((bound.picture, bound.within));
                let scene = self
                    .movie
                    .as_ref()
                    .and_then(|(_, m)| m.scene_peak(image_ns));
                let white = media.quality().white_nits();
                self.tone.next(&renderer.gl, scene, white);
                true
            }
            Some(Err(e)) => {
                log::warn!("movie picture: {e}");
                false
            }
            None => false,
        };
        if fresh && matches!(self.showing, Showing::Movie(_)) {
            self.draw_movie(renderer)?;
        }
        if self.showing == Showing::Nothing {
            self.anchor = None;
        } else if self.anchor.is_none() {
            self.anchor = head.map(screen::anchor);
            self.lift = Lift::default();
            self.relift = true;
        }
        let look = match (&self.showing, self.photo, self.picture) {
            _ if !lit => None,
            (Showing::Photo(_), Some(photo), _) => Some(Look::Photo(photo)),
            (Showing::Movie(_), _, Some((picture, _))) => {
                Some(Look::Movie(self.video.texture, picture, self.tone.last()))
            }
            _ => None,
        };
        self.glow.follow(renderer, look);
        let cue = match self.showing {
            Showing::Movie(_) => media.playback().and_then(|p| p.cue(now)).unwrap_or(""),
            _ => "",
        };
        if cue != self.caption_text {
            self.caption_text = cue.to_owned();
            if !cue.is_empty() {
                screen::draw_caption(&mut self.caption_canvas, cue);
                self.caption.upload(&renderer.gl, &self.caption_canvas);
                self.caption.draw(&renderer.gl, None)?;
            }
        }
        let image = match self.showing {
            Showing::Movie(_) => media.playback().and_then(|p| p.image_cue(now)),
            _ => None,
        };
        let drawn = image.map(|c| (c.session, c.segment, c.start_us));
        if drawn != self.image_drawn {
            self.image_drawn = drawn;
            self.image_uv = None;
            if let Some(cue) = image
                && let Some(painted) =
                    caption_image::paint(&mut self.image_canvas, cue, self.aspect)
            {
                self.image_caption.upload(&renderer.gl, &self.image_canvas);
                self.image_caption.draw(&renderer.gl, None)?;
                self.image_uv = Some(painted.uv);
            }
        }
        Ok(())
    }

    /// Destroys every replaced surface once the GPU work on it has completed; for the session's
    /// end, with the context current.
    pub fn retire_all(&mut self, gl: &glow::Context) {
        // SAFETY: the context is current.
        unsafe { gl.finish() };
        for (surface, fence) in self.retired.drain(..) {
            // SAFETY: the fence was made by `show` and not yet deleted; it is not used again.
            unsafe { gl.delete_sync(fence) };
            drop(surface);
        }
    }

    /// Destroys the replaced surfaces whose GPU work has completed.
    fn retire(&mut self, gl: &glow::Context) {
        self.retired.retain(|&(_, fence)| {
            // SAFETY: the fence was made by `show` and not yet deleted; the context is current.
            let status = unsafe { gl.client_wait_sync(fence, 0, 0) };
            if status == glow::WAIT_FAILED {
                // SAFETY: the context is current.
                unsafe { gl.finish() };
            }
            let done = status != glow::TIMEOUT_EXPIRED;
            if done {
                // SAFETY: as above; it is not used again.
                unsafe { gl.delete_sync(fence) };
            }
            !done
        });
    }

    fn show(
        &mut self,
        renderer: &Renderer,
        session: &xr::Session<xr::OpenGlEs>,
        wanted: &Showing,
        media: &Media,
    ) -> Result<(), xr::sys::Result> {
        let gl = &renderer.gl;
        if let Some(old) = self.surface.take() {
            // SAFETY: the context is current.
            match unsafe { gl.fence_sync(glow::SYNC_GPU_COMMANDS_COMPLETE, 0) } {
                Ok(fence) => self.retired.push((old, fence)),
                Err(e) => {
                    log::warn!("no fence for a replaced surface ({e}): it goes after a glFinish");
                    // SAFETY: the context is current.
                    unsafe { gl.finish() };
                    drop(old);
                }
            }
        }
        if let Some(texture) = self.photo.take() {
            // SAFETY: made by `show` below; the context is current.
            unsafe { gl.delete_texture(texture) };
        }
        self.showing = wanted.clone();
        match wanted {
            Showing::Nothing => {}
            Showing::Photo(picture) => {
                // SAFETY: the context is current; the upload is the texture's size.
                let texture = match unsafe { upload(gl, picture) } {
                    Ok(texture) => texture,
                    Err(e) => {
                        log::error!("photo texture: {e}");
                        self.refused = Some(picture.clone());
                        self.showing = Showing::Nothing;
                        return Ok(());
                    }
                };
                // Kept from here, so that it goes with the next change of what shows.
                self.photo = Some(texture);
                let size = (picture.width as u32, picture.height as u32);
                let mut surface = Surface::new(session, self.format, size, true)?;
                surface.draw(gl, |target, width, height| {
                    renderer.photo(target, width, height, texture)
                })?;
                self.aspect = picture.aspect();
                self.surface = Some(surface);
            }
            Showing::Movie(_) => {
                let Some(video) = media.playback().and_then(|p| p.video.as_ref()) else {
                    return Ok(());
                };
                self.texels = (video.width, video.height);
                let size = self.movie_size();
                let surface = Surface::new(session, self.format, size, debug::mips())?;
                log::info!(
                    "movie surface {}x{}, {} levels",
                    surface.width,
                    surface.height,
                    surface.levels
                );
                self.surface = Some(surface);
                self.aspect = video.width as f32 / video.height.max(1) as f32;
                self.draw_movie(renderer)?;
            }
        }
        Ok(())
    }

    /// The movie's surface, as large as the screen covers on the display.
    fn movie_size(&self) -> (u32, u32) {
        let (width, height) = self.texels;
        screen::footprint(width, height, self.view, self.curves)
    }

    /// Logs the first picture of a movie bound, and how it lies in its buffer.
    fn bound(&mut self, bound: &Bound, crop: Option<Rect>) {
        let Some((at, told)) = &mut self.movie_start else {
            return;
        };
        if std::mem::replace(&mut told.bound, true) {
            return;
        }
        let b = &bound.buffer;
        log::info!(
            "movie start: first picture bound {} ms in; buffer {}x{} stride {} {:?} {:?}, image \
             crop {:?}, decoder crop {crop:?}, stream {:?}: picture {:?}",
            at.elapsed().as_millis(),
            b.width,
            b.height,
            b.stride,
            b.format,
            b.usage,
            bound.image_crop,
            self.texels,
            bound.rect
        );
    }

    /// The movie's picture onto the screen, or black until the first is due.
    fn draw_movie(&mut self, renderer: &Renderer) -> Result<(), xr::sys::Result> {
        let Some(surface) = self.surface.as_mut() else {
            return Ok(());
        };
        let (texture, picture, texels) = (self.video.texture, self.picture, self.texels);
        let hdr = self.tone.last();
        renderer.timed(Pass::Picture, || {
            surface.draw(&renderer.gl, |target, width, height| match picture {
                Some(picture) => {
                    renderer.picture(target, (width, height), texture, picture, texels, hdr)
                }
                None => renderer.clear(target, width, height, [0.0; 3]),
            })
        })
    }

    /// The screen's layer, when it has a picture and a place.
    pub fn screen<'a>(&'a self, space: &'a xr::Space) -> Option<ScreenLayer<'a>> {
        let surface = self.surface.as_ref().filter(|s| s.drawn)?;
        let layout = self.layout()?;
        let sub_image = xr::SwapchainSubImage::new()
            .swapchain(&surface.swapchain)
            .image_rect(xr::Rect2Di {
                offset: xr::Offset2Di { x: 0, y: 0 },
                extent: xr::Extent2Di {
                    width: surface.width as i32,
                    height: surface.height as i32,
                },
            });
        let pose = posef(&layout.pose());
        Some(match (layout.radius_m, layout.central_angle()) {
            (Some(radius), Some(angle)) => ScreenLayer::Cylinder(
                xr::CompositionLayerCylinderKHR::new()
                    .space(space)
                    .eye_visibility(xr::EyeVisibility::BOTH)
                    .sub_image(sub_image)
                    .pose(pose)
                    .radius(radius)
                    .central_angle(angle)
                    .aspect_ratio(layout.aspect()),
            ),
            _ => {
                let (width, height) = layout.size_m;
                ScreenLayer::Quad(
                    xr::CompositionLayerQuad::new()
                        .space(space)
                        .eye_visibility(xr::EyeVisibility::BOTH)
                        .sub_image(sub_image)
                        .pose(pose)
                        .size(xr::Extent2Df { width, height }),
                )
            }
        })
    }

    /// The subtitles' layer, while there is a subtitle: on the screen's surface, along its
    /// bottom.
    pub fn caption<'a>(&'a self, space: &'a xr::Space) -> Option<ScreenLayer<'a>> {
        if self.caption_text.is_empty() {
            return None;
        }
        let caption = self.layout()?.caption();
        let pose = posef(&caption.pose());
        Some(match (caption.radius_m, caption.central_angle()) {
            (Some(radius), Some(angle)) => ScreenLayer::Cylinder(self.caption.cylinder(
                space,
                pose,
                radius,
                angle,
                caption.aspect(),
            )),
            _ => ScreenLayer::Quad(self.caption.quad(space, pose, caption.size_m)),
        })
    }
}

impl Cinema {
    /// The picture subtitles' layer, while one shows: over its place on the movie's picture.
    pub fn image_caption<'a>(&'a self, space: &'a xr::Space) -> Option<ScreenLayer<'a>> {
        let part = self.layout()?.part(self.image_uv?);
        let pose = posef(&part.pose());
        Some(match (part.radius_m, part.central_angle()) {
            (Some(radius), Some(angle)) => ScreenLayer::Cylinder(self.image_caption.cylinder(
                space,
                pose,
                radius,
                angle,
                part.aspect(),
            )),
            _ => ScreenLayer::Quad(self.image_caption.quad(space, pose, part.size_m)),
        })
    }
}

/// # Safety
/// The GLES context must be current.
unsafe fn upload(gl: &glow::Context, picture: &Picture) -> Result<glow::Texture, String> {
    let (width, height) = (picture.width as i32, picture.height as i32);
    // SAFETY: forwarded from the caller; `rgba` holds `width * height` pixels.
    unsafe {
        let texture = gl.create_texture()?;
        gl.bind_texture(glow::TEXTURE_2D, Some(texture));
        gl.tex_storage_2d(glow::TEXTURE_2D, 1, GL_SRGB8_ALPHA8, width, height);
        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
        gl.tex_sub_image_2d(
            glow::TEXTURE_2D,
            0,
            0,
            0,
            width,
            height,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            glow::PixelUnpackData::Slice(Some(&picture.rgba)),
        );
        for (name, value) in [
            (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
            (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
            (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
            (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
        ] {
            gl.tex_parameter_i32(glow::TEXTURE_2D, name, value as i32);
        }
        gl.bind_texture(glow::TEXTURE_2D, None);
        Ok(texture)
    }
}

fn posef(p: &Pose) -> xr::Posef {
    let ([x, y, z], [qx, qy, qz, qw]) = (p.position, p.orientation);
    xr::Posef {
        orientation: xr::Quaternionf {
            x: qx,
            y: qy,
            z: qz,
            w: qw,
        },
        position: xr::Vector3f { x, y, z },
    }
}
