//! OpenGL video presentation widget backed by `gtk::GLArea`, a real shared
//! EGL context, and `player_core::TripleBufferState`.
//!
//! Creates a dedicated `EGLContext` sharing GTK4's active context inside
//! `GtkGLArea::realize` so libvlc 4.0's render thread can safely create/draw
//! triple-buffered RGBA FBOs on Wayland and X11 without ever calling GL with
//! no current context.

use glib::prelude::*;
use gtk::prelude::*;
use player_core::{AspectRatio, TripleBufferState};
use std::cell::{Cell, RefCell};
use std::ffi::{c_char, c_int, c_uint, c_void, CStr, CString};
use std::path::PathBuf;
use std::ptr;
use std::rc::Rc;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

// EGL constants
const EGL_NO_DISPLAY: *mut c_void = ptr::null_mut();
const EGL_NO_CONTEXT: *mut c_void = ptr::null_mut();
const EGL_NO_SURFACE: *mut c_void = ptr::null_mut();
const EGL_TRUE: c_uint = 1;
const EGL_NONE: c_int = 0x3038;
const EGL_ALPHA_SIZE: c_int = 0x3021;
const EGL_BLUE_SIZE: c_int = 0x3022;
const EGL_GREEN_SIZE: c_int = 0x3023;
const EGL_RED_SIZE: c_int = 0x3024;
const EGL_CONFIG_ID: c_int = 0x3028;
const EGL_SURFACE_TYPE: c_int = 0x3033;
const EGL_PBUFFER_BIT: c_int = 0x0001;
const EGL_RENDERABLE_TYPE: c_int = 0x3040;
const EGL_OPENGL_ES2_BIT: c_int = 0x0004;
const EGL_OPENGL_BIT: c_int = 0x0008;
const EGL_OPENGL_ES3_BIT: c_int = 0x0040;
const EGL_EXTENSIONS: c_int = 0x3055;
const EGL_WIDTH: c_int = 0x3057;
const EGL_HEIGHT: c_int = 0x3056;
const EGL_CONTEXT_CLIENT_TYPE: c_int = 0x3097;
const EGL_CONTEXT_CLIENT_VERSION: c_int = 0x3098;
const EGL_CONTEXT_MAJOR_VERSION: c_int = 0x3098;
const EGL_CONTEXT_MINOR_VERSION: c_int = 0x30FB;
const EGL_CONTEXT_OPENGL_PROFILE_MASK: c_int = 0x30FD;
const EGL_CONTEXT_OPENGL_CORE_PROFILE_BIT: c_int = 0x0000_0001;
const EGL_OPENGL_ES_API: c_uint = 0x30A0;
const EGL_OPENGL_API: c_uint = 0x30A2;

#[allow(non_snake_case, dead_code)]
struct EglFns {
    eglGetCurrentDisplay: unsafe extern "C" fn() -> *mut c_void,
    eglGetCurrentContext: unsafe extern "C" fn() -> *mut c_void,
    eglQueryAPI: unsafe extern "C" fn() -> c_uint,
    eglBindAPI: unsafe extern "C" fn(c_uint) -> c_uint,
    eglQueryString: unsafe extern "C" fn(*mut c_void, c_int) -> *const c_char,
    eglQueryContext: unsafe extern "C" fn(*mut c_void, *mut c_void, c_int, *mut c_int) -> c_uint,
    eglChooseConfig:
        unsafe extern "C" fn(*mut c_void, *const c_int, *mut *mut c_void, c_int, *mut c_int) -> c_uint,
    eglCreateContext:
        unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void, *const c_int) -> *mut c_void,
    eglCreatePbufferSurface:
        unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_int) -> *mut c_void,
    eglMakeCurrent:
        unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void, *mut c_void) -> c_uint,
    eglDestroyContext: unsafe extern "C" fn(*mut c_void, *mut c_void) -> c_uint,
    eglDestroySurface: unsafe extern "C" fn(*mut c_void, *mut c_void) -> c_uint,
    eglGetProcAddress: unsafe extern "C" fn(*const c_char) -> *mut c_void,
    eglGetError: unsafe extern "C" fn() -> c_int,
}

unsafe fn dlopen_gl_lib(use_gles: bool) -> *mut c_void {
    let candidates: &[&str] = if use_gles {
        &["libGLESv2.so.2", "libGLESv2.so"]
    } else {
        &["libGL.so.1", "libGL.so"]
    };
    for name in candidates {
        if let Ok(c) = CString::new(*name) {
            let h = libc::dlopen(c.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL);
            if !h.is_null() {
                return h;
            }
        }
    }
    ptr::null_mut()
}

unsafe fn dlsym_lib(handle: *mut c_void, name: &str) -> *mut c_void {
    let Ok(c) = CString::new(name) else {
        return ptr::null_mut();
    };
    if !handle.is_null() {
        let p = libc::dlsym(handle, c.as_ptr());
        if !p.is_null() {
            return p;
        }
    }
    libc::dlsym(libc::RTLD_DEFAULT, c.as_ptr())
}

impl EglFns {
    unsafe fn load() -> Option<Self> {
        let lib_name = CString::new("libEGL.so.1").ok()?;
        let handle = libc::dlopen(lib_name.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL);
        let search = if handle.is_null() {
            libc::RTLD_DEFAULT
        } else {
            handle
        };
        macro_rules! sym {
            ($name:ident) => {{
                let p = dlsym_lib(search, stringify!($name));
                if p.is_null() {
                    tracing::error!("missing EGL symbol: {}", stringify!($name));
                    return None;
                }
                #[allow(clippy::missing_transmute_annotations)]
                std::mem::transmute(p)
            }};
        }
        Some(Self {
            eglGetCurrentDisplay: sym!(eglGetCurrentDisplay),
            eglGetCurrentContext: sym!(eglGetCurrentContext),
            eglQueryAPI: sym!(eglQueryAPI),
            eglBindAPI: sym!(eglBindAPI),
            eglQueryString: sym!(eglQueryString),
            eglQueryContext: sym!(eglQueryContext),
            eglChooseConfig: sym!(eglChooseConfig),
            eglCreateContext: sym!(eglCreateContext),
            eglCreatePbufferSurface: sym!(eglCreatePbufferSurface),
            eglMakeCurrent: sym!(eglMakeCurrent),
            eglDestroyContext: sym!(eglDestroyContext),
            eglDestroySurface: sym!(eglDestroySurface),
            eglGetProcAddress: sym!(eglGetProcAddress),
            eglGetError: sym!(eglGetError),
        })
    }
}

/// Shared EGL context owned specifically by libvlc 4.0's rendering thread.
struct SharedEglContext {
    egl: EglFns,
    display: *mut c_void,
    context: *mut c_void,
    surface: *mut c_void,
    gl_lib: *mut c_void,
    api: c_uint,
}

// SAFETY: EGLContext & EGLSurface are only bound/used on libvlc's single render
// thread after creation inside GtkGLArea::realize, and destroyed only on Drop.
unsafe impl Send for SharedEglContext {}
unsafe impl Sync for SharedEglContext {}

impl SharedEglContext {
    /// Must be called on the GTK main thread right after `area.make_current()`.
    unsafe fn create_from_current() -> Option<Self> {
        let egl = EglFns::load()?;
        let display = (egl.eglGetCurrentDisplay)();
        let share_ctx = (egl.eglGetCurrentContext)();
        if display == EGL_NO_DISPLAY || share_ctx == EGL_NO_CONTEXT {
            tracing::error!("EGL display or GTK context is not current in GtkGLArea::realize");
            return None;
        }

        let mut client_type: c_int = 0;
        let api = if (egl.eglQueryContext)(
            display,
            share_ctx,
            EGL_CONTEXT_CLIENT_TYPE,
            &mut client_type,
        ) == EGL_TRUE
            && (client_type as c_uint == EGL_OPENGL_ES_API
                || client_type as c_uint == EGL_OPENGL_API)
        {
            client_type as c_uint
        } else {
            (egl.eglQueryAPI)()
        };

        let ext_ptr = (egl.eglQueryString)(display, EGL_EXTENSIONS);
        let exts = if ext_ptr.is_null() {
            String::new()
        } else {
            CStr::from_ptr(ext_ptr).to_string_lossy().into_owned()
        };
        let has_no_config = exts.split_whitespace().any(|e| e == "EGL_KHR_no_config_context");
        let has_surfaceless = exts
            .split_whitespace()
            .any(|e| e == "EGL_KHR_surfaceless_context");

        let mut config_id: c_int = 0;
        let mut config: *mut c_void = ptr::null_mut();
        let mut num_cfg: c_int = 0;
        let mut config_mode = "config-id";

        if (egl.eglQueryContext)(display, share_ctx, EGL_CONFIG_ID, &mut config_id) == EGL_TRUE
            && config_id > 0
        {
            let cfg_attrs = [EGL_CONFIG_ID, config_id, EGL_NONE];
            let _ = (egl.eglChooseConfig)(display, cfg_attrs.as_ptr(), &mut config, 1, &mut num_cfg);
        }

        if config.is_null() || num_cfg < 1 {
            config = ptr::null_mut();
            if has_no_config {
                config_mode = "no-config";
            } else {
                let renderable = if api == EGL_OPENGL_ES_API {
                    EGL_OPENGL_ES3_BIT
                } else {
                    EGL_OPENGL_BIT
                };
                let fallback_attrs = [
                    EGL_SURFACE_TYPE,
                    EGL_PBUFFER_BIT,
                    EGL_RENDERABLE_TYPE,
                    renderable,
                    EGL_RED_SIZE,
                    8,
                    EGL_GREEN_SIZE,
                    8,
                    EGL_BLUE_SIZE,
                    8,
                    EGL_ALPHA_SIZE,
                    8,
                    EGL_NONE,
                ];
                let _ = (egl.eglChooseConfig)(
                    display,
                    fallback_attrs.as_ptr(),
                    &mut config,
                    1,
                    &mut num_cfg,
                );
                if (config.is_null() || num_cfg < 1) && api == EGL_OPENGL_ES_API {
                    let es2_attrs = [
                        EGL_SURFACE_TYPE,
                        EGL_PBUFFER_BIT,
                        EGL_RENDERABLE_TYPE,
                        EGL_OPENGL_ES2_BIT,
                        EGL_RED_SIZE,
                        8,
                        EGL_GREEN_SIZE,
                        8,
                        EGL_BLUE_SIZE,
                        8,
                        EGL_ALPHA_SIZE,
                        8,
                        EGL_NONE,
                    ];
                    let _ = (egl.eglChooseConfig)(
                        display,
                        es2_attrs.as_ptr(),
                        &mut config,
                        1,
                        &mut num_cfg,
                    );
                }
                if config.is_null() || num_cfg < 1 {
                    tracing::error!(
                        "failed to find matching EGLConfig (config_id={config_id}, no_config={has_no_config})"
                    );
                    return None;
                }
                config_mode = "fallback-config";
            }
        }

        let _ = (egl.eglBindAPI)(api);

        let context = if api == EGL_OPENGL_ES_API {
            let mut client_ver: c_int = 3;
            let _ = (egl.eglQueryContext)(
                display,
                share_ctx,
                EGL_CONTEXT_CLIENT_VERSION,
                &mut client_ver,
            );
            let mut c = EGL_NO_CONTEXT;
            if client_ver >= 3 {
                let es3 = [EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE];
                c = (egl.eglCreateContext)(display, config, share_ctx, es3.as_ptr());
            }
            if c == EGL_NO_CONTEXT {
                let es2 = [EGL_CONTEXT_CLIENT_VERSION, 2, EGL_NONE];
                c = (egl.eglCreateContext)(display, config, share_ctx, es2.as_ptr());
            }
            c
        } else {
            let gl33 = [
                EGL_CONTEXT_MAJOR_VERSION,
                3,
                EGL_CONTEXT_MINOR_VERSION,
                3,
                EGL_CONTEXT_OPENGL_PROFILE_MASK,
                EGL_CONTEXT_OPENGL_CORE_PROFILE_BIT,
                EGL_NONE,
            ];
            let mut c = (egl.eglCreateContext)(display, config, share_ctx, gl33.as_ptr());
            if c == EGL_NO_CONTEXT {
                let fallback = [EGL_NONE];
                c = (egl.eglCreateContext)(display, config, share_ctx, fallback.as_ptr());
            }
            c
        };

        if context == EGL_NO_CONTEXT {
            tracing::error!(
                "eglCreateContext failed for shared libvlc context (mode={config_mode}, err=0x{:x})",
                (egl.eglGetError)()
            );
            return None;
        }

        // Prefer a 1x1 pbuffer when a concrete EGLConfig is available; otherwise
        // rely on EGL_KHR_surfaceless_context (standard on GTK4/Mesa Wayland).
        let mut surface = EGL_NO_SURFACE;
        let mut surface_mode = "surfaceless";
        if !config.is_null() {
            let pb_attrs = [EGL_WIDTH, 1, EGL_HEIGHT, 1, EGL_NONE];
            surface = (egl.eglCreatePbufferSurface)(display, config, pb_attrs.as_ptr());
            if surface != EGL_NO_SURFACE {
                surface_mode = "pbuffer";
            } else if !has_surfaceless {
                tracing::error!(
                    "pbuffer creation failed (err=0x{:x}) and EGL_KHR_surfaceless_context is unavailable",
                    (egl.eglGetError)()
                );
                let _ = (egl.eglDestroyContext)(display, context);
                return None;
            } else {
                tracing::warn!(
                    "pbuffer creation returned EGL_NO_SURFACE (err=0x{:x}); using surfaceless",
                    (egl.eglGetError)()
                );
            }
        } else if !has_surfaceless {
            tracing::error!(
                "EGL_KHR_no_config_context active without EGL_KHR_surfaceless_context"
            );
            let _ = (egl.eglDestroyContext)(display, context);
            return None;
        }

        let gl_lib = dlopen_gl_lib(api == EGL_OPENGL_ES_API);

        tracing::info!(
            "Created shared EGL context for libvlc (api={}, config={config_mode}, surface={surface_mode})",
            if api == EGL_OPENGL_ES_API { "GLES" } else { "OpenGL" }
        );
        Some(Self {
            egl,
            display,
            context,
            surface,
            gl_lib,
            api,
        })
    }

    fn is_gles(&self) -> bool {
        self.api == EGL_OPENGL_ES_API
    }

    #[allow(dead_code)]
    fn make_current(&self, enter: bool) -> bool {
        unsafe {
            if enter {
                let _ = (self.egl.eglBindAPI)(self.api);
                let ok = (self.egl.eglMakeCurrent)(
                    self.display,
                    self.surface,
                    self.surface,
                    self.context,
                ) == EGL_TRUE;
                if !ok {
                    tracing::error!(
                        "eglMakeCurrent(true) failed (err=0x{:x})",
                        (self.egl.eglGetError)()
                    );
                }
                ok
            } else {
                (self.egl.eglMakeCurrent)(
                    self.display,
                    EGL_NO_SURFACE,
                    EGL_NO_SURFACE,
                    EGL_NO_CONTEXT,
                ) == EGL_TRUE
            }
        }
    }

    fn get_proc_address(&self, name: &str) -> *mut c_void {
        let Ok(c) = CString::new(name) else {
            return ptr::null_mut();
        };
        unsafe {
            let p = (self.egl.eglGetProcAddress)(c.as_ptr());
            if !p.is_null() {
                return p;
            }
            if !self.gl_lib.is_null() {
                let p = libc::dlsym(self.gl_lib, c.as_ptr());
                if !p.is_null() {
                    return p;
                }
            }
            libc::dlsym(libc::RTLD_DEFAULT, c.as_ptr())
        }
    }
}

impl Drop for SharedEglContext {
    fn drop(&mut self) {
        unsafe {
            if self.surface != EGL_NO_SURFACE {
                let _ = (self.egl.eglDestroySurface)(self.display, self.surface);
            }
            if self.context != EGL_NO_CONTEXT {
                let _ = (self.egl.eglDestroyContext)(self.display, self.context);
            }
            // Intentionally do not dlclose self.gl_lib; Mesa/NVIDIA drivers can
            // crash when unloaded while process threads still reference them.
        }
    }
}

struct SharedEglSlot {
    /// `None` = still waiting for realize; `Some(None)` = realize attempted and failed.
    ctx: Mutex<Option<Option<SharedEglContext>>>,
    ready: Condvar,
}

impl SharedEglSlot {
    fn new() -> Self {
        Self {
            ctx: Mutex::new(None),
            ready: Condvar::new(),
        }
    }

    fn set_result(&self, ctx: Option<SharedEglContext>) {
        if let Ok(mut guard) = self.ctx.lock() {
            *guard = Some(ctx);
            self.ready.notify_all();
        }
    }

    fn reset(&self) {
        if let Ok(mut guard) = self.ctx.lock() {
            *guard = None;
            self.ready.notify_all();
        }
    }

    #[allow(dead_code)]
    fn wait_ready(&self, timeout: Duration) -> bool {
        let Ok(guard) = self.ctx.lock() else {
            return false;
        };
        if let Some(opt) = guard.as_ref() {
            return opt.is_some();
        }
        let (guard, _) = self
            .ready
            .wait_timeout_while(guard, timeout, |c| c.is_none())
            .unwrap_or_else(|e| e.into_inner());
        guard.as_ref().and_then(|o| o.as_ref()).is_some()
    }
}

/// Lightweight runtime-loaded OpenGL functions for GTK's `GtkGLArea::render`.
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
    glGetShaderiv: unsafe extern "C" fn(u32, u32, *mut i32),
    glGetShaderInfoLog: unsafe extern "C" fn(u32, i32, *mut i32, *mut i8),
    glCreateProgram: unsafe extern "C" fn() -> u32,
    glAttachShader: unsafe extern "C" fn(u32, u32),
    glLinkProgram: unsafe extern "C" fn(u32),
    glGetProgramiv: unsafe extern "C" fn(u32, u32, *mut i32),
    glGetProgramInfoLog: unsafe extern "C" fn(u32, i32, *mut i32, *mut i8),
    glDeleteShader: unsafe extern "C" fn(u32),
    glGetUniformLocation: unsafe extern "C" fn(u32, *const i8) -> i32,
    glUniform1i: unsafe extern "C" fn(i32, i32),
    glGenVertexArrays: unsafe extern "C" fn(i32, *mut u32),
    glBindVertexArray: unsafe extern "C" fn(u32),
    glDrawArrays: unsafe extern "C" fn(u32, i32, i32),
    glDeleteProgram: unsafe extern "C" fn(u32),
    glDeleteVertexArrays: unsafe extern "C" fn(i32, *const u32),
    glGetIntegerv: unsafe extern "C" fn(u32, *mut i32),
    glGenFramebuffers: unsafe extern "C" fn(i32, *mut u32),
    glDeleteFramebuffers: unsafe extern "C" fn(i32, *const u32),
    glBindFramebuffer: unsafe extern "C" fn(u32, u32),
    glFramebufferTexture2D: unsafe extern "C" fn(u32, u32, u32, u32, i32),
    glPixelStorei: unsafe extern "C" fn(u32, i32),
    glReadPixels: unsafe extern "C" fn(i32, i32, i32, i32, u32, u32, *mut c_void),
}

unsafe fn load_gl_symbol(name: &str) -> *mut c_void {
    let Ok(c) = CString::new(name) else {
        return ptr::null_mut();
    };
    libc::dlsym(libc::RTLD_DEFAULT, c.as_ptr())
}

impl GlFns {
    unsafe fn load_with(lookup: &dyn Fn(&str) -> *mut c_void) -> Option<Self> {
        macro_rules! sym {
            ($name:ident) => {{
                let mut p = lookup(stringify!($name));
                if p.is_null() {
                    p = load_gl_symbol(stringify!($name));
                }
                if p.is_null() {
                    tracing::error!("missing GL symbol: {}", stringify!($name));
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
            glGetShaderiv: sym!(glGetShaderiv),
            glGetShaderInfoLog: sym!(glGetShaderInfoLog),
            glCreateProgram: sym!(glCreateProgram),
            glAttachShader: sym!(glAttachShader),
            glLinkProgram: sym!(glLinkProgram),
            glGetProgramiv: sym!(glGetProgramiv),
            glGetProgramInfoLog: sym!(glGetProgramInfoLog),
            glDeleteShader: sym!(glDeleteShader),
            glGetUniformLocation: sym!(glGetUniformLocation),
            glUniform1i: sym!(glUniform1i),
            glGenVertexArrays: sym!(glGenVertexArrays),
            glBindVertexArray: sym!(glBindVertexArray),
            glDrawArrays: sym!(glDrawArrays),
            glDeleteProgram: sym!(glDeleteProgram),
            glDeleteVertexArrays: sym!(glDeleteVertexArrays),
            glGetIntegerv: sym!(glGetIntegerv),
            glGenFramebuffers: sym!(glGenFramebuffers),
            glDeleteFramebuffers: sym!(glDeleteFramebuffers),
            glBindFramebuffer: sym!(glBindFramebuffer),
            glFramebufferTexture2D: sym!(glFramebufferTexture2D),
            glPixelStorei: sym!(glPixelStorei),
            glReadPixels: sym!(glReadPixels),
        })
    }
}

const GL_COLOR_BUFFER_BIT: u32 = 0x0000_4000;
const GL_TEXTURE_2D: u32 = 0x0DE1;
const GL_TEXTURE0: u32 = 0x84C0;
const GL_VERTEX_SHADER: u32 = 0x8B31;
const GL_FRAGMENT_SHADER: u32 = 0x8B30;
const GL_COMPILE_STATUS: u32 = 0x8B81;
const GL_LINK_STATUS: u32 = 0x8B82;
const GL_TRIANGLE_STRIP: u32 = 0x0005;

const VERT_SRC_GL33: &str = r#"#version 330 core
out vec2 v_uv;
void main() {
    vec2 pos = vec2(float(gl_VertexID & 1) * 2.0 - 1.0, float(gl_VertexID >> 1) * 2.0 - 1.0);
    v_uv = (pos + 1.0) * 0.5;
    gl_Position = vec4(pos, 0.0, 1.0);
}
"#;

const FRAG_SRC_GL33: &str = r#"#version 330 core
in vec2 v_uv;
out vec4 frag_color;
uniform sampler2D u_tex;
void main() {
    frag_color = texture(u_tex, v_uv);
}
"#;

const VERT_SRC_GLES3: &str = r#"#version 300 es
out vec2 v_uv;
void main() {
    vec2 pos = vec2(float(gl_VertexID & 1) * 2.0 - 1.0, float(gl_VertexID >> 1) * 2.0 - 1.0);
    v_uv = (pos + 1.0) * 0.5;
    gl_Position = vec4(pos, 0.0, 1.0);
}
"#;

const FRAG_SRC_GLES3: &str = r#"#version 300 es
precision mediump float;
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

type ScreenshotDoneCb = Box<dyn Fn(Result<PathBuf, String>)>;

struct PendingScreenshot {
    path: PathBuf,
    on_done: ScreenshotDoneCb,
}

#[derive(Clone)]
pub struct VideoSurface {
    area: gtk::GLArea,
    #[allow(dead_code)]
    buffer: TripleBufferState,
    #[allow(dead_code)]
    shared_egl: Arc<SharedEglSlot>,
    #[allow(dead_code)]
    is_gles: Rc<Cell<bool>>,
    realized: Rc<Cell<bool>>,
    aspect_ratio: Rc<Cell<AspectRatio>>,
    pending_screenshot: Rc<RefCell<Option<PendingScreenshot>>>,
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
        area.set_allowed_apis(gtk::gdk::GLAPI::GL | gtk::gdk::GLAPI::GLES);
        area.add_css_class("video-stage");

        let buffer = TripleBufferState::new();
        let shared_egl = Arc::new(SharedEglSlot::new());
        let is_gles = Rc::new(Cell::new(false));
        let realized = Rc::new(Cell::new(false));
        let aspect_ratio = Rc::new(Cell::new(AspectRatio::Default));
        let pending_screenshot: Rc<RefCell<Option<PendingScreenshot>>> = Rc::new(RefCell::new(None));
        let renderer = Rc::new(RefCell::new(RendererState::default()));

        {
            use std::sync::atomic::{AtomicBool, Ordering};
            let dirty = Arc::new(AtomicBool::new(false));
            let dirty_cb = dirty.clone();
            buffer.set_frame_ready_callback(move || {
                dirty_cb.store(true, Ordering::Release);
            });
            let weak_area = area.downgrade();
            glib::timeout_add_local(Duration::from_millis(8), move || {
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
            let shared_egl = shared_egl.clone();
            let is_gles = is_gles.clone();
            let realized = realized.clone();
            area.connect_realize(move |area| {
                area.make_current();
                if let Some(err) = area.error() {
                    tracing::error!("GtkGLArea realize error: {err}");
                    return;
                }
                let egl_ctx = unsafe { SharedEglContext::create_from_current() };
                let use_gles = egl_ctx.as_ref().map(|c| c.is_gles()).unwrap_or_else(|| {
                    area.context()
                        .map(|c| c.api().contains(gtk::gdk::GLAPI::GLES))
                        .unwrap_or(false)
                });
                is_gles.set(use_gles);
                let gl_lib = unsafe { dlopen_gl_lib(use_gles) };

                let lookup = |name: &str| {
                    if let Some(c) = egl_ctx.as_ref() {
                        return c.get_proc_address(name);
                    }
                    unsafe { dlsym_lib(gl_lib, name) }
                };

                unsafe {
                    if let Some(fns) = GlFns::load_with(&lookup) {
                        let (vs_src, fs_src) = if use_gles {
                            (VERT_SRC_GLES3, FRAG_SRC_GLES3)
                        } else {
                            (VERT_SRC_GL33, FRAG_SRC_GL33)
                        };
                        let vs = compile_shader(&fns, GL_VERTEX_SHADER, vs_src);
                        let fs = compile_shader(&fns, GL_FRAGMENT_SHADER, fs_src);
                        let program = (fns.glCreateProgram)();
                        (fns.glAttachShader)(program, vs);
                        (fns.glAttachShader)(program, fs);
                        (fns.glLinkProgram)(program);
                        let mut linked: i32 = 0;
                        (fns.glGetProgramiv)(program, GL_LINK_STATUS, &mut linked);
                        if linked == 0 {
                            let mut buf = vec![0u8; 512];
                            let mut len: i32 = 0;
                            (fns.glGetProgramInfoLog)(
                                program,
                                buf.len() as i32,
                                &mut len,
                                buf.as_mut_ptr() as *mut i8,
                            );
                            let msg = CStr::from_bytes_until_nul(&buf)
                                .map(|s| s.to_string_lossy().into_owned())
                                .unwrap_or_else(|_| {
                                    String::from_utf8_lossy(&buf[..len.max(0) as usize]).into_owned()
                                });
                            tracing::error!("GL program link error: {msg}");
                        }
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

                shared_egl.set_result(egl_ctx);
                realized.set(true);
            });
        }

        {
            let renderer = renderer.clone();
            let shared_egl = shared_egl.clone();
            let realized = realized.clone();
            area.connect_unrealize(move |area| {
                realized.set(false);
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
                shared_egl.reset();
            });
        }

        {
            let buffer = buffer.clone();
            let renderer = renderer.clone();
            let aspect_ratio = aspect_ratio.clone();
            let pending_screenshot = pending_screenshot.clone();
            area.connect_render(move |area, _ctx| {
                let scale = area.scale_factor().max(1);
                let w = (area.width() * scale).max(1);
                let h = (area.height() * scale).max(1);

                let st = renderer.borrow();
                let Some(fns) = &st.fns else {
                    if let Some(req) = pending_screenshot.borrow_mut().take() {
                        (req.on_done)(Err("Video renderer is not ready yet".into()));
                    }
                    return glib::Propagation::Stop;
                };

                unsafe {
                    (fns.glClearColor)(0.035, 0.035, 0.043, 1.0); // #09090b
                    (fns.glClear)(GL_COLOR_BUFFER_BIT);

                    if let Some((tex, vw, vh)) = buffer.display_texture() {
                        // Crash-proof GPU screenshot readback directly from the displayed texture.
                        if let Some(req) = pending_screenshot.borrow_mut().take() {
                            let result = readback_texture_to_png(fns, tex, vw as i32, vh as i32, &req.path);
                            (req.on_done)(result);
                        }

                        let (vx, vy, draw_w, draw_h) =
                            fit_rect_with_aspect(w, h, vw as i32, vh as i32, aspect_ratio.get());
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
                    } else if let Some(req) = pending_screenshot.borrow_mut().take() {
                        (req.on_done)(Err("No video frame is currently displayed".into()));
                    }
                }

                glib::Propagation::Stop
            });
        }

        Self {
            area,
            buffer,
            shared_egl,
            is_gles,
            realized,
            aspect_ratio,
            pending_screenshot,
        }
    }

    pub fn set_aspect_ratio(&self, ratio: AspectRatio) {
        self.aspect_ratio.set(ratio);
        self.area.queue_render();
    }

    pub fn request_screenshot<F>(&self, path: PathBuf, on_done: F)
    where
        F: Fn(Result<PathBuf, String>) + 'static,
    {
        *self.pending_screenshot.borrow_mut() = Some(PendingScreenshot {
            path,
            on_done: Box::new(on_done),
        });
        self.area.queue_render();
    }

    pub fn widget(&self) -> &gtk::GLArea {
        &self.area
    }

    pub fn is_realized(&self) -> bool {
        self.realized.get()
    }

    #[allow(dead_code)]
    pub fn buffer(&self) -> &TripleBufferState {
        &self.buffer
    }

    /// Creates libvlc 4.0 OpenGL/GLES2 output callbacks bound to the real shared EGL context.
    #[cfg(feature = "libvlc")]
    pub fn build_gl_callbacks(&self) -> player_core::GlCallbacks {
        let buffer = self.buffer.clone();
        let buffer_cleanup = self.buffer.clone();
        let buffer_update = self.buffer.clone();

        let egl_setup = self.shared_egl.clone();
        let egl_cleanup = self.shared_egl.clone();
        let egl_update = self.shared_egl.clone();
        let egl_make = self.shared_egl.clone();
        let egl_proc = self.shared_egl.clone();
        let egl_bind = self.shared_egl.clone();
        let egl_flush = self.shared_egl.clone();
        let cached_flush = Arc::new(std::sync::atomic::AtomicPtr::<c_void>::new(ptr::null_mut()));

        let proc_lookup = move |egl: &SharedEglSlot, name: &str| -> *mut c_void {
            if let Ok(guard) = egl.ctx.lock() {
                if let Some(Some(ctx)) = guard.as_ref() {
                    return ctx.get_proc_address(name);
                }
            }
            unsafe { load_gl_symbol(name) }
        };

        let cleanup_fn = move |buf: &TripleBufferState, egl: &SharedEglSlot| {
            if let Some((tex, fbo)) = buf.take_for_cleanup() {
                unsafe {
                    let del_tex = proc_lookup(egl, "glDeleteTextures");
                    let del_fbo = proc_lookup(egl, "glDeleteFramebuffers");
                    if !del_tex.is_null() {
                        #[allow(clippy::missing_transmute_annotations)]
                        let f: unsafe extern "C" fn(i32, *const u32) = std::mem::transmute(del_tex);
                        f(3, tex.as_ptr());
                    }
                    if !del_fbo.is_null() {
                        #[allow(clippy::missing_transmute_annotations)]
                        let f: unsafe extern "C" fn(i32, *const u32) = std::mem::transmute(del_fbo);
                        f(3, fbo.as_ptr());
                    }
                }
            }
        };

        player_core::GlCallbacks {
            use_gles: self.is_gles.get(),
            setup: Box::new(move || {
                let ok = egl_setup.wait_ready(Duration::from_secs(3));
                if !ok {
                    tracing::error!("libvlc GL setup timed out waiting for shared EGL context");
                }
                ok
            }),
            cleanup: Box::new(move || cleanup_fn(&buffer_cleanup, &egl_cleanup)),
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

                // Release any previous resolution textures cleanly first.
                cleanup_fn(&buffer_update, &egl_update);

                let gen_tex = proc_lookup(&egl_update, "glGenTextures");
                let bind_tex = proc_lookup(&egl_update, "glBindTexture");
                let tex_img = proc_lookup(&egl_update, "glTexImage2D");
                let tex_param = proc_lookup(&egl_update, "glTexParameteri");
                let gen_fbo = proc_lookup(&egl_update, "glGenFramebuffers");
                let bind_fbo = proc_lookup(&egl_update, "glBindFramebuffer");
                let fbo_tex = proc_lookup(&egl_update, "glFramebufferTexture2D");
                let check_fbo = proc_lookup(&egl_update, "glCheckFramebufferStatus");

                if gen_tex.is_null()
                    || bind_tex.is_null()
                    || tex_img.is_null()
                    || tex_param.is_null()
                    || gen_fbo.is_null()
                    || bind_fbo.is_null()
                    || fbo_tex.is_null()
                    || check_fbo.is_null()
                {
                    tracing::error!("missing GL FBO symbols during libvlc update_output");
                    return None;
                }

                #[allow(clippy::missing_transmute_annotations)]
                let gen_tex: unsafe extern "C" fn(i32, *mut u32) = std::mem::transmute(gen_tex);
                #[allow(clippy::missing_transmute_annotations)]
                let bind_tex: unsafe extern "C" fn(u32, u32) = std::mem::transmute(bind_tex);
                #[allow(clippy::missing_transmute_annotations)]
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
                #[allow(clippy::missing_transmute_annotations)]
                let tex_param: unsafe extern "C" fn(u32, u32, i32) = std::mem::transmute(tex_param);
                #[allow(clippy::missing_transmute_annotations)]
                let gen_fbo: unsafe extern "C" fn(i32, *mut u32) = std::mem::transmute(gen_fbo);
                #[allow(clippy::missing_transmute_annotations)]
                let bind_fbo: unsafe extern "C" fn(u32, u32) = std::mem::transmute(bind_fbo);
                #[allow(clippy::missing_transmute_annotations)]
                let fbo_tex: unsafe extern "C" fn(u32, u32, u32, u32, i32) =
                    std::mem::transmute(fbo_tex);
                #[allow(clippy::missing_transmute_annotations)]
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
                        ptr::null(),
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
                    let status = check_fbo(GL_FRAMEBUFFER);
                    if status != GL_FRAMEBUFFER_COMPLETE {
                        tracing::error!("incomplete FBO for libvlc output: 0x{status:x}");
                        return None;
                    }
                }
                bind_tex(GL_TEXTURE_2D, 0);
                tracing::info!("libvlc update_output: {width}x{height} fbos={fbo:?} tex={tex:?}");
                Some(buffer_update.configure(width, height, tex, fbo))
            }),
            make_current: Box::new(move |enter| {
                let Ok(guard) = egl_make.ctx.lock() else {
                    return false;
                };
                match guard.as_ref().and_then(|o| o.as_ref()) {
                    Some(ctx) => ctx.make_current(enter),
                    None => !enter,
                }
            }),
            get_proc_address: Box::new(move |name| proc_lookup(&egl_proc, name)),
            bind_framebuffer: Box::new(move |fbo| unsafe {
                const GL_FRAMEBUFFER: u32 = 0x8D40;
                let bind_fbo = proc_lookup(&egl_bind, "glBindFramebuffer");
                if !bind_fbo.is_null() {
                    #[allow(clippy::missing_transmute_annotations)]
                    let f: unsafe extern "C" fn(u32, u32) = std::mem::transmute(bind_fbo);
                    f(GL_FRAMEBUFFER, fbo);
                }
            }),
            flush: Box::new(move || unsafe {
                use std::sync::atomic::Ordering;
                let mut p = cached_flush.load(Ordering::Acquire);
                if p.is_null() {
                    p = proc_lookup(&egl_flush, "glFlush");
                    if !p.is_null() {
                        cached_flush.store(p, Ordering::Release);
                    }
                }
                if !p.is_null() {
                    #[allow(clippy::missing_transmute_annotations)]
                    let f: unsafe extern "C" fn() = std::mem::transmute(p);
                    f();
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
    (fns.glShaderSource)(shader, 1, &ptr, ptr::null());
    (fns.glCompileShader)(shader);
    let mut ok: i32 = 0;
    (fns.glGetShaderiv)(shader, GL_COMPILE_STATUS, &mut ok);
    if ok == 0 {
        let mut buf = vec![0u8; 512];
        let mut len: i32 = 0;
        (fns.glGetShaderInfoLog)(shader, buf.len() as i32, &mut len, buf.as_mut_ptr() as *mut i8);
        let msg = CStr::from_bytes_until_nul(&buf)
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|_| String::from_utf8_lossy(&buf[..len.max(0) as usize]).into_owned());
        tracing::error!("GL shader compile error: {msg}");
    }
    shader
}

/// Reads a GL RGBA texture into a top-down PNG file without touching libvlc's snapshot code.
unsafe fn readback_texture_to_png(
    fns: &GlFns,
    tex: u32,
    vw: i32,
    vh: i32,
    path: &std::path::Path,
) -> Result<PathBuf, String> {
    const GL_FRAMEBUFFER_BINDING: u32 = 0x8CA6;
    const GL_FRAMEBUFFER: u32 = 0x8D40;
    const GL_COLOR_ATTACHMENT0: u32 = 0x8CE0;
    const GL_PACK_ALIGNMENT: u32 = 0x0D05;
    const GL_RGBA: u32 = 0x1908;
    const GL_UNSIGNED_BYTE: u32 = 0x1401;

    if vw <= 0 || vh <= 0 {
        return Err("Invalid video frame dimensions".into());
    }
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    let mut prev_fbo: i32 = 0;
    let mut prev_align: i32 = 4;
    (fns.glGetIntegerv)(GL_FRAMEBUFFER_BINDING, &mut prev_fbo);
    (fns.glGetIntegerv)(GL_PACK_ALIGNMENT, &mut prev_align);

    let mut tmp_fbo: u32 = 0;
    (fns.glGenFramebuffers)(1, &mut tmp_fbo);
    (fns.glBindFramebuffer)(GL_FRAMEBUFFER, tmp_fbo);
    (fns.glFramebufferTexture2D)(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);

    let row_bytes = (vw as usize) * 4;
    let total = row_bytes * (vh as usize);
    let mut raw = vec![0u8; total];
    (fns.glPixelStorei)(GL_PACK_ALIGNMENT, 1);
    (fns.glReadPixels)(
        0,
        0,
        vw,
        vh,
        GL_RGBA,
        GL_UNSIGNED_BYTE,
        raw.as_mut_ptr() as *mut c_void,
    );

    (fns.glPixelStorei)(GL_PACK_ALIGNMENT, prev_align);
    (fns.glBindFramebuffer)(GL_FRAMEBUFFER, prev_fbo as u32);
    (fns.glDeleteFramebuffers)(1, &tmp_fbo);

    // GL textures have origin at bottom-left; PNG expects top-left.
    let mut flipped = vec![0u8; total];
    for y in 0..(vh as usize) {
        let src_start = ((vh as usize) - 1 - y) * row_bytes;
        let dst_start = y * row_bytes;
        flipped[dst_start..dst_start + row_bytes]
            .copy_from_slice(&raw[src_start..src_start + row_bytes]);
    }

    let bytes = glib::Bytes::from_owned(flipped);
    let texture = gtk::gdk::MemoryTexture::new(
        vw,
        vh,
        gtk::gdk::MemoryFormat::R8g8b8a8,
        &bytes,
        row_bytes,
    );
    texture
        .save_to_png(path)
        .map_err(|e| format!("Failed to save PNG: {e}"))?;
    Ok(path.to_path_buf())
}

/// Computes `(x, y, width, height)` fitting or filling `(vw, vh)` inside `(cw, ch)`
/// according to the selected `AspectRatio` mode.
pub fn fit_rect_with_aspect(
    cw: i32,
    ch: i32,
    vw: i32,
    vh: i32,
    mode: AspectRatio,
) -> (i32, i32, i32, i32) {
    if cw <= 0 || ch <= 0 || vw <= 0 || vh <= 0 {
        return (0, 0, cw.max(0), ch.max(0));
    }
    let container_ar = cw as f64 / ch as f64;
    let video_ar = mode.target_ratio().unwrap_or(vw as f64 / vh as f64);

    if mode.is_fill() {
        // Cover the entire container symmetrically (cropping edges cleanly).
        if video_ar > container_ar {
            let draw_h = ch;
            let draw_w = ((ch as f64) * video_ar).round() as i32;
            let x = (cw - draw_w) / 2;
            (x, 0, draw_w, draw_h)
        } else {
            let draw_w = cw;
            let draw_h = ((cw as f64) / video_ar).round() as i32;
            let y = (ch - draw_h) / 2;
            (0, y, draw_w, draw_h)
        }
    } else if video_ar > container_ar {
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
