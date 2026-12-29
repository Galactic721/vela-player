//! Thread-safe triple-buffered OpenGL texture state shared between libvlc 4.0's
//! rendering thread (`libvlc_video_set_output_callbacks`) and GTK4's `GtkGLArea`.

use std::sync::{Arc, Mutex};

struct Inner {
    width: u32,
    height: u32,
    tex_ids: [u32; 3],
    fbo_ids: [u32; 3],
    idx_render: usize,
    idx_swap: usize,
    idx_display: usize,
    updated: bool,
    on_frame_ready: Option<Arc<dyn Fn() + Send + Sync>>,
}

/// Coordinates triple-buffered FBO texture indices safely across threads.
#[derive(Clone, Debug)]
pub struct TripleBufferState {
    inner: Arc<Mutex<Inner>>,
}

impl std::fmt::Debug for Inner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Inner")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("tex_ids", &self.tex_ids)
            .field("idx_render", &self.idx_render)
            .field("idx_swap", &self.idx_swap)
            .field("idx_display", &self.idx_display)
            .field("updated", &self.updated)
            .finish()
    }
}

impl Default for TripleBufferState {
    fn default() -> Self {
        Self::new()
    }
}

impl TripleBufferState {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(Inner {
                width: 0,
                height: 0,
                tex_ids: [0; 3],
                fbo_ids: [0; 3],
                idx_render: 0,
                idx_swap: 1,
                idx_display: 2,
                updated: false,
                on_frame_ready: None,
            })),
        }
    }

    pub fn set_frame_ready_callback<F>(&self, cb: F)
    where
        F: Fn() + Send + Sync + 'static,
    {
        if let Ok(mut inner) = self.inner.lock() {
            inner.on_frame_ready = Some(Arc::new(cb));
        }
    }

    pub fn configure(&self, width: u32, height: u32, tex_ids: [u32; 3], fbo_ids: [u32; 3]) -> u32 {
        let mut inner = self.inner.lock().expect("triple buffer poisoned");
        inner.width = width;
        inner.height = height;
        inner.tex_ids = tex_ids;
        inner.fbo_ids = fbo_ids;
        inner.idx_render = 0;
        inner.idx_swap = 1;
        inner.idx_display = 2;
        inner.updated = false;
        inner.fbo_ids[inner.idx_render]
    }

    pub fn take_for_cleanup(&self) -> Option<([u32; 3], [u32; 3])> {
        let mut inner = self.inner.lock().expect("triple buffer poisoned");
        if inner.width == 0 && inner.height == 0 {
            return None;
        }
        let tex = inner.tex_ids;
        let fbo = inner.fbo_ids;
        inner.width = 0;
        inner.height = 0;
        inner.tex_ids = [0; 3];
        inner.fbo_ids = [0; 3];
        inner.updated = false;
        Some((tex, fbo))
    }

    /// Called by libvlc's `swap_cb` after rendering into the active render FBO.
    /// Returns the next FBO id libvlc should bind for the following frame.
    pub fn swap_render_buffer(&self) -> u32 {
        let (next_fbo, cb) = {
            let mut inner = self.inner.lock().expect("triple buffer poisoned");
            inner.updated = true;
            let r = inner.idx_render;
            let s = inner.idx_swap;
            inner.idx_render = s;
            inner.idx_swap = r;
            (inner.fbo_ids[inner.idx_render], inner.on_frame_ready.clone())
        };
        if let Some(notify) = cb {
            notify();
        }
        next_fbo
    }

    /// Called by GTK's `GtkGLArea::render` to retrieve the latest completed texture.
    pub fn display_texture(&self) -> Option<(u32, u32, u32)> {
        let mut inner = self.inner.lock().expect("triple buffer poisoned");
        if inner.width == 0 || inner.height == 0 {
            return None;
        }
        if inner.updated {
            let s = inner.idx_swap;
            let d = inner.idx_display;
            inner.idx_swap = d;
            inner.idx_display = s;
            inner.updated = false;
        }
        let tex = inner.tex_ids[inner.idx_display];
        if tex == 0 {
            None
        } else {
            Some((tex, inner.width, inner.height))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swaps_without_dropping_active_display_slot() {
        let tb = TripleBufferState::new();
        assert_eq!(tb.configure(1920, 1080, [10, 20, 30], [100, 200, 300]), 100);
        // Frame 1 rendered into slot 0 (tex 10) -> swap -> render moves to slot 1 (fbo 200)
        assert_eq!(tb.swap_render_buffer(), 200);
        let (tex, w, h) = tb.display_texture().unwrap();
        assert_eq!((tex, w, h), (10, 1920, 1080));
        // Frame 2 rendered into slot 1 (tex 20) -> swap -> display gets 20
        assert_eq!(tb.swap_render_buffer(), 300);
        assert_eq!(tb.display_texture().unwrap().0, 20);
    }
}
