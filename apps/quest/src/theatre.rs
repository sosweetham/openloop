//! The theatre environment: a cinema hall drawn as the world around the wearer in each eye, its
//! meshes built by `crate::hall` and shaded by `theatre.frag`, lit by the picture's glow from
//! `crate::cinema` (docs/ARCHITECTURE.md § Media).

use std::ffi::c_void;

use glow::HasContext;
use openloop_protocol::View;

use crate::hall::{self, Mesh, MeshKey, Uniforms, Vertex};
use crate::render::{PLACEHOLDER, Renderer};
use crate::screen::Layout;

// `glow(i)` is the picture's third `i`, left to right, as `crate::cinema` keeps it.
const HEADER: &str = r#"#version 300 es
precision highp float;
uniform sampler2D u_glow;
vec3 glow(int i) { return texelFetch(u_glow, ivec2(i, 0), 0).rgb; }
"#;
const VERTEX: &str = include_str!("theatre.vert");
const FRAGMENT: &str = include_str!("theatre.frag");
/// The theatre's swapchains against the runtime's recommended eye size: its edges are
/// antialiased by [`SAMPLES`] and its edges of view foveated, so it is drawn at the display's own
/// density.
pub const SCALE: f32 = 1.0;
/// Samples a pixel for its edges, resolved on the tile (GL_EXT_multisampled_render_to_texture).
const SAMPLES: i32 = 4;
const GL_MAX_SAMPLES_EXT: u32 = 0x8D57;

/// GL_EXT_multisampled_render_to_texture's entry points.
type TextureMultisample = unsafe extern "C" fn(u32, u32, u32, u32, i32, i32);
type StorageMultisample = unsafe extern "C" fn(u32, i32, u32, i32, i32);

struct Multisample {
    samples: i32,
    texture: TextureMultisample,
    storage: StorageMultisample,
}

/// The hall's meshes on the GPU, and the screen they were built for.
struct Meshes {
    key: MeshKey,
    vertex_array: glow::VertexArray,
    vertices: glow::Buffer,
    indices: glow::Buffer,
    hall: i32,
    screen: i32,
}

pub struct Theatre {
    program: glow::Program,
    clip: Option<glow::UniformLocation>,
    lift: Option<glow::UniformLocation>,
    eye: Option<glow::UniformLocation>,
    screen: Option<glow::UniformLocation>,
    room: Option<glow::UniformLocation>,
    floor: Option<glow::UniformLocation>,
    seats: Option<glow::UniformLocation>,
    light_at: Option<glow::UniformLocation>,
    light_facing: Option<glow::UniformLocation>,
    exposure: Option<glow::UniformLocation>,
    house: Option<glow::UniformLocation>,
    fade: Option<glow::UniformLocation>,
    rest: Option<glow::UniformLocation>,
    framebuffer: glow::Framebuffer,
    depth: glow::Renderbuffer,
    /// The depth buffer's size, once it has one.
    depth_size: Option<(i32, i32)>,
    multisample: Option<Multisample>,
    meshes: Option<Meshes>,
}

impl Theatre {
    /// `proc_address` looks up GL entry points that `glow` does not load.
    pub fn new(
        gl: &glow::Context,
        proc_address: impl Fn(&str) -> *const c_void,
    ) -> Result<Self, String> {
        // SAFETY: the GLES context is current.
        unsafe {
            let program = crate::render::program(
                gl,
                &format!("#version 300 es\n{VERTEX}"),
                &format!("{HEADER}{}{FRAGMENT}", hall::shader_constants()),
            )?;
            let at = |name: &str| gl.get_uniform_location(program, name);
            gl.use_program(Some(program));
            gl.uniform_1_i32(at("u_glow").as_ref(), 0);
            gl.use_program(None);
            let multisample = Self::multisample(gl, proc_address);
            log::info!(
                "theatre: {} samples a pixel",
                multisample.as_ref().map_or(1, |m| m.samples)
            );
            Ok(Self {
                clip: at("u_clip"),
                lift: at("u_lift"),
                eye: at("u_eye"),
                screen: at("u_screen"),
                room: at("u_room"),
                floor: at("u_floor"),
                seats: at("u_seats"),
                light_at: at("u_light_at"),
                light_facing: at("u_light_facing"),
                exposure: at("u_exposure"),
                house: at("u_house"),
                fade: at("u_fade"),
                rest: at("u_rest"),
                program,
                framebuffer: gl.create_framebuffer()?,
                depth: gl.create_renderbuffer()?,
                depth_size: None,
                multisample,
                meshes: None,
            })
        }
    }

    /// # Safety
    /// The GLES context is current.
    unsafe fn multisample(
        gl: &glow::Context,
        proc_address: impl Fn(&str) -> *const c_void,
    ) -> Option<Multisample> {
        if !gl
            .supported_extensions()
            .contains("GL_EXT_multisampled_render_to_texture")
        {
            return None;
        }
        let texture = proc_address("glFramebufferTexture2DMultisampleEXT");
        let storage = proc_address("glRenderbufferStorageMultisampleEXT");
        if texture.is_null() || storage.is_null() {
            return None;
        }
        // SAFETY: the context is current.
        let most = unsafe { gl.get_parameter_i32(GL_MAX_SAMPLES_EXT) };
        // SAFETY: the extension's entry points, whose signatures these are.
        unsafe {
            Some(Multisample {
                samples: SAMPLES.min(most).max(1),
                texture: std::mem::transmute::<*const c_void, TextureMultisample>(texture),
                storage: std::mem::transmute::<*const c_void, StorageMultisample>(storage),
            })
        }
    }

    /// The size of the theatre's swapchains for the runtime's `recommended` eye size.
    pub fn size((width, height): (u32, u32)) -> (u32, u32) {
        let scale = |side: u32| ((side as f32 * SCALE).round() as u32).max(1);
        (scale(width), scale(height))
    }

    /// The hall's meshes for `screen`, built and uploaded when it was placed, sized or curved
    /// anew.
    fn meshes(&mut self, gl: &glow::Context, screen: &Layout) -> Result<&Meshes, String> {
        let key = MeshKey::new(screen);
        if self.meshes.as_ref().is_some_and(|m| m.key == key) {
            return Ok(self.meshes.as_ref().expect("checked"));
        }
        if let Some(old) = self.meshes.take() {
            // SAFETY: made below, and not in use: the context runs commands in order.
            unsafe {
                gl.delete_vertex_array(old.vertex_array);
                gl.delete_buffer(old.vertices);
                gl.delete_buffer(old.indices);
            }
        }
        let mesh = Mesh::new(screen);
        // SAFETY: `Vertex` is `repr(C)`, nine `f32`s with no padding, and `u32` has no padding.
        let (vertex_bytes, index_bytes) = unsafe {
            (
                std::slice::from_raw_parts(
                    mesh.vertices.as_ptr().cast::<u8>(),
                    std::mem::size_of_val(&mesh.vertices[..]),
                ),
                std::slice::from_raw_parts(
                    mesh.indices.as_ptr().cast::<u8>(),
                    std::mem::size_of_val(&mesh.indices[..]),
                ),
            )
        };
        let stride = std::mem::size_of::<Vertex>() as i32;
        // SAFETY: the context is current; the buffers are filled from live slices.
        let meshes = unsafe {
            let vertex_array = gl.create_vertex_array()?;
            gl.bind_vertex_array(Some(vertex_array));
            let vertices = gl.create_buffer()?;
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vertices));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, vertex_bytes, glow::STATIC_DRAW);
            let indices = gl.create_buffer()?;
            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(indices));
            gl.buffer_data_u8_slice(glow::ELEMENT_ARRAY_BUFFER, index_bytes, glow::STATIC_DRAW);
            for index in 0..3 {
                gl.enable_vertex_attrib_array(index);
                gl.vertex_attrib_pointer_f32(
                    index,
                    3,
                    glow::FLOAT,
                    false,
                    stride,
                    index as i32 * 12,
                );
            }
            gl.bind_vertex_array(None);
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
            Meshes {
                key,
                vertex_array,
                vertices,
                indices,
                hall: mesh.hall_indices as i32,
                screen: (mesh.indices.len() - mesh.hall_indices) as i32,
            }
        };
        log::info!(
            "theatre: {} triangles, {} of them the screen's",
            (meshes.hall + meshes.screen) / 3,
            meshes.screen / 3
        );
        Ok(self.meshes.insert(meshes))
    }

    /// Attaches `target`, and a depth buffer of `size`, to the theatre's framebuffer: sampled
    /// [`SAMPLES`] times a pixel and resolved into `target` on the tile, where the driver can.
    /// Whether the framebuffer is complete.
    ///
    /// # Safety
    /// The context is current and `target` a live texture of `size`.
    unsafe fn attach(&mut self, gl: &glow::Context, target: u32, size: (i32, i32)) -> bool {
        // SAFETY: the caller's.
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
            if self.depth_size != Some(size) {
                gl.bind_renderbuffer(glow::RENDERBUFFER, Some(self.depth));
                match &self.multisample {
                    Some(m) => (m.storage)(
                        glow::RENDERBUFFER,
                        m.samples,
                        glow::DEPTH_COMPONENT24,
                        size.0,
                        size.1,
                    ),
                    None => gl.renderbuffer_storage(
                        glow::RENDERBUFFER,
                        glow::DEPTH_COMPONENT24,
                        size.0,
                        size.1,
                    ),
                }
                gl.bind_renderbuffer(glow::RENDERBUFFER, None);
                gl.framebuffer_renderbuffer(
                    glow::FRAMEBUFFER,
                    glow::DEPTH_ATTACHMENT,
                    glow::RENDERBUFFER,
                    Some(self.depth),
                );
                self.depth_size = Some(size);
            }
            match &self.multisample {
                Some(m) => (m.texture)(
                    glow::FRAMEBUFFER,
                    glow::COLOR_ATTACHMENT0,
                    glow::TEXTURE_2D,
                    target,
                    0,
                    m.samples,
                ),
                None => gl.framebuffer_texture_2d(
                    glow::FRAMEBUFFER,
                    glow::COLOR_ATTACHMENT0,
                    glow::TEXTURE_2D,
                    std::num::NonZeroU32::new(target).map(glow::NativeTexture),
                    0,
                ),
            }
            gl.check_framebuffer_status(glow::FRAMEBUFFER) == glow::FRAMEBUFFER_COMPLETE
        }
    }

    /// Draws the hall around `screen` as `view` sees it into `target`, a swapchain image of
    /// `size`, lit by `glow`, by the house lights as far as `house` (0..1) has them up, and
    /// `fade` of the way in from the placeholder, premultiplied. While `up`, the screen's layer
    /// lies under the hall, which is clear where the screen is the nearest thing to the eye;
    /// otherwise its place is front wall.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        renderer: &Renderer,
        target: u32,
        size: (u32, u32),
        view: &View,
        screen: &Layout,
        up: bool,
        glow: glow::Texture,
        fade: f32,
        house: f32,
    ) {
        let gl = &renderer.gl;
        let (width, height) = (size.0 as i32, size.1 as i32);
        // SAFETY: `target` is a live swapchain texture of `size`; the context is current.
        let mut complete = unsafe { self.attach(gl, target, (width, height)) };
        if !complete && self.multisample.take().is_some() {
            log::warn!("theatre: no multisampled framebuffer; drawing one sample a pixel");
            self.depth_size = None;
            // SAFETY: as above.
            complete = unsafe { self.attach(gl, target, (width, height)) };
        }
        if !complete {
            log::error!("theatre: framebuffer incomplete");
            renderer.clear(target, size.0, size.1, PLACEHOLDER);
            return;
        }
        let (counts, vertex_array) = match self.meshes(gl, screen) {
            Ok(m) => ((m.hall, m.screen), m.vertex_array),
            Err(e) => {
                log::error!("theatre: {e}");
                return;
            }
        };
        let clip = hall::eye_clip(
            screen,
            &view.pose,
            [view.fov.left, view.fov.right, view.fov.down, view.fov.up].map(f32::tan),
        );
        let hall = Uniforms::new(screen);
        let (light_at, light_facing) = hall::screen_lights(screen);
        let (width_m, height_m) = screen.size_m;
        let exposure = 4.0 * (6.0 / (width_m * height_m)).max(1.0).sqrt();
        let eye = hall::to_hall(screen, glam::Vec3::from_array(view.pose.position));
        let [r, g, b] = PLACEHOLDER;
        // SAFETY: the framebuffer is complete, the meshes and `glow` live; the context is current.
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
            gl.viewport(0, 0, width, height);
            gl.clear_color(r, g, b, 1.0);
            gl.clear_depth_f32(1.0);
            gl.depth_mask(true);
            gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
            gl.enable(glow::DEPTH_TEST);
            gl.depth_func(glow::LESS);
            gl.enable(glow::CULL_FACE);
            gl.cull_face(glow::BACK);
            gl.front_face(glow::CCW);
            gl.use_program(Some(self.program));
            gl.bind_vertex_array(Some(vertex_array));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(glow));
            gl.uniform_matrix_4_f32_slice(self.clip.as_ref(), false, &clip);
            gl.uniform_3_f32(self.eye.as_ref(), eye.x, eye.y, eye.z);
            gl.uniform_4_f32_slice(self.screen.as_ref(), &hall.screen);
            gl.uniform_4_f32_slice(self.room.as_ref(), &hall.room);
            gl.uniform_4_f32_slice(self.floor.as_ref(), &hall.floor);
            gl.uniform_2_f32_slice(self.seats.as_ref(), &hall.seats);
            gl.uniform_4_f32_slice(self.light_at.as_ref(), light_at.as_flattened());
            gl.uniform_4_f32_slice(self.light_facing.as_ref(), light_facing.as_flattened());
            gl.uniform_1_f32(self.exposure.as_ref(), exposure);
            gl.uniform_1_f32(self.house.as_ref(), house);
            gl.uniform_1_f32(self.fade.as_ref(), fade);
            gl.uniform_3_f32(self.rest.as_ref(), r, g, b);
            gl.uniform_1_f32(self.lift.as_ref(), 0.0);
            gl.draw_elements(glow::TRIANGLES, counts.0, glow::UNSIGNED_INT, 0);
            if up {
                gl.uniform_1_f32(self.lift.as_ref(), screen.lift_m);
                gl.draw_elements(glow::TRIANGLES, counts.1, glow::UNSIGNED_INT, counts.0 * 4);
            }
            // The depth is never wanted after the pass: it stays on the tile.
            gl.invalidate_framebuffer(glow::FRAMEBUFFER, &[glow::DEPTH_ATTACHMENT]);
            gl.disable(glow::CULL_FACE);
            gl.disable(glow::DEPTH_TEST);
            gl.bind_vertex_array(Some(renderer.vertex_array()));
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.flush();
        }
    }
}
