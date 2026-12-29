//! OpenGL video presentation widget backed by `gtk::GLArea` and `player_core::TripleBufferState`.
//!
//! Uses `libvlc_video_set_output_callbacks` (VLC 4.0) with triple-buffered RGBA FBOs
//! so decoded video renders smoothly inside Libadwaita on both Wayland and X11
//! with floating OSD overlays composited cleanly on top.

use glib::prelude::*;
use gtk::prelude::*;
use player_core::TripleBufferState;
use std::cell::RefCell;
use std::ffi::{c_void, CString};
use std::rc::Rc;

/// Lightweight runtime-loaded OpenGL functions (resolved via `libepoxy` / `libc::dlsym`).
#[allow(non_snake_case)]
struct GlFns {
    glClearColor: unsafe extern "C" fn(f32, f32, f32, f32),
    glClear: unsafe extern "C" fn(u32),
    glViewport: unsafe extern "C" fn(i32, i32, i32, i32),
    glBindTexture: unsafe extern "C" fn(u32, u32),
    glActiveTexture: unsafe extern "C" fn(u32),
    glUseProgram: unsafe extern "C" fn(u32),
    glCreateShader: unsafe extern "C" fn(u32) -> u32,
    glShaderSource: unsafe extern "C" fn(u32, i32, *const *const i8, *const i32),
    glCompileShader: unsafe extern "C" fn(u32),
    glCreateProgram: unsafe extern "C" fn() -> u32,
    glAttachShader: unsafe extern "C" fn(u32, u32),
    glLinkProgram: unsafe extern "C" fn(u32),
    glDeleteShader: unsafe extern "C" fn(u32),
    glGetUniformLocation: unsafe extern "C" fn(u32, *const i8) -> i32,
    glUniform1i: unsafe extern "C" fn(i32, i32),
    glGenVertexArrays: unsafe extern "C" fn(i32, *mut u32),
    glBindVertexArray: unsafe extern "C" fn(u32),
    glDrawArrays: unsafe extern "C" fn(u32, i32, i32),
    glDeleteProgram: unsafe extern "C" fn(u32),
    glDeleteVertexArrays: unsafe extern "C" fn(i32, *const u32),
}

unsafe fn load_symbol(name: &str) -> *mut c_void {
    let Ok(c) = CString::new(name) else {
        return std::ptr::null_mut();
    };
    // RTLD_DEFAULT finds symbols already loaded by GTK4 / libepoxy / libGL.
    libc::dlsym(libc::RTLD_DEFAULT, c.as_ptr())
}

impl GlFns {
    unsafe fn load() -> Option<Self> {
        macro_rules! sym {
            ($name:ident) => {{
                let p = load_symbol(stringify!($name));
                if p.is_null() {
                    return None;
                }
                #[allow(clippy::missing_transmute_annotations)]
                std::mem::transmute(p)
            }};
        }
        Some(Self {
            glClearColor: sym!(glClearColor),
            glClear: sym!(glClear),
            glViewport: sym!(glViewport),
            glBindTexture: sym!(glBindTexture),
            glActiveTexture: sym!(glActiveTexture),
            glUseProgram: sym!(glUseProgram),
            glCreateShader: sym!(glCreateShader),
            glShaderSource: sym!(glShaderSource),
            glCompileShader: sym!(glCompileShader),
            glCreateProgram: sym!(glCreateProgram),
            glAttachShader: sym!(glAttachShader),
            glLinkProgram: sym!(glLinkProgram),
            glDeleteShader: sym!(glDeleteShader),
            glGetUniformLocation: sym!(glGetUniformLocation),
            glUniform1i: sym!(glUniform1i),
            glGenVertexArrays: sym!(glGenVertexArrays),
            glBindVertexArray: sym!(glBindVertexArray),
            glDrawArrays: sym!(glDrawArrays),
            glDeleteProgram: sym!(glDeleteProgram),
            glDeleteVertexArrays: sym!(glDeleteVertexArrays),
        })
    }
}

const GL_COLOR_BUFFER_BIT: u32 = 0x0000_4000;
const GL_TEXTURE_2D: u32 = 0x0DE1;
const GL_TEXTURE0: u32 = 0x84C0;
const GL_VERTEX_SHADER: u32 = 0x8B31;
const GL_FRAGMENT_SHADER: u32 = 0x8B30;
const GL_TRIANGLE_STRIP: u32 = 0x0005;

// Fullscreen triangle-strip vertex shader (no VBO needed in GL 3.3+).
const VERT_SRC: &str = r#"#version 330 core
out vec2 v_uv;
void main() {
    vec2 pos = vec2((gl_VertexID & 1) * 2.0 - 1.0, (gl_VertexID >> 1) * 2.0 - 1.0);
    v_uv = vec2((pos.x + 1.0) * 0.5, 1.0 - (pos.y + 1.0) * 0.5);
    gl_Position = vec4(pos, 0.0, 1.0);
}
"#;

const FRAG_SRC: &str = r#"#version 330 core
in vec2 v_uv;
out vec4 frag_color;
uniform sampler2D u_tex;
void main() {
    frag_color = texture(u_tex, v_uv);
}
"#;

struct RendererState {
    fns: Option<GlFns>,
    program: u32,
    vao: u32,
    tex_uniform: i32,
}

impl Default for RendererState {
    fn default() -> Self {
        Self {
            fns: None,
            program: 0,
            vao: 0,
            tex_uniform: -1,
        }
    }
}

#[derive(Clone)]
pub struct VideoSurface {
    area: gtk::GLArea,
    #[allow(dead_code)]
    buffer: TripleBufferState,
}

impl VideoSurface {
    pub fn new() -> Self {
        let area = gtk::GLArea::builder()
            .hexpand(true)
            .vexpand(true)
            .auto_render(false)
            .has_stencil_buffer(false)
            .has_depth_buffer(false)
            .build();
        area.add_css_class("video-stage");

        let buffer = TripleBufferState::new();
        let renderer = Rc::new(RefCell::new(RendererState::default()));

        {
            use std::sync::atomic::{AtomicBool, Ordering};
            use std::sync::Arc;
            let dirty = Arc::new(AtomicBool::new(false));
            let dirty_cb = dirty.clone();
            buffer.set_frame_ready_callback(move || {
                dirty_cb.store(true, Ordering::Release);
            });
            let weak_area = area.downgrade();
            glib::timeout_add_local(std::time::Duration::from_millis(8), move || {
                let Some(a) = weak_area.upgrade() else {
                    return glib::ControlFlow::Break;
                };
                if dirty.swap(false, Ordering::AcqRel) {
                    a.queue_render();
                }
                glib::ControlFlow::Continue
            });
        }

        {
            let renderer = renderer.clone();
            area.connect_realize(move |area| {
                area.make_current();
                if area.error().is_some() {
                    return;
                }
                unsafe {
                    if let Some(fns) = GlFns::load() {
                        let vs = compile_shader(&fns, GL_VERTEX_SHADER, VERT_SRC);
                        let fs = compile_shader(&fns, GL_FRAGMENT_SHADER, FRAG_SRC);
                        let program = (fns.glCreateProgram)();
                        (fns.glAttachShader)(program, vs);
                        (fns.glAttachShader)(program, fs);
                        (fns.glLinkProgram)(program);
                        (fns.glDeleteShader)(vs);
                        (fns.glDeleteShader)(fs);

                        let u_name = CString::new("u_tex").unwrap();
                        let tex_uniform = (fns.glGetUniformLocation)(program, u_name.as_ptr());

                        let mut vao = 0u32;
                        (fns.glGenVertexArrays)(1, &mut vao);

                        *renderer.borrow_mut() = RendererState {
                            fns: Some(fns),
                            program,
                            vao,
                            tex_uniform,
                        };
                    }
                }
            });
        }

        {
            let renderer = renderer.clone();
            area.connect_unrealize(move |area| {
                area.make_current();
                let mut st = renderer.borrow_mut();
                if let Some(fns) = &st.fns {
                    unsafe {
                        if st.program != 0 {
                            (fns.glDeleteProgram)(st.program);
                        }
                        if st.vao != 0 {
                            (fns.glDeleteVertexArrays)(1, &st.vao);
                        }
                    }
                }
                *st = RendererState::default();
            });
        }

        {
            let buffer = buffer.clone();
            let renderer = renderer.clone();
            area.connect_render(move |area, _ctx| {
                let scale = area.scale_factor().max(1);
                let w = (area.width() * scale).max(1);
                let h = (area.height() * scale).max(1);

                let st = renderer.borrow();
                let Some(fns) = &st.fns else {
                    return glib::Propagation::Stop;
                };

                unsafe {
                    (fns.glClearColor)(0.035, 0.035, 0.043, 1.0); // #09090b
                    (fns.glClear)(GL_COLOR_BUFFER_BIT);

                    if let Some((tex, vw, vh)) = buffer.display_texture() {
                        // Compute letterboxed viewport preserving video aspect ratio.
                        let (vx, vy, draw_w, draw_h) = fit_rect(w, h, vw as i32, vh as i32);
                        (fns.glViewport)(vx, vy, draw_w, draw_h);
                        (fns.glUseProgram)(st.program);
                        (fns.glActiveTexture)(GL_TEXTURE0);
                        (fns.glBindTexture)(GL_TEXTURE_2D, tex);
                        (fns.glUniform1i)(st.tex_uniform, 0);
                        (fns.glBindVertexArray)(st.vao);
                        (fns.glDrawArrays)(GL_TRIANGLE_STRIP, 0, 4);
                        (fns.glBindVertexArray)(0);
                        (fns.glBindTexture)(GL_TEXTURE_2D, 0);
                        (fns.glUseProgram)(0);
                    }
                }

                glib::Propagation::Stop
            });
        }

        Self { area, buffer }
    }

    pub fn widget(&self) -> &gtk::GLArea {
        &self.area
    }

    #[allow(dead_code)]
    pub fn buffer(&self) -> &TripleBufferState {
        &self.buffer
    }

    /// Creates libvlc 4.0 OpenGL output callbacks bound to this surface's triple buffer.
    ///
    /// Note: For production Wayland/X11 multi-threaded GL rendering, supply a dedicated
    /// shared EGL/GLX context created against `area.context()` so libvlc's thread can
    /// render concurrently without touching GTK's main thread context.
    #[cfg(feature = "libvlc")]
    pub fn build_gl_callbacks(&self) -> player_core::GlCallbacks {
        let buffer = self.buffer.clone();
        let buffer_cleanup = self.buffer.clone();
        let buffer_update = self.buffer.clone();

        player_core::GlCallbacks {
            setup: Box::new(|| true),
            cleanup: Box::new(move || {
                if let Some((tex, fbo)) = buffer_cleanup.take_for_cleanup() {
                    unsafe {
                        let del_tex = load_symbol("glDeleteTextures");
                        let del_fbo = load_symbol("glDeleteFramebuffers");
                        if !del_tex.is_null() {
                            let f: unsafe extern "C" fn(i32, *const u32) =
                                std::mem::transmute(del_tex);
                            f(3, tex.as_ptr());
                        }
                        if !del_fbo.is_null() {
                            let f: unsafe extern "C" fn(i32, *const u32) =
                                std::mem::transmute(del_fbo);
                            f(3, fbo.as_ptr());
                        }
                    }
                }
            }),
            update_output: Box::new(move |width, height| unsafe {
                const GL_RGBA: i32 = 0x1908;
                const GL_UNSIGNED_BYTE: u32 = 0x1401;
                const GL_LINEAR: i32 = 0x2601;
                const GL_CLAMP_TO_EDGE: i32 = 0x812F;
                const GL_TEXTURE_WRAP_S: u32 = 0x2802;
                const GL_TEXTURE_WRAP_T: u32 = 0x2803;
                const GL_TEXTURE_MIN_FILTER: u32 = 0x2801;
                const GL_TEXTURE_MAG_FILTER: u32 = 0x2800;
                const GL_FRAMEBUFFER: u32 = 0x8D40;
                const GL_COLOR_ATTACHMENT0: u32 = 0x8CE0;
                const GL_FRAMEBUFFER_COMPLETE: u32 = 0x8CD5;

                let gen_tex = load_symbol("glGenTextures");
                let bind_tex = load_symbol("glBindTexture");
                let tex_img = load_symbol("glTexImage2D");
                let tex_param = load_symbol("glTexParameteri");
                let gen_fbo = load_symbol("glGenFramebuffers");
                let bind_fbo = load_symbol("glBindFramebuffer");
                let fbo_tex = load_symbol("glFramebufferTexture2D");
                let check_fbo = load_symbol("glCheckFramebufferStatus");

                if gen_tex.is_null()
                    || bind_tex.is_null()
                    || tex_img.is_null()
                    || tex_param.is_null()
                    || gen_fbo.is_null()
                    || bind_fbo.is_null()
                    || fbo_tex.is_null()
                    || check_fbo.is_null()
                {
                    return None;
                }

                let gen_tex: unsafe extern "C" fn(i32, *mut u32) = std::mem::transmute(gen_tex);
                let bind_tex: unsafe extern "C" fn(u32, u32) = std::mem::transmute(bind_tex);
                let tex_img: unsafe extern "C" fn(
                    u32,
                    i32,
                    i32,
                    i32,
                    i32,
                    i32,
                    u32,
                    u32,
                    *const c_void,
                ) = std::mem::transmute(tex_img);
                let tex_param: unsafe extern "C" fn(u32, u32, i32) = std::mem::transmute(tex_param);
                let gen_fbo: unsafe extern "C" fn(i32, *mut u32) = std::mem::transmute(gen_fbo);
                let bind_fbo: unsafe extern "C" fn(u32, u32) = std::mem::transmute(bind_fbo);
                let fbo_tex: unsafe extern "C" fn(u32, u32, u32, u32, i32) =
                    std::mem::transmute(fbo_tex);
                let check_fbo: unsafe extern "C" fn(u32) -> u32 = std::mem::transmute(check_fbo);

                let mut tex = [0u32; 3];
                let mut fbo = [0u32; 3];
                gen_tex(3, tex.as_mut_ptr());
                gen_fbo(3, fbo.as_mut_ptr());

                for i in 0..3 {
                    bind_tex(GL_TEXTURE_2D, tex[i]);
                    tex_img(
                        GL_TEXTURE_2D,
                        0,
                        GL_RGBA,
                        width as i32,
                        height as i32,
                        0,
                        GL_RGBA as u32,
                        GL_UNSIGNED_BYTE,
                        std::ptr::null(),
                    );
                    tex_param(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
                    tex_param(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
                    tex_param(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
                    tex_param(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);

                    bind_fbo(GL_FRAMEBUFFER, fbo[i]);
                    fbo_tex(
                        GL_FRAMEBUFFER,
                        GL_COLOR_ATTACHMENT0,
                        GL_TEXTURE_2D,
                        tex[i],
                        0,
                    );
                    if check_fbo(GL_FRAMEBUFFER) != GL_FRAMEBUFFER_COMPLETE {
                        return None;
                    }
                }
                bind_tex(GL_TEXTURE_2D, 0);
                Some(buffer_update.configure(width, height, tex, fbo))
            }),
            make_current: Box::new(|_enter| {
                // Dedicated shared EGL/GLX context hookup point (wired per display server).
                true
            }),
            get_proc_address: Box::new(|name| unsafe { load_symbol(name) }),
            bind_framebuffer: Box::new(|fbo| unsafe {
                const GL_FRAMEBUFFER: u32 = 0x8D40;
                let bind_fbo = load_symbol("glBindFramebuffer");
                if !bind_fbo.is_null() {
                    let f: unsafe extern "C" fn(u32, u32) = std::mem::transmute(bind_fbo);
                    f(GL_FRAMEBUFFER, fbo);
                }
            }),
            buffer,
        }
    }
}

unsafe fn compile_shader(fns: &GlFns, kind: u32, src: &str) -> u32 {
    let shader = (fns.glCreateShader)(kind);
    let c_src = CString::new(src).unwrap();
    let ptr = c_src.as_ptr();
    (fns.glShaderSource)(shader, 1, &ptr, std::ptr::null());
    (fns.glCompileShader)(shader);
    shader
}

/// Computes `(x, y, width, height)` fitting `(vw, vh)` inside `(cw, ch)` with letterboxing.
pub fn fit_rect(cw: i32, ch: i32, vw: i32, vh: i32) -> (i32, i32, i32, i32) {
    if cw <= 0 || ch <= 0 || vw <= 0 || vh <= 0 {
        return (0, 0, cw.max(0), ch.max(0));
    }
    let container_ar = cw as f64 / ch as f64;
    let video_ar = vw as f64 / vh as f64;
    if video_ar > container_ar {
        let draw_w = cw;
        let draw_h = ((cw as f64) / video_ar).round() as i32;
        let y = (ch - draw_h) / 2;
        (0, y, draw_w, draw_h)
    } else {
        let draw_h = ch;
        let draw_w = ((ch as f64) * video_ar).round() as i32;
        let x = (cw - draw_w) / 2;
        (x, 0, draw_w, draw_h)
    }
}
