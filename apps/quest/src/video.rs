//! Binds a decoded `AImage` to a GL external texture through an EGLImage; no pixel copies.

use std::ffi::c_void;
use std::os::fd::{FromRawFd, OwnedFd};

use glow::HasContext;
use ndk::hardware_buffer::HardwareBufferDesc;
use ndk::media::image_reader::Image;

use crate::egl::Egl;
use crate::screen::{self, Rect};

/// A movie's picture, bound.
pub struct Bound {
    /// Where it lies in the texture, `[u, v, width, height]`.
    pub picture: [f32; 4],
    /// Where its taps are held, `[u0, v0, u1, v1]`.
    pub within: [f32; 4],
    /// In the buffer's texels.
    pub rect: Rect,
    pub image_crop: Option<Rect>,
    pub buffer: HardwareBufferDesc,
}

const GL_TEXTURE_EXTERNAL_OES: u32 = 0x8D65;
const EGL_NATIVE_BUFFER_ANDROID: u32 = 0x3140;
const EGL_IMAGE_PRESERVED_KHR: i32 = 0x30D2;
const EGL_NONE: i32 = 0x3038;
const EGL_TRUE: i32 = 1;
const EGL_SYNC_NATIVE_FENCE_ANDROID: u32 = 0x3144;
const EGL_NO_NATIVE_FENCE_FD_ANDROID: i32 = -1;

type GetNativeClientBuffer = unsafe extern "C" fn(*const c_void) -> *mut c_void;
type CreateImage =
    unsafe extern "C" fn(*mut c_void, *mut c_void, u32, *mut c_void, *const i32) -> *mut c_void;
type DestroyImage = unsafe extern "C" fn(*mut c_void, *mut c_void) -> u32;
type ImageTargetTexture = unsafe extern "C" fn(u32, *mut c_void);
type CreateSync = unsafe extern "C" fn(*mut c_void, u32, *const i32) -> *mut c_void;
type DestroySync = unsafe extern "C" fn(*mut c_void, *mut c_void) -> u32;
type DupNativeFence = unsafe extern "C" fn(*mut c_void, *mut c_void) -> i32;
type GlCall = unsafe extern "C" fn();

/// EGL_ANDROID_native_fence_sync: a fence on the GPU's work so far, as a file descriptor.
#[derive(Clone, Copy)]
struct Fences {
    create: CreateSync,
    destroy: DestroySync,
    dup: DupNativeFence,
}

pub struct VideoTexture {
    pub texture: glow::Texture,
    display: *mut c_void,
    get_buffer: GetNativeClientBuffer,
    create_image: CreateImage,
    destroy_image: DestroyImage,
    target_texture: ImageTargetTexture,
    fences: Option<Fences>,
    /// glFlush and glFinish, for letting go of an image where no `glow::Context` is at hand.
    flush: GlCall,
    finish: GlCall,
    /// The image being sampled; kept alive until the next one replaces it.
    current: Option<(Image, *mut c_void)>,
}

impl VideoTexture {
    pub fn new(egl: &Egl, gl: &glow::Context) -> Result<Self, String> {
        let load = |name: &str| {
            let f = egl.proc_address(name);
            if f.is_null() {
                Err(format!("missing {name}"))
            } else {
                Ok(f)
            }
        };
        let optional = |name: &str| Some(egl.proc_address(name)).filter(|f| !f.is_null());
        // SAFETY: each pointer comes from eglGetProcAddress for the named function's signature.
        let fences = unsafe {
            match (
                optional("eglCreateSyncKHR"),
                optional("eglDestroySyncKHR"),
                optional("eglDupNativeFenceFDANDROID"),
            ) {
                (Some(create), Some(destroy), Some(dup)) => Some(Fences {
                    create: std::mem::transmute::<*const c_void, CreateSync>(create),
                    destroy: std::mem::transmute::<*const c_void, DestroySync>(destroy),
                    dup: std::mem::transmute::<*const c_void, DupNativeFence>(dup),
                }),
                _ => {
                    log::warn!(
                        "no EGL_ANDROID_native_fence_sync: a picture is let go after a glFinish"
                    );
                    None
                }
            }
        };
        // SAFETY: each pointer comes from eglGetProcAddress for the named function's signature.
        unsafe {
            Ok(Self {
                texture: gl.create_texture()?,
                display: egl.display.as_ptr(),
                get_buffer: std::mem::transmute::<*const c_void, GetNativeClientBuffer>(load(
                    "eglGetNativeClientBufferANDROID",
                )?),
                create_image: std::mem::transmute::<*const c_void, CreateImage>(load(
                    "eglCreateImageKHR",
                )?),
                destroy_image: std::mem::transmute::<*const c_void, DestroyImage>(load(
                    "eglDestroyImageKHR",
                )?),
                target_texture: std::mem::transmute::<*const c_void, ImageTargetTexture>(load(
                    "glEGLImageTargetTexture2DOES",
                )?),
                fences,
                flush: std::mem::transmute::<*const c_void, GlCall>(load("glFlush")?),
                finish: std::mem::transmute::<*const c_void, GlCall>(load("glFinish")?),
                current: None,
            })
        }
    }

    /// Points the texture at `image`, releasing the previous one. Returns where the decoded
    /// picture lies in the texture.
    pub fn bind(&mut self, gl: &glow::Context, image: Image) -> Result<[f32; 4], String> {
        let picture = picture(&image);
        self.attach(gl, image)?;
        Ok(picture)
    }

    /// Points the texture at a movie's `image`, releasing the previous one: the picture is the
    /// part of the buffer [`screen::visible`] finds, given the decoder's `crop` and the stream's
    /// `size`.
    pub fn bind_movie(
        &mut self,
        gl: &glow::Context,
        image: Image,
        crop: Option<Rect>,
        size: (u32, u32),
    ) -> Result<Bound, String> {
        let buffer = image
            .hardware_buffer()
            .map_err(|e| format!("hardware buffer: {e:?}"))?
            .describe();
        let extent = (buffer.width as i32, buffer.height as i32);
        let image_crop = image.crop_rect().ok().map(|c| Rect {
            left: c.left,
            top: c.top,
            right: c.right,
            bottom: c.bottom,
        });
        let rect = screen::visible(extent, image_crop, crop, size);
        let (picture, within) = screen::sampled(rect, extent);
        self.attach(gl, image)?;
        Ok(Bound {
            picture,
            within,
            rect,
            image_crop,
            buffer,
        })
    }

    fn attach(&mut self, gl: &glow::Context, image: Image) -> Result<(), String> {
        let buffer = image
            .hardware_buffer()
            .map_err(|e| format!("hardware buffer: {e:?}"))?;
        let attributes = [EGL_IMAGE_PRESERVED_KHR, EGL_TRUE, EGL_NONE];
        // SAFETY: valid display and AHardwareBuffer; the EGLImage is destroyed below or in Drop.
        let egl_image = unsafe {
            let client = (self.get_buffer)(buffer.as_ptr() as *const c_void);
            (self.create_image)(
                self.display,
                std::ptr::null_mut(),
                EGL_NATIVE_BUFFER_ANDROID,
                client,
                attributes.as_ptr(),
            )
        };
        if egl_image.is_null() {
            return Err("eglCreateImageKHR failed".into());
        }
        // SAFETY: current GL context; the texture exists.
        unsafe {
            gl.bind_texture(GL_TEXTURE_EXTERNAL_OES, Some(self.texture));
            (self.target_texture)(GL_TEXTURE_EXTERNAL_OES, egl_image);
            gl.tex_parameter_i32(
                GL_TEXTURE_EXTERNAL_OES,
                glow::TEXTURE_MIN_FILTER,
                glow::LINEAR as i32,
            );
            gl.tex_parameter_i32(
                GL_TEXTURE_EXTERNAL_OES,
                glow::TEXTURE_MAG_FILTER,
                glow::LINEAR as i32,
            );
        }
        if let Some(old) = self.current.replace((image, egl_image)) {
            self.let_go(old);
        }
        Ok(())
    }

    /// Gives `image` back to its reader once the GPU has done with it. Without a release fence
    /// the reader hands it straight back to the decoder, which can write the next picture into it
    /// while draws already submitted still sample it.
    fn let_go(&self, (image, egl_image): (Image, *mut c_void)) {
        // SAFETY: created by this object on this display; EGL defers its destruction until the
        // GPU is done with it.
        unsafe { (self.destroy_image)(self.display, egl_image) };
        match self.release_fence() {
            Some(fence) => image.delete_async(fence),
            None => {
                // SAFETY: the context is current.
                unsafe { (self.finish)() };
                drop(image);
            }
        }
    }

    /// A fence that signals when the GPU work submitted so far is done.
    fn release_fence(&self) -> Option<OwnedFd> {
        let fences = self.fences?;
        let attributes = [EGL_NONE];
        // SAFETY: a valid display with the context current; the sync is destroyed below, and the
        // descriptor dup'd from it is ours.
        unsafe {
            let sync = (fences.create)(
                self.display,
                EGL_SYNC_NATIVE_FENCE_ANDROID,
                attributes.as_ptr(),
            );
            if sync.is_null() {
                return None;
            }
            // The fence has a descriptor only once it is flushed to the GPU.
            (self.flush)();
            let fd = (fences.dup)(self.display, sync);
            (fences.destroy)(self.display, sync);
            (fd != EGL_NO_NATIVE_FENCE_FD_ANDROID).then(|| OwnedFd::from_raw_fd(fd))
        }
    }
}

/// The decoded picture as `[u, v, width, height]` of the image's texture: MediaCodec's crop, when
/// it pads the picture out to whole coding blocks, or the whole image. An external texture spans
/// the whole buffer, crop or not.
fn picture(image: &Image) -> [f32; 4] {
    const WHOLE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
    let (Ok(w), Ok(h), Ok(crop)) = (image.width(), image.height(), image.crop_rect()) else {
        return WHOLE;
    };
    let inside = 0 <= crop.left && crop.left < crop.right && crop.right <= w;
    let within = 0 <= crop.top && crop.top < crop.bottom && crop.bottom <= h;
    if !(inside && within) {
        return WHOLE;
    }
    let (w, h) = (w as f32, h as f32);
    [
        crop.left as f32 / w,
        crop.top as f32 / h,
        (crop.right - crop.left) as f32 / w,
        (crop.bottom - crop.top) as f32 / h,
    ]
}

impl VideoTexture {
    /// Lets go of the image being sampled, so that its reader can go.
    /// The context must be current.
    pub fn release(&mut self) {
        if let Some(old) = self.current.take() {
            self.let_go(old);
        }
    }
}

impl Drop for VideoTexture {
    fn drop(&mut self) {
        self.release();
    }
}
