//! The headset side of OpenXR: session lifecycle, tracking and input upload, and presenting
//! each decoded frame with the pose it was rendered for so the compositor reprojects it.

use std::collections::HashMap;
use std::error::Error;
use std::sync::Arc;
use std::time::Instant;

use glam::{Quat, Vec3};
use glow::HasContext;
use openloop_protocol::{
    ClientTime, ControllerState, DeviceProfile, Fov, Haptics, Message, PROTOCOL_VERSION, Pose,
    Tracking, Velocity, View, button, hdr,
};
use openxr as xr;

use crate::audio::{Audio, Granted};
use crate::choices::{self, Choices};
use crate::cinema::{Cinema, ScreenLayer, Seats};
use crate::debug;
use crate::decoder::Decoder;
use crate::device;
use crate::egl::Egl;
use crate::gpu::Pass;
use crate::hall;
use crate::hold;
use crate::media::{Assembler, Media, Playback, QualitySettings, VISUALIZERS};
use crate::menu::{self, Command, Menu, Shape, Status};
use crate::net::{Event, Net, now_ns};
use crate::panel::Panel;
use crate::passthrough::{self, Passthrough};
use crate::pictures::{self, Colour};
use crate::pointer;
use crate::refresh;
use crate::render::Renderer;
use crate::route::Foreground;
use crate::scope::{Scope, Spectrum, WINDOW};
use crate::screen::{Layout, View as ScreenView};
use crate::stats::{AudioTotals, Counters};
use crate::theatre::Theatre;
use crate::ui::Canvas;
use crate::video::VideoTexture;
use crate::visualizer::{Scene, Visualizer};

const VIEW_TYPE: xr::ViewConfigurationType = xr::ViewConfigurationType::PRIMARY_STEREO;
const GL_SRGB8_ALPHA8: u32 = 0x8C43;
const TOUCH: &str = "/interaction_profiles/oculus/touch_controller";
const PREFERRED_REFRESH: f32 = refresh::PREFERRED;
/// A visualizer comes and goes over this long.
const FADE_S: f32 = 1.2;
/// The visualizers' clock wraps around, so that it keeps its precision.
const SCENE_TIME_S: f32 = 3600.0;
/// In the app's own storage: the wearer's choice of screen, as `screen::View::text` writes it.
const SCREEN_FILE: &str = "screen";

struct Eye {
    swapchain: xr::Swapchain<xr::OpenGlEs>,
    images: Vec<u32>,
    width: u32,
    height: u32,
}

/// What the headset's compositor may do to a layer's texture beyond its bilinear sampling
/// (XR_FB_composition_layer_settings; Meta's "Composition Layer Filtering").
#[derive(Clone, Copy)]
struct Filters {
    offered: bool,
    /// XR_META_automatic_layer_filter: the compositor filters only where the layer's density
    /// against the display's calls for it, and stops under GPU load.
    automatic: bool,
    /// The menu's switch.
    sharpen: bool,
}

impl Filters {
    fn settings(
        self,
        flags: xr::sys::CompositionLayerSettingsFlagsFB,
    ) -> Option<xr::sys::CompositionLayerSettingsFB> {
        let auto = xr::sys::CompositionLayerSettingsFlagsFB::AUTO_LAYER_FILTER;
        self.offered.then(|| xr::sys::CompositionLayerSettingsFB {
            ty: xr::sys::CompositionLayerSettingsFB::TYPE,
            next: std::ptr::null(),
            layer_flags: if self.automatic { flags | auto } else { flags },
        })
    }

    /// The stream is magnified towards the lens centre, so it is sharpened (Meta Quest Super
    /// Resolution). Meta allows sharpening and supersampling together only with automatic
    /// filtering, and supports only sharpening on projection layers.
    fn video(self) -> Option<xr::sys::CompositionLayerSettingsFB> {
        self.settings(xr::sys::CompositionLayerSettingsFlagsFB::QUALITY_SHARPENING)
            .filter(|_| self.sharpen)
    }

    /// The screen: a movie's surface is already drawn at the display's pixels, so only sharpened
    /// while the menu's switch is on, unless `debug.openloop.screen_filter` asks for more; never
    /// automatic by default, as that comes and goes with the GPU's load and the picture's look
    /// with it.
    fn screen(self) -> Option<xr::sys::CompositionLayerSettingsFB> {
        use crate::debug::ScreenFilter;
        let ss = xr::sys::CompositionLayerSettingsFlagsFB::QUALITY_SUPER_SAMPLING;
        let sharpening = xr::sys::CompositionLayerSettingsFlagsFB::QUALITY_SHARPENING;
        match crate::debug::screen_filter() {
            ScreenFilter::None => Self {
                automatic: false,
                ..self
            }
            .settings(sharpening)
            .filter(|_| self.sharpen),
            ScreenFilter::SuperSampling => Self {
                automatic: false,
                ..self
            }
            .settings(ss),
            ScreenFilter::Automatic => self.settings(ss),
        }
    }

    /// The menu has more texels per degree than the display, so it is supersampled.
    fn menu(self) -> Option<xr::sys::CompositionLayerSettingsFB> {
        self.settings(xr::sys::CompositionLayerSettingsFlagsFB::QUALITY_SUPER_SAMPLING)
    }
}

/// `settings` chained to a layer's `next`. The layer must reach `xrEndFrame` while `settings`
/// lives.
fn chain<T>(settings: Option<&xr::sys::CompositionLayerSettingsFB>, next: &mut *const T) {
    if let Some(settings) = settings {
        *next = (settings as *const xr::sys::CompositionLayerSettingsFB).cast();
    }
}

/// A swapchain per eye at `size`.
fn eye_swapchains(
    session: &xr::Session<xr::OpenGlEs>,
    format: u32,
    (width, height): (u32, u32),
) -> Result<Vec<Eye>, xr::sys::Result> {
    (0..2)
        .map(|_| {
            let swapchain = session.create_swapchain(&xr::SwapchainCreateInfo {
                create_flags: xr::SwapchainCreateFlags::EMPTY,
                usage_flags: xr::SwapchainUsageFlags::COLOR_ATTACHMENT
                    | xr::SwapchainUsageFlags::SAMPLED,
                format,
                sample_count: 1,
                width,
                height,
                face_count: 1,
                array_size: 1,
                mip_count: 1,
            })?;
            let images = swapchain.enumerate_images()?;
            Ok(Eye {
                swapchain,
                images,
                width,
                height,
            })
        })
        .collect()
}

/// The theatre's own swapchain for one eye at `size`, foveated by `foveation` where the runtime
/// can (XR_FB_foveation): the eyes' swapchains carry the stream, which is never foveated.
fn theatre_swapchain(
    session: &xr::Session<xr::OpenGlEs>,
    format: u32,
    (width, height): (u32, u32),
    foveation: Option<&xr::FoveationProfileFB>,
) -> Result<Eye, xr::sys::Result> {
    use xr::sys::Handle as _;
    // XR_FB_foveation: on OpenGL ES the foveation is the driver's scaled bins
    // (QCOM_texture_foveated), asked for when the swapchain is made.
    let scaled_bins = xr::sys::SwapchainCreateInfoFoveationFB {
        ty: xr::sys::SwapchainCreateInfoFoveationFB::TYPE,
        next: std::ptr::null_mut(),
        flags: xr::sys::SwapchainCreateFoveationFlagsFB::SCALED_BIN,
    };
    let create = |next: *const std::ffi::c_void| {
        let info = xr::sys::SwapchainCreateInfo {
            ty: xr::sys::SwapchainCreateInfo::TYPE,
            next,
            create_flags: xr::SwapchainCreateFlags::EMPTY,
            usage_flags: xr::SwapchainUsageFlags::COLOR_ATTACHMENT
                | xr::SwapchainUsageFlags::SAMPLED,
            format: i64::from(format),
            sample_count: 1,
            width,
            height,
            face_count: 1,
            array_size: 1,
            mip_count: 1,
        };
        let mut handle = xr::sys::Swapchain::NULL;
        // SAFETY: `info` and the structure `next` points at, if any, live across the call.
        let result = unsafe {
            (session.instance().fp().create_swapchain)(session.as_raw(), &info, &mut handle)
        };
        if result.into_raw() < 0 {
            return Err(result);
        }
        // SAFETY: a swapchain just made by this session, owned from here on.
        Ok(unsafe { xr::Swapchain::from_raw(session.clone(), handle) })
    };
    let foveated = foveation.and_then(|profile| {
        let swapchain = create((&raw const scaled_bins).cast())
            .inspect_err(|e| log::warn!("theatre swapchain with foveation: {e}"))
            .ok()?;
        let update = session.instance().exts().fb_swapchain_update_state?;
        let state = xr::sys::SwapchainStateFoveationFB {
            ty: xr::sys::SwapchainStateFoveationFB::TYPE,
            next: std::ptr::null_mut(),
            flags: xr::sys::SwapchainStateFoveationFlagsFB::EMPTY,
            profile: profile.as_raw(),
        };
        // SAFETY: a live swapchain, and a foveation state that lives across the call.
        let result =
            unsafe { (update.update_swapchain)(swapchain.as_raw(), (&raw const state).cast()) };
        if result.into_raw() < 0 {
            log::warn!("theatre swapchain foveation: {result}");
        }
        Some(swapchain)
    });
    let swapchain = match foveated {
        Some(swapchain) => swapchain,
        None => create(std::ptr::null())?,
    };
    let images = swapchain.enumerate_images()?;
    Ok(Eye {
        swapchain,
        images,
        width,
        height,
    })
}

struct Input {
    set: xr::ActionSet,
    hands: [xr::Path; 2],
    grip_spaces: [xr::Space; 2],
    aim_spaces: [xr::Space; 2],
    grip: xr::Action<xr::Posef>,
    trigger: xr::Action<f32>,
    squeeze: xr::Action<f32>,
    thumbstick: xr::Action<xr::Vector2f>,
    /// `(action, protocol bit, counts as a touch rather than a press)`.
    flags: Vec<(xr::Action<bool>, u32, bool)>,
    haptic: xr::Action<xr::Haptic>,
}

pub struct Headset {
    renderer: Renderer,
    video: VideoTexture,
    /// The decoded picture in the video texture, `[u, v, width, height]`.
    picture: [f32; 4],
    eyes: Vec<Eye>,
    format: u32,
    /// The largest eye swapchain the runtime takes.
    max_eye: (u32, u32),
    /// The eye size the runtime recommends.
    recommended_eye: (u32, u32),
    /// The theatre's own swapchains, made when it first shows.
    theatre_eyes: Option<Vec<Eye>>,
    /// The theatre's swapchains could not be made: it draws into the eyes'.
    theatre_eyes_refused: bool,
    /// How the theatre's swapchains are foveated, where the runtime and driver can.
    foveation: Option<xr::FoveationProfileFB>,
    filters: Filters,
    input: Input,
    menu: Menu,
    menu_open: bool,
    /// The room from the headset cameras, shown instead of the stream while it exists.
    passthrough: Option<Passthrough>,
    panel: Panel,
    /// The pointer's beam, painted once into its own layer's swapchain.
    beam: Panel,
    beam_drawn: bool,
    status: Status,
    view_space: xr::Space,
    /// The tracking space every pose on the wire is in: floor at y = 0.
    space: xr::Space,
    frame_stream: xr::FrameStream<xr::OpenGlEs>,
    frame_waiter: xr::FrameWaiter,
    session: xr::Session<xr::OpenGlEs>,
    instance: xr::Instance,
    events: xr::EventDataBuffer,
    running: bool,
    net: Net,
    foreground: Arc<Foreground>,
    _audio: Audio,
    decoder: Option<Decoder>,
    /// Render views and display time (client clock) of frames sent but not yet shown, by frame
    /// index.
    pending: HashMap<u64, ([View; 2], i64)>,
    /// Render views of the frame in the video texture.
    shown: Option<[View; 2]>,
    /// When that frame arrived; the app on the Mac is stalled while no newer one does.
    shown_at: Option<Instant>,
    /// The stall has been logged.
    holding: bool,
    stats: Arc<Counters>,
    /// The previous display frame's predicted display time, client clock.
    last_display_ns: Option<i64>,
    /// The head at the last tracking sample.
    head: Option<Pose>,
    media: Media,
    assembler: Assembler,
    cinema: Cinema,
    visualizer: Visualizer,
    /// What the headset plays, for the visualizers to listen to.
    scope: Arc<Scope>,
    spectrum: Spectrum,
    samples: Box<[f32; WINDOW]>,
    granted: Arc<Granted>,
    /// How far the visualizer has faded in, 0..1.
    fade: f32,
    /// The scene and colours last shown, kept while it fades out.
    scene: (i32, [Colour; 3]),
    theatre: Theatre,
    /// How far the theatre has faded in, 0..1.
    theatre_fade: f32,
    /// The screen the theatre was last drawn around, kept while it fades out.
    hall: Option<Layout>,
    underlay: hall::Underlay,
    /// The frame under way follows one that was displayed late.
    missed: bool,
    /// Display frames missed since the last movie health report.
    frames_missed: u32,
    /// Writes the wearer's choice of screen to the app's storage, off the render thread.
    keeper: Option<std::sync::mpsc::Sender<String>>,
    /// The same for what the wearer chose for media, by file.
    media_keepers: Option<[(&'static str, std::sync::mpsc::Sender<String>); 2]>,
    /// The refreshes the display offers, none where it cannot be asked for one; and the one
    /// last asked for.
    refresh_rates: Vec<f32>,
    refresh: f32,
    started: Instant,
    last_frame: Option<Instant>,
    // Declared last so it is dropped after the session that uses it.
    _egl: Egl,
}

fn pose(p: xr::Posef) -> Pose {
    let (o, v) = (p.orientation, p.position);
    Pose {
        position: [v.x, v.y, v.z],
        orientation: [o.x, o.y, o.z, o.w],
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

fn fov(f: xr::Fovf) -> Fov {
    Fov {
        left: f.angle_left,
        right: f.angle_right,
        up: f.angle_up,
        down: f.angle_down,
    }
}

fn fovf(f: &Fov) -> xr::Fovf {
    xr::Fovf {
        angle_left: f.left,
        angle_right: f.right,
        angle_up: f.up,
        angle_down: f.down,
    }
}

fn velocity(v: &xr::SpaceVelocity) -> Velocity {
    let (l, a) = (v.linear_velocity, v.angular_velocity);
    Velocity {
        linear: [l.x, l.y, l.z],
        angular: [a.x, a.y, a.z],
    }
}

impl Drop for Headset {
    /// xrDestroySwapchain: "All submitted graphics API commands that refer to swapchain must
    /// have completed execution". The fields go after this, the context still current.
    fn drop(&mut self) {
        self.cinema.retire_all(&self.renderer.gl);
    }
}

impl Headset {
    /// `activity` is the Activity's JNI object. `ndk_context` holds the Application instead,
    /// and Meta's runtime only binds a session to an activity's window, and ends the shell's
    /// launch transition, when it is given the Activity.
    /// `data` is the app's own storage.
    pub fn new(
        activity: *mut std::ffi::c_void,
        data: Option<std::path::PathBuf>,
    ) -> Result<Self, Box<dyn Error>> {
        let context = ndk_context::android_context();
        // SAFETY: android-activity publishes the process JavaVM and keeps a global reference to
        // the Activity alive while the app runs.
        let platform = unsafe { xr::AndroidPlatformInfo::new(context.vm(), activity) };
        // SAFETY: the APK ships the Khronos loader built from the pinned SDK.
        let entry = unsafe { xr::Entry::load(&platform) }?;
        let available = entry.enumerate_extensions()?;

        let mut extensions = xr::ExtensionSet::default();
        extensions.khr_android_create_instance = true;
        extensions.khr_opengl_es_enable = true;
        extensions.fb_display_refresh_rate = available.fb_display_refresh_rate;
        extensions.khr_convert_timespec_time = available.khr_convert_timespec_time;
        extensions.khr_composition_layer_cylinder = available.khr_composition_layer_cylinder;
        extensions.fb_passthrough = available.fb_passthrough;
        extensions.fb_composition_layer_settings = available.fb_composition_layer_settings;
        extensions.meta_automatic_layer_filter =
            available.fb_composition_layer_settings && available.meta_automatic_layer_filter;
        let foveation = available.fb_foveation
            && available.fb_foveation_configuration
            && available.fb_swapchain_update_state;
        extensions.fb_foveation = foveation;
        extensions.fb_foveation_configuration = foveation;
        extensions.fb_swapchain_update_state = foveation;
        // OpenXR 1.1 makes LOCAL_FLOOR core; older runtimes get 1.0. The patch must be the
        // headers' own: Meta's runtime treats a low patch as a legacy app and switches on
        // compatibility behaviour, which disables STAGE among other things.
        let patch = xr::CURRENT_API_VERSION.patch();
        let app = |minor| xr::ApplicationInfo {
            application_name: "OpenLoop",
            application_version: 1,
            engine_name: "OpenLoop",
            engine_version: 1,
            api_version: xr::Version::new(1, minor, patch),
        };
        let instance = entry
            .create_instance(&app(1), &extensions, &[], &platform)
            .or_else(|_| entry.create_instance(&app(0), &extensions, &[], &platform))?;
        let system = instance.system(xr::FormFactor::HEAD_MOUNTED_DISPLAY)?;
        let system_name = instance.system_properties(system)?.system_name;
        log::info!("OpenXR system: {system_name}");

        // xrCreateSession requires the requirements call first (XR_KHR_opengl_es_enable).
        instance.graphics_requirements::<xr::OpenGlEs>(system)?;
        let egl = Egl::new()?;
        // SAFETY: the EGL handles live in `egl` for longer than the session.
        let (session, frame_waiter, frame_stream) = unsafe {
            instance.create_session::<xr::OpenGlEs>(
                system,
                &xr::opengles::SessionCreateInfo::Android {
                    display: egl.display.as_ptr(),
                    config: egl.config.as_ptr(),
                    context: egl.context.as_ptr(),
                },
            )
        }?;

        // STAGE needs a boundary and cannot be located without one; LOCAL_FLOOR always can.
        let available_spaces = session.enumerate_reference_spaces()?;
        let space_type = [
            xr::ReferenceSpaceType::LOCAL_FLOOR,
            xr::ReferenceSpaceType::LOCAL,
        ]
        .into_iter()
        .find(|t| available_spaces.contains(t))
        .unwrap_or(xr::ReferenceSpaceType::LOCAL);
        let space = session.create_reference_space(space_type, xr::Posef::IDENTITY)?;
        let view_space =
            session.create_reference_space(xr::ReferenceSpaceType::VIEW, xr::Posef::IDENTITY)?;
        let formats = session.enumerate_swapchain_formats()?;
        let format = if formats.contains(&GL_SRGB8_ALPHA8) {
            GL_SRGB8_ALPHA8
        } else {
            formats[0]
        };
        let config_views = instance.enumerate_view_configuration_views(system, VIEW_TYPE)?;
        let view = config_views[0];
        let max_eye = (view.max_image_rect_width, view.max_image_rect_height);
        let recommended_eye = (
            view.recommended_image_rect_width,
            view.recommended_image_rect_height,
        );
        let eyes = eye_swapchains(
            &session,
            format,
            (
                view.recommended_image_rect_width,
                view.recommended_image_rect_height,
            ),
        )?;
        let filters = Filters {
            offered: instance.exts().fb_composition_layer_settings.is_some(),
            automatic: instance.exts().meta_automatic_layer_filter.is_some(),
            sharpen: true,
        };
        log::info!(
            "layer filtering {}, automatic {}; eye swapchains up to {}x{}",
            filters.offered,
            filters.automatic,
            max_eye.0,
            max_eye.1
        );

        let (refresh_rates, refresh_rate) = if instance.exts().fb_display_refresh_rate.is_some() {
            let rates = session.enumerate_display_refresh_rates()?;
            if rates.contains(&PREFERRED_REFRESH) {
                session.request_display_refresh_rate(PREFERRED_REFRESH)?;
            }
            (rates, PREFERRED_REFRESH)
        } else {
            (vec![PREFERRED_REFRESH], PREFERRED_REFRESH)
        };
        let offered_rates = if instance.exts().fb_display_refresh_rate.is_some() {
            refresh_rates.clone()
        } else {
            Vec::new()
        };

        let input = Input::new(&instance, &session)?;
        let gl = egl.gl();
        // SAFETY: the context is current. 10 bits of mediump precision is fp16.
        let mediump =
            unsafe { gl.get_shader_precision_format(glow::FRAGMENT_SHADER, glow::MEDIUM_FLOAT) };
        log::info!(
            "fragment mediump precision: {:?} bits",
            mediump.map(|p| p.precision)
        );
        let video = VideoTexture::new(&egl, &gl)?;
        let screen_video = VideoTexture::new(&egl, &gl)?;
        let renderer = Renderer::new(gl)?;
        let visualizer = Visualizer::new(&renderer.gl)?;
        let theatre = Theatre::new(&renderer.gl, |name| egl.proc_address(name))?;
        let foveation = (instance.exts().fb_foveation.is_some()
            && renderer
                .gl
                .supported_extensions()
                .contains("GL_QCOM_texture_foveated"))
        .then(|| {
            session.create_foveation_profile(Some(xr::FoveationLevelProfile {
                level: xr::sys::FoveationLevelFB::MEDIUM,
                vertical_offset: 0.0,
                dynamic: xr::sys::FoveationDynamicFB::DISABLED,
            }))
        })
        .and_then(|profile| {
            profile
                .inspect_err(|e| log::warn!("foveation profile: {e}"))
                .ok()
        });
        log::info!("theatre foveated: {}", foveation.is_some());
        let curves = instance.exts().khr_composition_layer_cylinder.is_some();
        let mut cinema = Cinema::new(&session, &renderer, screen_video, format, curves)?;
        let screen_file = data.as_ref().map(|dir| dir.join(SCREEN_FILE));
        let screen_view = screen_file
            .as_ref()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .map_or_else(ScreenView::default, |text| ScreenView::parse(&text));
        cinema.set_view(screen_view);
        let keeper = screen_file.map(|path| keeper(path, "screen"));
        let mut media = Media::default();
        media.languages = crate::device::languages();
        log::info!("languages: {:?}", media.languages);
        let kept = |name: &str| {
            data.as_ref()
                .and_then(|dir| std::fs::read_to_string(dir.join(name)).ok())
                .unwrap_or_default()
        };
        media.restore(
            Choices::parse(&kept(choices::CHOICES_FILE)),
            QualitySettings::parse(&kept(choices::QUALITY_FILE)),
        );
        let media_keepers = data.as_ref().map(|dir| {
            [choices::CHOICES_FILE, choices::QUALITY_FILE]
                .map(|name| (name, self::keeper(dir.join(name), name)))
        });
        let panel = Panel::new(&session, &renderer.gl, format, menu::PIXELS)?;
        let beam = Panel::new(&session, &renderer.gl, format, pointer::BEAM_TEXELS)?;
        let (beam_width, beam_height) = pointer::BEAM_TEXELS;
        let mut picture = Canvas::with_font(beam_width, beam_height, 1.0, None);
        pointer::paint_beam(&mut picture.pixels, pointer::BEAM_TEXELS);
        beam.upload(&renderer.gl, &picture);
        let shape = if curves { Shape::Curved } else { Shape::Flat };
        log::info!("menu panel: {shape:?}");
        let (packets, playout) = openloop_playout::new(openloop_playout::Config::default());
        let playing = playout.clone();
        let scope = Arc::new(Scope::default());
        let audio = Audio::start(playout, scope.clone());
        let granted = audio.granted();
        let underruns = audio.underruns();
        let audio_totals = Box::new(move || {
            let s = playing.stats().snapshot();
            AudioTotals {
                packets: s.packets,
                late: s.late,
                lost: s.lost,
                dropouts: s.dropouts,
                underruns: underruns.load(std::sync::atomic::Ordering::Relaxed),
                buffered_ns: s.buffered_ns,
            }
        });
        let stats = Arc::new(Counters::default());
        let foreground = Arc::new(Foreground::default());
        let (audio_sample_rate, audio_channels) = audio.granted().get();
        let profile = DeviceProfile {
            name: system_name,
            eye_width: config_views[0].recommended_image_rect_width,
            eye_height: config_views[0].recommended_image_rect_height,
            refresh_rates,
            refresh_rate,
            interaction_profile: TOUCH.into(),
            supports_hevc: true,
            audio_sample_rate,
            audio_channels,
            video_decoders: device::video_decoders(),
            hdr: hdr_offered(&renderer),
        };
        Ok(Self {
            renderer,
            video,
            picture: [0.0, 0.0, 1.0, 1.0],
            eyes,
            format,
            max_eye,
            recommended_eye,
            theatre_eyes: None,
            theatre_eyes_refused: false,
            foveation,
            filters,
            input,
            menu: Menu::new(shape),
            menu_open: false,
            panel,
            beam,
            beam_drawn: false,
            status: Status {
                connected: false,
                video: None,
                passthrough: false,
                sharpening: filters.offered.then_some(filters.sharpen),
                route: None,
                unpaired: false,
                screen: false,
                visualizer: 0,
                view: screen_view,
                curves,
                host: None,
            },
            passthrough: None,
            view_space,
            space,
            frame_stream,
            frame_waiter,
            session,
            instance,
            events: xr::EventDataBuffer::new(),
            running: false,
            net: Net::start(
                profile,
                packets,
                audio.granted(),
                foreground.clone(),
                stats.clone(),
                audio_totals,
                data,
            ),
            foreground,
            _audio: audio,
            decoder: None,
            pending: HashMap::new(),
            shown: None,
            shown_at: None,
            holding: false,
            stats,
            last_display_ns: None,
            head: None,
            media,
            media_keepers,
            assembler: Assembler::default(),
            cinema,
            visualizer,
            scope,
            spectrum: Spectrum::default(),
            samples: Box::new([0.0; WINDOW]),
            granted,
            fade: 0.0,
            scene: (0, pictures::DEFAULT_PALETTE),
            theatre,
            theatre_fade: 0.0,
            hall: None,
            underlay: hall::Underlay::default(),
            missed: false,
            frames_missed: 0,
            keeper,
            refresh_rates: offered_rates,
            refresh: refresh_rate,
            started: Instant::now(),
            last_frame: None,
            _egl: egl,
        })
    }

    pub fn is_running(&self) -> bool {
        self.running
    }

    /// Handles pending OpenXR events; `false` once the session is over.
    pub fn poll(&mut self) -> Result<bool, xr::sys::Result> {
        while let Some(event) = self.instance.poll_event(&mut self.events)? {
            match event {
                xr::Event::SessionStateChanged(e) => {
                    log::info!("session state {:?}", e.state());
                    self.foreground
                        .focus(e.state() == xr::SessionState::FOCUSED);
                    match e.state() {
                        xr::SessionState::READY => {
                            self.foreground.ready();
                            self.session.begin(VIEW_TYPE)?;
                            self.running = true;
                        }
                        xr::SessionState::STOPPING => {
                            self.session.end()?;
                            self.running = false;
                        }
                        xr::SessionState::EXITING | xr::SessionState::LOSS_PENDING => {
                            return Ok(false);
                        }
                        _ => {}
                    }
                }
                xr::Event::ReferenceSpaceChangePending(e)
                    if matches!(
                        e.reference_space_type(),
                        xr::ReferenceSpaceType::LOCAL | xr::ReferenceSpaceType::LOCAL_FLOOR
                    ) =>
                {
                    log::info!("system recenter");
                    self.net.send(&Message::Recenter);
                    self.cinema.replace();
                }
                xr::Event::InstanceLossPending(_) => return Ok(false),
                _ => {}
            }
        }
        Ok(true)
    }

    /// The display's refresh as the playing movie and the wearer's settings ask.
    fn match_refresh(&mut self) {
        if self.refresh_rates.is_empty() {
            return;
        }
        let movie = self
            .media
            .playback()
            .filter(|p| p.is_movie() && self.media.quality().match_rate)
            .and_then(|p| refresh::for_movie(p.video_info.frame_rate, &self.refresh_rates));
        let wanted = movie.unwrap_or(PREFERRED_REFRESH);
        if wanted == self.refresh {
            return;
        }
        match self.session.request_display_refresh_rate(wanted) {
            Ok(()) => log::info!("display refresh {} Hz, from {} Hz", wanted, self.refresh),
            Err(e) => log::warn!("display refresh {wanted} Hz: {e}"),
        }
        self.refresh = wanted;
    }

    fn pump_network(&mut self) {
        self.match_refresh();
        while let Ok(event) = self.net.events.try_recv() {
            match event {
                Event::Connected(route) => {
                    log::info!("streaming link up over {route}");
                    self.status.connected = true;
                    self.status.route = Some(route);
                    self.status.unpaired = false;
                    // What was asked before the link is lost; the Files page asks again.
                    self.media.reset();
                }
                Event::Unpaired => self.status.unpaired = true,
                Event::Disconnected => {
                    log::info!("streaming link down");
                    self.status.connected = false;
                    self.status.route = None;
                    self.status.host = None;
                    self.end_video();
                    self.media.reset();
                    self.assembler = Assembler::default();
                    self.cinema.ended(None);
                }
                Event::Picture(answer) => {
                    let pictures::Answer {
                        request,
                        picture,
                        note,
                    } = answer;
                    self.media.pictured(request, picture, note, Instant::now());
                }
                Event::Message(Message::Host { system }) => {
                    log::info!("the computer runs {system:?}");
                    self.status.host = Some(system);
                }
                Event::Message(Message::MediaListing(listing)) => self.media.listed(listing),
                Event::Message(Message::MediaStarted(started)) => {
                    log::info!(
                        "media session {} started: {}",
                        started.session,
                        if started.video.is_some() {
                            "movie"
                        } else {
                            "song"
                        }
                    );
                    self.cinema.started(&started);
                    self.media.started(started, Instant::now());
                }
                Event::Message(Message::MediaVideo(video)) => {
                    log::info!(
                        "media session {} pictures from segment {}: {}x{} {:?}",
                        video.session,
                        video.segment,
                        video.format.width,
                        video.format.height,
                        video.info.rung
                    );
                    if self.media.video_changed(&video) {
                        self.cinema.video_changed(&video);
                    }
                }
                Event::Message(Message::MediaFrame(frame)) => {
                    if let Some(unit) = self.assembler.piece(frame) {
                        self.cinema.submit(unit);
                    }
                }
                Event::Message(Message::MediaClock(clock)) => {
                    if self.media.clocked(clock) {
                        self.cinema.clocked(clock);
                    }
                }
                Event::Message(Message::MediaCue(cue)) => {
                    self.media.cued(cue, ClientTime(now_ns()));
                }
                Event::Message(Message::MediaImageCue(cue)) => {
                    self.media.image_cued(cue, ClientTime(now_ns()));
                }
                Event::Message(Message::MediaTracks(tracks)) => {
                    log::info!(
                        "media session {}: {} sounds, {} subtitles; playing {:?}",
                        tracks.session,
                        tracks.audio.len(),
                        tracks.subtitles.len(),
                        tracks.chosen
                    );
                    self.media.tracked(tracks);
                }
                Event::Message(Message::MediaEnded { session, note }) => {
                    log::info!("media session {session} ended");
                    if self.media.ended(session, note) {
                        self.cinema.ended(Some(session));
                    }
                }
                Event::Message(Message::StreamEnded) => {
                    log::info!("video stream ended");
                    self.end_video();
                }
                Event::Message(Message::ServerHello(hello))
                    if hello.version != PROTOCOL_VERSION =>
                {
                    log::error!(
                        "the Mac speaks protocol {}, this client {PROTOCOL_VERSION}",
                        hello.version
                    );
                }
                Event::Message(Message::ServerHello(hello)) => {
                    log::info!("video {}x{}", hello.video_width, hello.video_height);
                    self.status.video = Some((hello.video_width, hello.video_height));
                    self.pending.clear();
                    self.decoder = Decoder::new(
                        hello.video_width,
                        hello.video_height,
                        true,
                        self.stats.clone(),
                    )
                    .map_err(|e| log::error!("decoder: {e}"))
                    .ok();
                    self.resize_eyes((hello.video_width / 2, hello.video_height));
                }
                Event::Message(Message::VideoFrame(frame)) => {
                    if let Some(decoder) = &self.decoder {
                        self.pending
                            .insert(frame.frame_index, (frame.views, frame.display_time_ns));
                        self.pending.retain(|&i, _| i + 240 > frame.frame_index);
                        decoder.submit(frame.frame_index, frame.keyframe, frame.data);
                    }
                }
                Event::Message(Message::Haptics(h)) => self.input.haptics(&self.session, &h),
                Event::Library(library) => self.menu.set_library(library),
                Event::Message(_) => {}
            }
        }
        if let Some(decoder) = &self.decoder
            && decoder
                .needs_keyframe
                .swap(false, std::sync::atomic::Ordering::AcqRel)
        {
            self.net.send(&Message::KeyframeRequest);
        }
    }

    /// Eye swapchains the size of the stream's eyes, so the blit maps each decoded texel to one
    /// pixel and the compositor resamples the picture once, onto the display.
    fn resize_eyes(&mut self, (width, height): (u32, u32)) {
        let size = (
            width.clamp(1, self.max_eye.0),
            height.clamp(1, self.max_eye.1),
        );
        if self.eyes.iter().all(|e| (e.width, e.height) == size) {
            return;
        }
        // xrDestroySwapchain: "All submitted graphics API commands that refer to swapchain must
        // have completed execution", and the old ones go when they are replaced.
        // SAFETY: the context is current.
        unsafe { self.renderer.gl.finish() };
        match eye_swapchains(&self.session, self.format, size) {
            Ok(eyes) => {
                log::info!("eye swapchains {}x{}", size.0, size.1);
                self.eyes = eyes;
            }
            Err(e) => log::error!("eye swapchains {}x{}: {e}", size.0, size.1),
        }
    }

    /// Back to waiting for a stream: the placeholder replaces the last frame.
    fn end_video(&mut self) {
        self.status.video = None;
        self.decoder = None;
        self.pending.clear();
        self.shown = None;
        self.shown_at = None;
        self.holding = false;
    }

    /// Binds the newest decoded picture, if there is a new one; the display time it was
    /// rendered for.
    fn latest_video(&mut self) -> Option<i64> {
        let (image, index) = self.decoder.as_ref().and_then(Decoder::latest)?;
        let (views, display_ns) = self.pending.remove(&index)?;
        match self.video.bind(&self.renderer.gl, image) {
            Ok(picture) => {
                self.picture = picture;
                self.shown = Some(views);
                let now = Instant::now();
                if let Some(at) = self.shown_at.replace(now)
                    && std::mem::take(&mut self.holding)
                {
                    log::info!(
                        "video again after {:.2} s",
                        now.duration_since(at).as_secs_f32()
                    );
                }
                Some(display_ns)
            }
            Err(e) => {
                log::warn!("video frame: {e}");
                None
            }
        }
    }

    pub fn frame(&mut self) -> Result<(), Box<dyn Error>> {
        self.pump_network();
        let state = self.frame_waiter.wait()?;
        self.frame_stream.begin()?;
        let time = state.predicted_display_time;
        let display_ns = self.to_monotonic(time);
        let period_ns = state.predicted_display_period.as_nanos();
        let last_display_ns = self.last_display_ns.replace(display_ns);
        self.missed = hall::missed_frame(display_ns, last_display_ns, period_ns);
        self.frames_missed += u32::from(self.missed);
        self.stats
            .display_frame(display_ns, period_ns, last_display_ns);
        // A movie's picture taken at the start of a frame is seen at its display time and
        // stays a frame: released half a frame before it is due, it is seen when due, give or
        // take half a frame.
        self.cinema
            .set_lead(display_ns - now_ns() + period_ns / 2, period_ns);
        self.send_tracking(time)?;
        for message in self.media.outbox.drain(..) {
            self.net.post(message);
        }
        if !state.should_render {
            self.frame_stream
                .end(time, xr::EnvironmentBlendMode::OPAQUE, &[])?;
            return Ok(());
        }
        self.cinema.frame(
            &self.renderer,
            &self.session,
            &self.media,
            self.head.as_ref(),
            ClientTime(display_ns),
            self.status.view.theatre() || self.theatre_fade > 0.0,
        )?;
        let position = self
            .media
            .playback()
            .map(|p| p.position_us(ClientTime(display_ns)));
        if let Some(position) = position
            && let Some(mut health) = self.cinema.health(ClientTime(display_ns), position)
        {
            health.frames_missed = std::mem::take(&mut self.frames_missed);
            self.media.report_health(health);
        }

        if let Some(meant_ns) = self.latest_video() {
            self.stats.displayed(display_ns, meant_ns);
        }
        // The last frame stays world-locked at the pose it was rendered for, as the compositor
        // reprojects it, until a stall has gone on long enough to fade it out.
        let hold = self
            .shown_at
            .map_or(0.0, |at| hold::faded(at.elapsed().as_secs_f32()));
        if hold > 0.0 && !self.holding {
            self.holding = true;
            log::info!("no new video for {} s; fading the last frame", hold::HOLD_S);
        }
        let views: [View; 2] = match self.shown {
            Some(views) => views,
            None => {
                let (_, located) = self.session.locate_views(VIEW_TYPE, time, &self.space)?;
                [0, 1].map(|i| View {
                    pose: pose(located[i].pose),
                    fov: fov(located[i].fov),
                })
            }
        };
        let now = Instant::now();
        let dt = self
            .last_frame
            .replace(now)
            .map_or(0.0, |at| now.duration_since(at).as_secs_f32())
            .min(0.1);
        let eyes = hall::level_eyes(
            &views.map(|view| Vec3::from_array(view.pose.position)),
            Quat::from_array(views[0].pose.orientation),
        );
        let menu_open = self.menu.panel().is_some();
        let seats = self.seats();
        self.cinema.follow_eyes(&eyes, dt, menu_open, seats);
        let visualize = self.listen(dt);
        let theatre = self.theatre_shows(dt);
        let eased = ease(self.fade);
        let theatre_fade = ease(self.theatre_fade);
        let glow = self.cinema.glow();
        let house = self.cinema.house();
        let own_eyes = theatre.is_some() && self.theatre_eyes();
        let scene = Scene {
            mode: self.scene.0,
            time: self.started.elapsed().as_secs_f32() % SCENE_TIME_S,
            spectrum: &self.spectrum,
            palette: self.scene.1,
            fade: eased,
        };
        let drawn = match self.theatre_eyes.as_mut() {
            Some(eyes) if own_eyes => eyes,
            _ => &mut self.eyes,
        };
        for (index, eye) in drawn.iter_mut().enumerate() {
            let image = eye.swapchain.acquire_image()?;
            eye.swapchain.wait_image(xr::Duration::INFINITE)?;
            let target = eye.images[image as usize];
            let size = (eye.width, eye.height);
            if self.shown.is_some() && hold < 1.0 {
                self.renderer.eye(
                    target,
                    eye.width,
                    eye.height,
                    self.video.texture,
                    self.picture,
                    index,
                    hold,
                );
            } else if self.shown.is_some() {
                self.renderer.placeholder(target, eye.width, eye.height);
            } else if let Some((hall, up)) = &theatre {
                self.renderer.timed(Pass::Theatre, || {
                    self.theatre.draw(
                        &self.renderer,
                        target,
                        size,
                        &views[index],
                        hall,
                        *up,
                        glow,
                        theatre_fade,
                        house,
                    )
                });
            } else if visualize {
                self.visualizer
                    .draw(&self.renderer, target, size, &views[index], &scene);
            } else {
                self.renderer.placeholder(target, eye.width, eye.height);
            }
            eye.swapchain.release_image()?;
        }
        self.renderer.frame_timers();
        let drawn = match &self.theatre_eyes {
            Some(eyes) if own_eyes => eyes,
            _ => &self.eyes,
        };
        let projection: Vec<_> = drawn
            .iter()
            .zip(&views)
            .map(|(eye, view)| {
                let full = (eye.width, eye.height);
                let (width, height) = match (self.shown, &theatre) {
                    (None, None) if visualize => Visualizer::extent(full),
                    _ => full,
                };
                xr::CompositionLayerProjectionView::new()
                    .pose(posef(&view.pose))
                    .fov(fovf(&view.fov))
                    .sub_image(
                        xr::SwapchainSubImage::new()
                            .swapchain(&eye.swapchain)
                            .image_rect(xr::Rect2Di {
                                offset: xr::Offset2Di { x: 0, y: 0 },
                                extent: xr::Extent2Di {
                                    width: width as i32,
                                    height: height as i32,
                                },
                            }),
                    )
            })
            .collect();
        // The stream is sharpened in the projection layer; the screen in its own (`Filters::screen`).
        let video_filter = self.filters.video().filter(|_| self.shown.is_some());
        // While the theatre stands around the screen, the screen goes under the hall, which
        // leaves it a hole where it is the nearest thing to the eye: the seats before it hide it.
        // `theatre.frag` writes premultiplied alpha, the default without
        // XR_COMPOSITION_LAYER_UNPREMULTIPLIED_ALPHA_BIT.
        let underlay = matches!(theatre, Some((_, true)));
        let hall_flags = if underlay {
            xr::CompositionLayerFlags::BLEND_TEXTURE_SOURCE_ALPHA
        } else {
            xr::CompositionLayerFlags::EMPTY
        };
        let mut video = xr::CompositionLayerProjection::new()
            .layer_flags(hall_flags)
            .space(&self.space)
            .views(&projection)
            .into_raw();
        chain(video_filter.as_ref(), &mut video.next);
        // SAFETY: the builder's own fields, and `video_filter`, which outlives `end` below.
        let video = unsafe { xr::CompositionLayerProjection::from_raw(video) };
        let room = self.passthrough.as_ref().map(Passthrough::layer);
        let mut layers: Vec<&xr::CompositionLayerBase<'_, xr::OpenGlEs>> = Vec::with_capacity(6);
        match &room {
            Some(room) => layers.push(passthrough::as_base(room)),
            None if !underlay => layers.push(&*video),
            None => {}
        }
        let screen_filter = self.filters.screen();
        let screen = self
            .cinema
            .screen(&self.space)
            .map(|layer| filtered(layer, screen_filter.as_ref()));
        if let Some(screen) = &screen {
            layers.push(screen.base());
        }
        if underlay && room.is_none() {
            layers.push(&*video);
        }
        // Subtitles stay over the hall, readable whatever stands before the screen.
        let caption = self.cinema.caption(&self.space);
        if let Some(caption) = &caption {
            layers.push(caption.base());
        }
        let image_caption = self.cinema.image_caption(&self.space);
        if let Some(caption) = &image_caption {
            layers.push(caption.base());
        }
        let Some(panel_pose) = self.menu.panel() else {
            let ended = self
                .frame_stream
                .end(time, xr::EnvironmentBlendMode::OPAQUE, &layers);
            self.unfiltered_if_refused(ended)?;
            return Ok(());
        };
        if self
            .menu
            .redraw(self.status, &self.media, ClientTime(display_ns))
        {
            self.panel.upload(&self.renderer.gl, &self.menu.canvas);
        }
        self.panel.draw(&self.renderer.gl, self.menu.cursor())?;
        let beam = self.menu.beam();
        if beam.is_some() && !self.beam_drawn {
            // The compositor shows the most recently released image (xrEndFrame), so the
            // beam's picture is drawn once and the layer reuses it.
            self.beam.draw(&self.renderer.gl, None)?;
            self.beam_drawn = true;
        }
        let pose = posef(&panel_pose);
        let menu_filter = self.filters.menu();
        let cylinder;
        let quad;
        match self.menu.shape() {
            Shape::Curved => {
                let mut raw = self
                    .panel
                    .cylinder(
                        &self.space,
                        pose,
                        menu::RADIUS_M,
                        menu::CENTRAL_ANGLE,
                        menu::ASPECT,
                    )
                    .into_raw();
                chain(menu_filter.as_ref(), &mut raw.next);
                // SAFETY: the builder's own fields, and `menu_filter`, which outlives `end`.
                cylinder = unsafe { xr::CompositionLayerCylinderKHR::from_raw(raw) };
                layers.push(&*cylinder);
            }
            Shape::Flat => {
                let mut raw = self
                    .panel
                    .quad(&self.space, pose, Shape::Flat.size_m())
                    .into_raw();
                chain(menu_filter.as_ref(), &mut raw.next);
                // SAFETY: as above.
                quad = unsafe { xr::CompositionLayerQuad::from_raw(raw) };
                layers.push(&*quad);
            }
        }
        // After the menu, so the beam is drawn over the panel it points at.
        let beam_layer = beam.map(|b| {
            self.beam.quad(
                &self.space,
                posef(&b.pose),
                (pointer::BEAM_WIDTH_M, b.length),
            )
        });
        if let Some(layer) = &beam_layer {
            layers.push(layer);
        }
        let ended = self
            .frame_stream
            .end(time, xr::EnvironmentBlendMode::OPAQUE, &layers);
        self.unfiltered_if_refused(ended)?;
        Ok(())
    }

    /// Layer settings are suggestions the runtime may ignore (XR_FB_composition_layer_settings),
    /// but a runtime that refuses a frame for them must not end the stream: the frame is dropped
    /// and filtering stays off from then on.
    fn unfiltered_if_refused(&mut self, ended: xr::Result<()>) -> xr::Result<()> {
        match ended {
            Err(e) if self.filters.offered => {
                log::error!("a frame with layer filtering was refused ({e}); filtering off");
                self.filters.offered = false;
                self.status.sharpening = None;
                Ok(())
            }
            ended => ended,
        }
    }

    /// Makes the theatre's swapchains the first time it shows; whether it has them.
    fn theatre_eyes(&mut self) -> bool {
        if self.theatre_eyes.is_none() && !self.theatre_eyes_refused {
            let size = Theatre::size(self.recommended_eye);
            let made: Result<Vec<_>, _> = (0..2)
                .map(|_| {
                    theatre_swapchain(&self.session, self.format, size, self.foveation.as_ref())
                })
                .collect();
            match made {
                Ok(eyes) => {
                    log::info!("theatre swapchains {}x{}", size.0, size.1);
                    self.theatre_eyes = Some(eyes);
                }
                Err(e) => {
                    log::error!("theatre swapchains: {e}; drawing into the eyes'");
                    self.theatre_eyes_refused = true;
                }
            }
        }
        self.theatre_eyes.is_some()
    }

    /// The song playing, while one plays and a visualizer is chosen.
    fn song(&self) -> Option<&Playback> {
        let off = VISUALIZERS.len() - 1;
        self.media
            .playback()
            .filter(|p| !p.is_movie() && self.status.visualizer < off)
    }

    /// Fades the visualizer in while a song plays and one is chosen, once the theatre has gone,
    /// and out after, and listens to what plays while it shows; whether it shows this frame. The
    /// stream and passthrough take its place.
    fn listen(&mut self, dt: f32) -> bool {
        let song = self.song().map(|song| song.palette);
        if let Some(palette) = song {
            self.scene = (self.status.visualizer as i32, palette);
        }
        let step = if song.is_some() && self.theatre_fade == 0.0 {
            dt
        } else {
            -dt
        } / FADE_S;
        self.fade = (self.fade + step).clamp(0.0, 1.0);
        let shows = self.fade > 0.0 && self.shown.is_none() && self.passthrough.is_none();
        if shows {
            self.scope.read(&mut self.samples[..]);
            let (rate, _) = self.granted.get();
            self.spectrum.update(&self.samples, rate, dt);
        }
        shows
    }

    /// Whether the theatre comes in, or stays: a photo or a movie is on the screen, the wearer
    /// chose it, and neither passthrough nor a song's visualizer, which comes in once the
    /// theatre has gone, takes its place.
    fn theatre_wanted(&self) -> bool {
        self.status.view.theatre()
            && crate::debug::theatre()
            && self.cinema.layout().is_some()
            && self.song().is_none()
            && self.fade == 0.0
            && self.passthrough.is_none()
    }

    /// What the theatre's seats are doing, for the screen to keep clear of them, as the frame
    /// before left the fades.
    fn seats(&self) -> Seats {
        if self.shown.is_some() || self.passthrough.is_some() {
            Seats::Gone
        } else if self.theatre_wanted() {
            Seats::Up
        } else if self.theatre_fade > 0.0 {
            Seats::Going
        } else {
            Seats::Gone
        }
    }

    /// Fades the theatre in while it is wanted ([`Self::theatre_wanted`]) and out after; the
    /// screen it surrounds, while it shows, and whether that screen is up this frame. The stream
    /// and passthrough take its place.
    fn theatre_shows(&mut self, dt: f32) -> Option<(Layout, bool)> {
        let screen = self.cinema.layout();
        if screen.is_some() {
            self.hall = screen;
        }
        let step = if self.theatre_wanted() { dt } else { -dt } / FADE_S;
        self.theatre_fade = (self.theatre_fade + step).clamp(0.0, 1.0);
        let shows = self.theatre_fade > 0.0 && self.shown.is_none() && self.passthrough.is_none();
        let was = self.underlay.under();
        let under = self.underlay.frame(self.missed, dt);
        if under != was {
            log::info!(
                "theatre: the screen goes {} the hall",
                if under { "under" } else { "over" }
            );
        }
        self.hall
            .filter(|_| shows)
            .map(|hall| (hall, screen.is_some() && under))
    }

    /// The wearer's new choice of screen, shown at once and kept for the next run.
    fn set_screen_view(&mut self, view: ScreenView) {
        if view == self.status.view {
            return;
        }
        self.status.view = view;
        self.cinema.set_view(view);
        log::info!("screen {view:?}");
        if let Some(keeper) = &self.keeper {
            let _ = keeper.send(view.text());
        }
    }

    fn keep_media_choices(&mut self) {
        for (file, text) in self.media.to_keep.drain(..) {
            let keeper = self
                .media_keepers
                .as_ref()
                .and_then(|k| k.iter().find(|(name, _)| *name == file));
            if let Some((_, keeper)) = keeper {
                let _ = keeper.send(text);
            }
        }
    }

    fn toggle_passthrough(&mut self) {
        if self.passthrough.take().is_some() {
            log::info!("passthrough off");
        } else {
            match Passthrough::start(&self.session) {
                Ok(p) => {
                    log::info!("passthrough on");
                    self.passthrough = Some(p);
                }
                Err(e) => log::error!("passthrough: {e}"),
            }
        }
        self.status.passthrough = self.passthrough.is_some();
    }

    fn send_tracking(&mut self, time: xr::Time) -> Result<(), xr::sys::Result> {
        let (head, head_velocity) = self.view_space.relate(&self.space, time)?;
        let (view_state, eyes) = self
            .session
            .locate_views(VIEW_TYPE, time, &self.view_space)?;
        // An invalid location's pose is undefined (Horizon OS reports one around every
        // recenter). Skipping the sample makes the Mac hold the last good one.
        let head_valid = head.location_flags.contains(
            xr::SpaceLocationFlags::ORIENTATION_VALID | xr::SpaceLocationFlags::POSITION_VALID,
        );
        let eyes_valid = view_state
            .contains(xr::ViewStateFlags::ORIENTATION_VALID | xr::ViewStateFlags::POSITION_VALID);
        if !head_valid || !eyes_valid {
            return Ok(());
        }
        let mut controllers = self.input.sample(&self.session, &self.space, time)?;
        let head_pose = pose(head.pose);
        self.head = Some(head_pose);
        self.status.screen =
            self.media.viewer().is_some() || self.media.playback().is_some_and(|p| p.is_movie());
        let outcome = self.menu.input(
            &mut controllers,
            &head_pose,
            &self.status,
            &self.media,
            Instant::now(),
        );
        if let Some(request) = outcome.request {
            self.net.request(request);
        }
        if let Some(intent) = outcome.media {
            self.media.act(intent, ClientTime(now_ns()), Instant::now());
        }
        self.keep_media_choices();
        if self.menu.shows_files() {
            self.media.show_files();
            self.media.fetch_pictures(Instant::now());
        }
        if let Some(Command::Visualizer(step)) = outcome.command {
            let count = VISUALIZERS.len() as i32;
            let next = (self.status.visualizer as i32 + i32::from(step)).rem_euclid(count);
            self.status.visualizer = next as usize;
            log::info!("visualizer {}", VISUALIZERS[self.status.visualizer]);
        }
        // The app pauses and hides its controllers while the menu holds input focus.
        let open = self.menu.panel().is_some();
        if open != self.menu_open {
            self.menu_open = open;
            self.net.send(&Message::InputFocus { focused: !open });
        }
        if let Some(Command::Screen(view)) = outcome.command {
            self.set_screen_view(view);
        }
        if outcome.command == Some(Command::TogglePassthrough) {
            self.toggle_passthrough();
        }
        if outcome.command == Some(Command::ToggleSharpening) && self.filters.offered {
            self.filters.sharpen = !self.filters.sharpen;
            self.status.sharpening = Some(self.filters.sharpen);
            log::info!("sharpening {}", self.filters.sharpen);
        }
        if outcome.command == Some(Command::Recenter) {
            log::info!("recenter from the menu");
            self.net.send(&Message::Recenter);
            self.cinema.replace();
        }
        if let Some(hand) = outcome.buzz {
            let tick = Haptics {
                hand: hand as u8,
                amplitude: 0.5,
                duration_ns: 20_000_000,
                frequency: 0.0,
            };
            self.input.haptics(&self.session, &tick);
        }
        let tracking = Tracking {
            sample_time_ns: self.to_monotonic(time),
            head: pose(head.pose),
            head_velocity: velocity(&head_velocity),
            views: [0, 1].map(|i| View {
                pose: pose(eyes[i].pose),
                fov: fov(eyes[i].fov),
            }),
            controllers,
        };
        self.net.send(&Message::Tracking(Box::new(tracking)));
        Ok(())
    }

    /// `XrTime` on the wire clock (CLOCK_MONOTONIC). Without XR_KHR_convert_timespec_time the
    /// two are assumed equal, which holds for runtimes that use CLOCK_MONOTONIC for `XrTime`.
    fn to_monotonic(&self, time: xr::Time) -> i64 {
        let Some(ext) = self.instance.exts().khr_convert_timespec_time else {
            return time.as_nanos();
        };
        let mut ts = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        // SAFETY: valid instance and out-pointer; the function belongs to the enabled extension.
        let result =
            unsafe { (ext.convert_time_to_timespec_time)(self.instance.as_raw(), time, &mut ts) };
        if result == xr::sys::Result::SUCCESS {
            ts.tv_sec * 1_000_000_000 + ts.tv_nsec
        } else {
            time.as_nanos()
        }
    }
}

/// The HDR the headset tone-maps itself: none until its picture shader builds and
/// `debug.openloop.hdr=1` says the way it reads a 10-bit picture has been seen to be right.
fn hdr_offered(renderer: &Renderer) -> u8 {
    let asked = matches!(debug::property("hdr").as_str(), "1" | "on" | "true");
    let offered = if renderer.draws_hdr() && asked {
        hdr::PQ | hdr::HLG | hdr::HDR10PLUS
    } else {
        0
    };
    log::info!(
        "HDR on the headset: {offered:#x} (shader {}, debug.openloop.hdr {asked})",
        renderer.draws_hdr()
    );
    offered
}

/// Smoothstep: slow at both ends of a fade.
fn ease(x: f32) -> f32 {
    x * x * (3.0 - 2.0 * x)
}

/// A thread that writes each text it is sent to `path`, whole: through a file beside it and a
/// rename, so that a write cut short leaves the last one. `what` names it in the log.
fn keeper(path: std::path::PathBuf, what: &'static str) -> std::sync::mpsc::Sender<String> {
    let (sender, texts) = std::sync::mpsc::channel::<String>();
    std::thread::spawn(move || {
        while let Ok(mut text) = texts.recv() {
            // Only the latest of several waiting matters.
            while let Ok(later) = texts.try_recv() {
                text = later;
            }
            let partial = path.with_extension("partial");
            let kept =
                std::fs::write(&partial, text).and_then(|()| std::fs::rename(&partial, &path));
            if let Err(e) = kept {
                log::warn!("cannot keep {what}: {e}");
            }
        }
    });
    sender
}

/// The screen's `layer` with the compositor's `settings` chained to it; the layer must reach
/// `xrEndFrame` while `settings` lives.
fn filtered<'a>(
    layer: ScreenLayer<'a>,
    settings: Option<&xr::sys::CompositionLayerSettingsFB>,
) -> ScreenLayer<'a> {
    match layer {
        ScreenLayer::Quad(quad) => {
            let mut raw = quad.into_raw();
            chain(settings, &mut raw.next);
            // SAFETY: the builder's own fields, and `settings`, which the caller keeps.
            ScreenLayer::Quad(unsafe { xr::CompositionLayerQuad::from_raw(raw) })
        }
        ScreenLayer::Cylinder(cylinder) => {
            let mut raw = cylinder.into_raw();
            chain(settings, &mut raw.next);
            // SAFETY: as above.
            ScreenLayer::Cylinder(unsafe { xr::CompositionLayerCylinderKHR::from_raw(raw) })
        }
    }
}

impl Input {
    fn new(
        instance: &xr::Instance,
        session: &xr::Session<xr::OpenGlEs>,
    ) -> Result<Self, xr::sys::Result> {
        let path = |p: &str| instance.string_to_path(p);
        let hands = [path("/user/hand/left")?, path("/user/hand/right")?];
        let set = instance.create_action_set("openloop", "OpenLoop", 0)?;
        let grip = set.create_action::<xr::Posef>("grip", "Grip", &hands)?;
        let aim = set.create_action::<xr::Posef>("aim", "Aim", &hands)?;
        let trigger = set.create_action::<f32>("trigger", "Trigger", &hands)?;
        let squeeze = set.create_action::<f32>("squeeze", "Squeeze", &hands)?;
        let thumbstick = set.create_action::<xr::Vector2f>("thumbstick", "Thumbstick", &hands)?;
        let haptic = set.create_action::<xr::Haptic>("haptic", "Haptic", &hands)?;
        let flag = |name: &str| set.create_action::<bool>(name, name, &hands);
        let flags = vec![
            (flag("primary")?, button::PRIMARY, false),
            (flag("secondary")?, button::SECONDARY, false),
            (flag("thumbstick_click")?, button::THUMBSTICK, false),
            (flag("menu")?, button::MENU, false),
            (flag("primary_touch")?, button::PRIMARY, true),
            (flag("secondary_touch")?, button::SECONDARY, true),
            (flag("thumbstick_touch")?, button::THUMBSTICK, true),
            (flag("trigger_touch")?, button::TRIGGER, true),
            (flag("thumbrest_touch")?, button::THUMBREST, true),
        ];

        let mut bindings = Vec::new();
        for side in ["left", "right"] {
            let at = |c: &str| path(&format!("/user/hand/{side}/{c}"));
            let (primary, secondary) = if side == "left" {
                ("x", "y")
            } else {
                ("a", "b")
            };
            bindings.push(xr::Binding::new(&grip, at("input/grip/pose")?));
            bindings.push(xr::Binding::new(&aim, at("input/aim/pose")?));
            bindings.push(xr::Binding::new(&trigger, at("input/trigger/value")?));
            bindings.push(xr::Binding::new(&squeeze, at("input/squeeze/value")?));
            bindings.push(xr::Binding::new(&thumbstick, at("input/thumbstick")?));
            bindings.push(xr::Binding::new(&haptic, at("output/haptic")?));
            let components = [
                format!("input/{primary}/click"),
                format!("input/{secondary}/click"),
                "input/thumbstick/click".into(),
                "input/menu/click".into(),
                format!("input/{primary}/touch"),
                format!("input/{secondary}/touch"),
                "input/thumbstick/touch".into(),
                "input/trigger/touch".into(),
                "input/thumbrest/touch".into(),
            ];
            for ((action, _, _), component) in flags.iter().zip(&components) {
                // The right controller has no menu button on Touch.
                if side == "right" && component == "input/menu/click" {
                    continue;
                }
                bindings.push(xr::Binding::new(action, at(component)?));
            }
        }
        instance.suggest_interaction_profile_bindings(path(TOUCH)?, &bindings)?;
        session.attach_action_sets(&[&set])?;
        let space =
            |a: &xr::Action<xr::Posef>, hand| a.create_space(session, hand, xr::Posef::IDENTITY);
        Ok(Self {
            grip_spaces: [space(&grip, hands[0])?, space(&grip, hands[1])?],
            aim_spaces: [space(&aim, hands[0])?, space(&aim, hands[1])?],
            set,
            hands,
            grip,
            trigger,
            squeeze,
            thumbstick,
            flags,
            haptic,
        })
    }

    fn sample(
        &self,
        session: &xr::Session<xr::OpenGlEs>,
        space: &xr::Space,
        time: xr::Time,
    ) -> Result<[ControllerState; 2], xr::sys::Result> {
        session.sync_actions(&[xr::ActiveActionSet::new(&self.set)])?;
        let mut out = [ControllerState::default(); 2];
        for (hand, state) in out.iter_mut().enumerate() {
            let path = self.hands[hand];
            if !self.grip.is_active(session, path)? {
                continue;
            }
            let (grip, grip_velocity) = self.grip_spaces[hand].relate(space, time)?;
            let aim = self.aim_spaces[hand].locate(space, time)?;
            let valid =
                xr::SpaceLocationFlags::ORIENTATION_VALID | xr::SpaceLocationFlags::POSITION_VALID;
            let tracked = grip.location_flags.contains(valid) && aim.location_flags.contains(valid);
            state.active = tracked;
            state.grip = pose(grip.pose);
            state.aim = pose(aim.pose);
            state.grip_velocity = velocity(&grip_velocity);
            state.trigger = self.trigger.state(session, path)?.current_state;
            state.squeeze = self.squeeze.state(session, path)?.current_state;
            let stick = self.thumbstick.state(session, path)?.current_state;
            state.thumbstick = [stick.x, stick.y];
            for (action, bit, touch) in &self.flags {
                if action.state(session, path)?.current_state {
                    if *touch {
                        state.touches |= bit
                    } else {
                        state.buttons |= bit
                    }
                }
            }
            if state.trigger > 0.5 {
                state.buttons |= button::TRIGGER;
            }
            if state.squeeze > 0.5 {
                state.buttons |= button::SQUEEZE;
            }
        }
        Ok(out)
    }

    fn haptics(&self, session: &xr::Session<xr::OpenGlEs>, h: &Haptics) {
        let Some(&hand) = self.hands.get(h.hand as usize) else {
            return;
        };
        let result = if h.duration_ns == 0 {
            self.haptic.stop_feedback(session, hand)
        } else {
            let vibration = xr::HapticVibration::new()
                .amplitude(h.amplitude)
                .frequency(h.frequency)
                .duration(xr::Duration::from_nanos(h.duration_ns));
            self.haptic.apply_feedback(session, hand, &vibration)
        };
        if let Err(e) = result {
            log::warn!("haptics: {e}");
        }
    }
}
