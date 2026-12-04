//! The screen photos and movies are shown on, and a movie's subtitles, as quad layers before the
//! wearer (docs/ARCHITECTURE.md § Media). A photo is drawn into the screen's swapchain once, and
//! a movie's picture each time a new one is due; the compositor shows the last image released.

use std::sync::Arc;

use glow::HasContext;
use openloop_protocol::{ClientTime, MediaClock, MediaStarted, Pose};
use openxr as xr;

use crate::media::{Media, Unit};
use crate::movie::Movie;
use crate::panel::Panel;
use crate::pictures::Picture;
use crate::render::Renderer;
use crate::screen::{self, CAPTION_PIXELS};
use crate::ui::Canvas;
use crate::video::VideoTexture;

const GL_SRGB8_ALPHA8: u32 = 0x8C43;

/// The screen's swapchain, the size of what it shows.
struct Surface {
    swapchain: xr::Swapchain<xr::OpenGlEs>,
    images: Vec<u32>,
    width: u32,
    height: u32,
    /// An image has been released, so the layer has something to show.
    drawn: bool,
}

impl Surface {
    fn new(
        session: &xr::Session<xr::OpenGlEs>,
        format: u32,
        (width, height): (u32, u32),
    ) -> Result<Self, xr::sys::Result> {
        let swapchain = session.create_swapchain(&xr::SwapchainCreateInfo {
            create_flags: xr::SwapchainCreateFlags::EMPTY,
            usage_flags: xr::SwapchainUsageFlags::COLOR_ATTACHMENT,
            format,
            sample_count: 1,
            width,
            height,
            face_count: 1,
            array_size: 1,
            mip_count: 1,
        })?;
        let images = swapchain.enumerate_images()?;
        Ok(Self {
            swapchain,
            images,
            width,
            height,
            drawn: false,
        })
    }

    /// `draw(target, width, height)` into the next image.
    fn draw(&mut self, draw: impl FnOnce(u32, u32, u32)) -> Result<(), xr::sys::Result> {
        let image = self.swapchain.acquire_image()?;
        self.swapchain.wait_image(xr::Duration::INFINITE)?;
        draw(self.images[image as usize], self.width, self.height);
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

pub struct Cinema {
    format: u32,
    surface: Option<Surface>,
    showing: Showing,
    /// Where the screen stands; `None` until it is next placed before the wearer.
    pose: Option<Pose>,
    size_m: (f32, f32),
    photo: Option<glow::Texture>,
    /// The photo whose texture could not be made: it is not tried again, and the screen shows
    /// what it would without it.
    refused: Option<Arc<Picture>>,
    movie: Option<(u32, Movie)>,
    video: VideoTexture,
    /// The movie's picture in [`Cinema::video`], `[u, v, width, height]`, once there is one.
    picture: Option<[f32; 4]>,
    caption: Panel,
    caption_canvas: Canvas,
    /// The subtitle drawn into the caption's swapchain; empty for none.
    caption_text: String,
}

impl Cinema {
    pub fn new(
        session: &xr::Session<xr::OpenGlEs>,
        renderer: &Renderer,
        video: VideoTexture,
        format: u32,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let (width, height) = CAPTION_PIXELS;
        Ok(Self {
            format,
            surface: None,
            showing: Showing::Nothing,
            pose: None,
            size_m: screen::MAX_SIZE_M,
            photo: None,
            refused: None,
            movie: None,
            video,
            picture: None,
            caption: Panel::new(session, &renderer.gl, format, CAPTION_PIXELS)?,
            caption_canvas: Canvas::new(width, height, 1.0),
            caption_text: String::new(),
        })
    }

    /// A playback started: a movie gets a decoder, and anything else ends the movie before it.
    pub fn started(&mut self, started: &MediaStarted) {
        self.end_movie();
        let Some(format) = &started.video else {
            return;
        };
        match Movie::new(format) {
            Ok(movie) => {
                log::info!(
                    "movie {}x{} {:?}",
                    format.width,
                    format.height,
                    format.codec
                );
                self.movie = Some((started.session, movie));
            }
            Err(e) => log::error!("movie decoder: {e}"),
        }
    }

    pub fn submit(&self, unit: Unit) {
        if let Some((session, movie)) = &self.movie
            && *session == unit.session
        {
            movie.submit(unit);
        }
    }

    pub fn clocked(&self, clock: MediaClock) {
        if let Some((session, movie)) = &self.movie
            && *session == clock.session
        {
            movie.clock(clock);
        }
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
    }

    /// See [`Movie::set_lead`].
    pub fn set_lead(&self, ns: i64) {
        if let Some((_, movie)) = &self.movie {
            movie.set_lead(ns);
        }
    }

    /// The screen goes before the wearer again the next time it shows.
    pub fn replace(&mut self) {
        self.pose = None;
    }

    /// Brings the screen up to date with `media` for a frame seen at `now`, placing it before
    /// `head` when it first shows.
    pub fn frame(
        &mut self,
        renderer: &Renderer,
        session: &xr::Session<xr::OpenGlEs>,
        media: &Media,
        head: Option<&Pose>,
        now: ClientTime,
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
        if !wanted.same(&self.showing) {
            self.show(renderer, session, &wanted, media)?;
        }
        // Taken even while a photo covers the movie, so that its decoder never waits on the
        // reader, and the movie's picture is there when the photo goes.
        let image = self.movie.as_ref().and_then(|(_, movie)| movie.latest());
        let fresh = match image.map(|image| self.video.bind(&renderer.gl, image)) {
            Some(Ok(picture)) => {
                self.picture = Some(picture);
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
            self.pose = None;
        } else if self.pose.is_none() {
            self.pose = head.map(screen::place);
        }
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
        Ok(())
    }

    fn show(
        &mut self,
        renderer: &Renderer,
        session: &xr::Session<xr::OpenGlEs>,
        wanted: &Showing,
        media: &Media,
    ) -> Result<(), xr::sys::Result> {
        let gl = &renderer.gl;
        // xrDestroySwapchain: "All submitted graphics API commands that refer to swapchain must
        // have completed execution."
        // SAFETY: the context is current.
        unsafe { gl.finish() };
        self.surface = None;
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
                let mut surface = Surface::new(session, self.format, size)?;
                surface
                    .draw(|target, width, height| renderer.photo(target, width, height, texture))?;
                self.size_m = screen::size_m(picture.aspect());
                self.surface = Some(surface);
            }
            Showing::Movie(_) => {
                let Some(video) = media.playback().and_then(|p| p.video.as_ref()) else {
                    return Ok(());
                };
                let size = screen::texels(video.width, video.height);
                self.surface = Some(Surface::new(session, self.format, size)?);
                self.size_m = screen::size_m(video.width as f32 / video.height.max(1) as f32);
                self.draw_movie(renderer)?;
            }
        }
        Ok(())
    }

    /// The movie's picture onto the screen, or black until the first is due.
    fn draw_movie(&mut self, renderer: &Renderer) -> Result<(), xr::sys::Result> {
        let Some(surface) = self.surface.as_mut() else {
            return Ok(());
        };
        let (texture, picture) = (self.video.texture, self.picture);
        surface.draw(|target, width, height| match picture {
            Some(picture) => renderer.picture(target, width, height, texture, picture),
            None => renderer.clear(target, width, height, [0.0; 3]),
        })
    }

    /// The screen's layer, when it has a picture and a place.
    pub fn screen<'a>(
        &'a self,
        space: &'a xr::Space,
    ) -> Option<xr::CompositionLayerQuad<'a, xr::OpenGlEs>> {
        let surface = self.surface.as_ref().filter(|s| s.drawn)?;
        let pose = self.pose.as_ref()?;
        let (width, height) = self.size_m;
        Some(
            xr::CompositionLayerQuad::new()
                .space(space)
                .eye_visibility(xr::EyeVisibility::BOTH)
                .sub_image(
                    xr::SwapchainSubImage::new()
                        .swapchain(&surface.swapchain)
                        .image_rect(xr::Rect2Di {
                            offset: xr::Offset2Di { x: 0, y: 0 },
                            extent: xr::Extent2Di {
                                width: surface.width as i32,
                                height: surface.height as i32,
                            },
                        }),
                )
                .pose(posef(pose))
                .size(xr::Extent2Df { width, height }),
        )
    }

    /// The subtitles' layer, while there is a subtitle.
    pub fn caption<'a>(
        &'a self,
        space: &'a xr::Space,
    ) -> Option<xr::CompositionLayerQuad<'a, xr::OpenGlEs>> {
        if self.caption_text.is_empty() {
            return None;
        }
        let (pose, size) = screen::caption(self.pose.as_ref()?, self.size_m);
        Some(self.caption.quad(space, posef(&pose), size))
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
