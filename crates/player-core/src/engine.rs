#[cfg(feature = "libvlc")]
use crate::gl::TripleBufferState;
use crate::types::{AspectRatio, PlayerError, PlayerEvent, PlaybackState, TrackInfo, TrackKind};
use std::sync::mpsc::Sender;

/// Optional host-provided OpenGL callback hooks invoked on libvlc's rendering thread.
///
/// The GTK4 `GtkGLArea` widget supplies `make_current` / `get_proc_address` /
/// framebuffer allocation closures backed by its shared EGL/GL context.
#[cfg(feature = "libvlc")]
pub struct GlCallbacks {
    pub use_gles: bool,
    pub setup: Box<dyn Fn() -> bool + Send>,
    pub cleanup: Box<dyn Fn() + Send>,
    pub update_output: Box<dyn Fn(u32, u32) -> Option<u32> + Send>,
    pub make_current: Box<dyn Fn(bool) -> bool + Send>,
    pub get_proc_address: Box<dyn Fn(&str) -> *mut libc::c_void + Send>,
    pub bind_framebuffer: Box<dyn Fn(u32) + Send>,
    pub flush: Box<dyn Fn() + Send>,
    pub buffer: TripleBufferState,
}

#[cfg(feature = "libvlc")]
mod imp {
    use super::*;
    use libc::{c_char, c_double, c_float, c_void};
    use libvlc_sys::*;
    use std::ffi::{CStr, CString};
    use std::ptr;

    struct CallbackContext {
        tx: Sender<PlayerEvent>,
    }

    unsafe extern "C" fn on_state_changed(opaque: *mut c_void, state: libvlc_state_t) {
        let ctx = &*(opaque as *const CallbackContext);
        let mapped = match state {
            libvlc_state_t::libvlc_NothingSpecial => PlaybackState::Idle,
            libvlc_state_t::libvlc_Opening => PlaybackState::Opening,
            libvlc_state_t::libvlc_Playing => PlaybackState::Playing,
            libvlc_state_t::libvlc_Paused => PlaybackState::Paused,
            libvlc_state_t::libvlc_Stopped | libvlc_state_t::libvlc_Stopping => {
                PlaybackState::Stopped
            }
            libvlc_state_t::libvlc_Error => PlaybackState::Error,
        };
        let _ = ctx.tx.send(PlayerEvent::StateChanged(mapped));
    }

    unsafe extern "C" fn on_media_stopping(
        opaque: *mut c_void,
        _media: *mut libvlc_media_t,
        reason: libvlc_stopping_reason_t,
    ) {
        let ctx = &*(opaque as *const CallbackContext);
        match reason {
            libvlc_stopping_reason_t::libvlc_stopping_reason_eos => {
                let _ = ctx.tx.send(PlayerEvent::EndOfStream);
            }
            libvlc_stopping_reason_t::libvlc_stopping_reason_error => {
                let _ = ctx.tx.send(PlayerEvent::ErrorOccurred);
            }
            libvlc_stopping_reason_t::libvlc_stopping_reason_user => {}
        }
    }

    unsafe extern "C" fn on_position_changed(
        opaque: *mut c_void,
        time: libvlc_time_t,
        pos: c_double,
    ) {
        let ctx = &*(opaque as *const CallbackContext);
        let _ = ctx.tx.send(PlayerEvent::PositionChanged {
            time_us: time,
            position: pos,
        });
    }

    unsafe extern "C" fn on_length_changed(opaque: *mut c_void, length: libvlc_time_t) {
        let ctx = &*(opaque as *const CallbackContext);
        let _ = ctx.tx.send(PlayerEvent::LengthChanged(length));
    }

    unsafe extern "C" fn on_buffering_changed(opaque: *mut c_void, buffering: c_float) {
        let ctx = &*(opaque as *const CallbackContext);
        let _ = ctx.tx.send(PlayerEvent::BufferingChanged(buffering));
    }

    unsafe extern "C" fn on_rate_changed(opaque: *mut c_void, rate: c_float) {
        let ctx = &*(opaque as *const CallbackContext);
        let _ = ctx.tx.send(PlayerEvent::RateChanged(rate));
    }

    unsafe extern "C" fn on_track_list_changed(
        opaque: *mut c_void,
        _action: libvlc_list_action_t,
        _kind: libvlc_track_type_t,
        _id: *const c_char,
    ) {
        let ctx = &*(opaque as *const CallbackContext);
        let _ = ctx.tx.send(PlayerEvent::TracksChanged);
    }

    unsafe extern "C" fn on_track_selection_changed(
        opaque: *mut c_void,
        _kind: libvlc_track_type_t,
        _unselected: *const c_char,
        _selected: *const c_char,
    ) {
        let ctx = &*(opaque as *const CallbackContext);
        let _ = ctx.tx.send(PlayerEvent::TracksChanged);
    }

    unsafe extern "C" fn on_volume_changed(opaque: *mut c_void, volume: c_float) {
        let ctx = &*(opaque as *const CallbackContext);
        let _ = ctx.tx.send(PlayerEvent::VolumeChanged(volume));
    }

    unsafe extern "C" fn on_mute_changed(opaque: *mut c_void, muted: bool) {
        let ctx = &*(opaque as *const CallbackContext);
        let _ = ctx.tx.send(PlayerEvent::MuteChanged(muted));
    }

    unsafe extern "C" fn on_screenshot_taken(opaque: *mut c_void, path: *const c_char) {
        let ctx = &*(opaque as *const CallbackContext);
        if !path.is_null() {
            let p = CStr::from_ptr(path).to_string_lossy().into_owned();
            let _ = ctx.tx.send(PlayerEvent::ScreenshotTaken(p));
        }
    }

    // --- OpenGL output callback trampolines ---
    unsafe extern "C" fn gl_setup(
        opaque: *mut *mut c_void,
        _cfg: *const libvlc_video_setup_device_cfg_t,
        _out: *mut libvlc_video_setup_device_info_t,
    ) -> bool {
        let gl = &*(*opaque as *const GlCallbacks);
        (gl.setup)()
    }

    unsafe extern "C" fn gl_cleanup(opaque: *mut c_void) {
        let gl = &*(opaque as *const GlCallbacks);
        (gl.cleanup)();
    }

    unsafe extern "C" fn gl_update_output(
        opaque: *mut c_void,
        cfg: *const libvlc_video_render_cfg_t,
        output: *mut libvlc_video_output_cfg_t,
    ) -> bool {
        let gl = &*(opaque as *const GlCallbacks);
        let cfg = &*cfg;
        let out = &mut *output;
        let Some(fbo) = (gl.update_output)(cfg.width, cfg.height) else {
            return false;
        };
        (gl.bind_framebuffer)(fbo);
        const GL_RGBA: libc::c_int = 0x1908;
        out.u.opengl_format = GL_RGBA;
        out.full_range = true;
        out.colorspace = libvlc_video_color_space_t::libvlc_video_colorspace_BT709;
        out.primaries = libvlc_video_color_primaries_t::libvlc_video_primaries_BT709;
        out.transfer = libvlc_video_transfer_func_t::libvlc_video_transfer_func_SRGB;
        out.orientation = libvlc_video_orient_t::libvlc_video_orient_top_left;
        true
    }

    unsafe extern "C" fn gl_swap(opaque: *mut c_void) {
        let gl = &*(opaque as *const GlCallbacks);
        (gl.flush)();
        let next_fbo = gl.buffer.swap_render_buffer();
        (gl.bind_framebuffer)(next_fbo);
    }

    unsafe extern "C" fn gl_make_current(opaque: *mut c_void, enter: bool) -> bool {
        let gl = &*(opaque as *const GlCallbacks);
        (gl.make_current)(enter)
    }

    unsafe extern "C" fn gl_get_proc_address(
        opaque: *mut c_void,
        fct_name: *const c_char,
    ) -> *mut c_void {
        if fct_name.is_null() {
            return ptr::null_mut();
        }
        let gl = &*(opaque as *const GlCallbacks);
        let name = CStr::from_ptr(fct_name).to_string_lossy();
        (gl.get_proc_address)(&name)
    }

    pub struct PlayerEngine {
        instance: *mut libvlc_instance_t,
        player: *mut libvlc_media_player_t,
        // Kept pinned & alive until after `libvlc_media_player_release`.
        _cbs: Box<libvlc_media_player_cbs>,
        _cb_ctx: Box<CallbackContext>,
        _gl_cbs: Option<Box<GlCallbacks>>,
    }

    impl PlayerEngine {
        pub fn new(hardware_decoding: bool, tx: Sender<PlayerEvent>) -> Result<Self, PlayerError> {
            let mut args: Vec<CString> = vec![
                CString::new("--no-video-title-show").unwrap(),
                CString::new("--no-stats").unwrap(),
                CString::new("--no-osd").unwrap(),
                // Prefer PulseAudio (works seamlessly on PipeWire-Pulse in Flatpak with
                // ~120ms latency for instant volume/speed response), falling back to ALSA.
                CString::new("--aout=pulse,alsa").unwrap(),
                // Generous demuxer caching prevents starvation on high-bitrate 10-bit
                // HEVC MKVs and audio track switches (AC-3 <-> HE-AAC).
                CString::new("--file-caching=1000").unwrap(),
                CString::new("--network-caching=1500").unwrap(),
            ];
            if hardware_decoding {
                // Single-threaded dispatch with VA-API avoids Intel iHD + FFmpeg
                // frame-threading POC races and dropped reference frames on 10-bit HEVC.
                args.push(CString::new("--avcodec-threads=1").unwrap());
            } else {
                // VLC 4.0 replaced `--avcodec-hw=none` with `--dec-dev=none`.
                args.push(CString::new("--dec-dev=none").unwrap());
            }
            let arg_ptrs: Vec<*const c_char> = args.iter().map(|s| s.as_ptr()).collect();

            let instance = unsafe { libvlc_new(arg_ptrs.len() as libc::c_int, arg_ptrs.as_ptr()) };
            if instance.is_null() {
                return Err(PlayerError::InitFailed);
            }

            let cbs = Box::new(libvlc_media_player_cbs {
                version: 0,
                on_state_changed: Some(on_state_changed),
                on_media_stopping: Some(on_media_stopping),
                on_position_changed: Some(on_position_changed),
                on_length_changed: Some(on_length_changed),
                on_buffering_changed: Some(on_buffering_changed),
                on_rate_changed: Some(on_rate_changed),
                on_track_list_changed: Some(on_track_list_changed),
                on_track_selection_changed: Some(on_track_selection_changed),
                on_audio_volume_changed: Some(on_volume_changed),
                on_audio_mute_changed: Some(on_mute_changed),
                on_screenshot_taken: Some(on_screenshot_taken),
                ..Default::default()
            });
            let cb_ctx = Box::new(CallbackContext { tx });

            let player = unsafe {
                libvlc_media_player_new(
                    instance,
                    &*cbs as *const _,
                    &*cb_ctx as *const CallbackContext as *mut c_void,
                )
            };
            if player.is_null() {
                unsafe { libvlc_release(instance) };
                return Err(PlayerError::PlayerCreationFailed);
            }

            unsafe {
                libvlc_media_player_set_video_title_display(
                    player,
                    libvlc_position_t::libvlc_position_disable,
                    0,
                );
            }

            Ok(Self {
                instance,
                player,
                _cbs: cbs,
                _cb_ctx: cb_ctx,
                _gl_cbs: None,
            })
        }

        pub fn version() -> String {
            unsafe {
                let ptr = libvlc_get_version();
                if ptr.is_null() {
                    "unknown".into()
                } else {
                    CStr::from_ptr(ptr).to_string_lossy().into_owned()
                }
            }
        }

        pub fn attach_gl_callbacks(&mut self, callbacks: GlCallbacks) -> bool {
            let engine = if callbacks.use_gles {
                libvlc_video_engine_t::libvlc_video_engine_gles2
            } else {
                libvlc_video_engine_t::libvlc_video_engine_opengl
            };
            let boxed = Box::new(callbacks);
            let ok = unsafe {
                libvlc_video_set_output_callbacks(
                    self.player,
                    engine,
                    Some(gl_setup),
                    Some(gl_cleanup),
                    None,
                    Some(gl_update_output),
                    Some(gl_swap),
                    Some(gl_make_current),
                    Some(gl_get_proc_address),
                    None,
                    None,
                    &*boxed as *const GlCallbacks as *mut c_void,
                )
            };
            if ok {
                self._gl_cbs = Some(boxed);
            }
            ok
        }

        pub fn open_and_play(&self, location: &str, is_local: bool) -> Result<(), PlayerError> {
            let c_loc = CString::new(location).map_err(|_| PlayerError::InvalidString)?;
            let media = unsafe {
                if is_local {
                    libvlc_media_new_path(c_loc.as_ptr())
                } else {
                    libvlc_media_new_location(c_loc.as_ptr())
                }
            };
            if media.is_null() {
                return Err(PlayerError::MediaOpenFailed(location.to_string()));
            }
            unsafe {
                libvlc_media_player_set_media(self.player, media);
                libvlc_media_release(media);
                if libvlc_media_player_play(self.player) != 0 {
                    return Err(PlayerError::CommandFailed("play"));
                }
            }
            Ok(())
        }

        pub fn play(&self) -> Result<(), PlayerError> {
            let rc = unsafe { libvlc_media_player_play(self.player) };
            if rc == 0 {
                Ok(())
            } else {
                Err(PlayerError::CommandFailed("play"))
            }
        }

        pub fn toggle_pause(&self) {
            unsafe { libvlc_media_player_pause(self.player) };
        }

        pub fn set_paused(&self, paused: bool) {
            unsafe { libvlc_media_player_set_pause(self.player, if paused { 1 } else { 0 }) };
        }

        pub fn stop(&self) {
            unsafe {
                let _ = libvlc_media_player_stop_async(self.player);
            }
        }

        pub fn is_playing(&self) -> bool {
            unsafe { libvlc_media_player_is_playing(self.player) }
        }

        pub fn length_us(&self) -> i64 {
            unsafe { libvlc_media_player_get_length(self.player) }.max(0)
        }

        pub fn time_us(&self) -> i64 {
            unsafe { libvlc_media_player_get_time(self.player) }.max(0)
        }

        pub fn seek_time_us(&self, time_us: i64, fast: bool) {
            unsafe {
                let _ = libvlc_media_player_set_time(self.player, time_us.max(0), fast);
            }
        }

        pub fn jump_time_us(&self, delta_us: i64) {
            unsafe {
                let _ = libvlc_media_player_jump_time(self.player, delta_us);
            }
        }

        pub fn set_position(&self, pos: f64, fast: bool) {
            unsafe {
                let _ = libvlc_media_player_set_position(self.player, pos.clamp(0.0, 1.0), fast);
            }
        }

        pub fn set_rate(&self, rate: f32) {
            unsafe {
                let _ = libvlc_media_player_set_rate(self.player, rate.clamp(0.25, 4.0));
            }
        }

        pub fn rate(&self) -> f32 {
            unsafe { libvlc_media_player_get_rate(self.player) }
        }

        pub fn set_volume(&self, volume_percent: i32) {
            unsafe {
                let _ = libvlc_audio_set_volume(self.player, volume_percent.clamp(0, 200));
            }
        }

        pub fn volume(&self) -> i32 {
            unsafe { libvlc_audio_get_volume(self.player) }.max(0)
        }

        pub fn set_mute(&self, muted: bool) {
            unsafe { libvlc_audio_set_mute(self.player, if muted { 1 } else { 0 }) };
        }

        pub fn is_muted(&self) -> bool {
            unsafe { libvlc_audio_get_mute(self.player) > 0 }
        }

        pub fn set_audio_delay_us(&self, delay_us: i64) {
            unsafe {
                let _ = libvlc_audio_set_delay(self.player, delay_us);
            }
        }

        pub fn audio_delay_us(&self) -> i64 {
            unsafe { libvlc_audio_get_delay(self.player) }
        }

        pub fn next_frame(&self) {
            unsafe { libvlc_media_player_next_frame(self.player) };
        }

        pub fn previous_frame(&self) {
            unsafe { libvlc_media_player_previous_frame(self.player) };
        }

        pub fn tracks(&self, kind: TrackKind) -> Vec<TrackInfo> {
            let vlc_type = match kind {
                TrackKind::Audio => libvlc_track_type_t::libvlc_track_audio,
                TrackKind::Video => libvlc_track_type_t::libvlc_track_video,
                TrackKind::Subtitle => libvlc_track_type_t::libvlc_track_text,
            };
            let list = unsafe { libvlc_media_player_get_tracklist(self.player, vlc_type, false) };
            if list.is_null() {
                return Vec::new();
            }
            let count = unsafe { libvlc_media_tracklist_count(list) };
            let mut out = Vec::with_capacity(count);
            for i in 0..count {
                let t = unsafe { libvlc_media_tracklist_at(list, i) };
                if t.is_null() {
                    continue;
                }
                let tr = unsafe { &*t };
                let id = c_str_opt(tr.psz_id).unwrap_or_else(|| tr.i_id.to_string());
                let name = c_str_opt(tr.psz_name).unwrap_or_default();
                let language = c_str_opt(tr.psz_language);
                let description = c_str_opt(tr.psz_description);
                out.push(TrackInfo {
                    id,
                    kind,
                    name,
                    language,
                    description,
                    selected: tr.selected,
                });
            }
            unsafe { libvlc_media_tracklist_delete(list) };
            out
        }

        pub fn select_track(&self, kind: TrackKind, track_id: Option<&str>) {
            let vlc_type = match kind {
                TrackKind::Audio => libvlc_track_type_t::libvlc_track_audio,
                TrackKind::Video => libvlc_track_type_t::libvlc_track_video,
                TrackKind::Subtitle => libvlc_track_type_t::libvlc_track_text,
            };
            match track_id {
                None => unsafe { libvlc_media_player_unselect_track_type(self.player, vlc_type) },
                Some(id) => {
                    let list =
                        unsafe { libvlc_media_player_get_tracklist(self.player, vlc_type, false) };
                    let mut matched = false;
                    if !list.is_null() {
                        let count = unsafe { libvlc_media_tracklist_count(list) };
                        for i in 0..count {
                            let t = unsafe { libvlc_media_tracklist_at(list, i) };
                            if t.is_null() {
                                continue;
                            }
                            let tr = unsafe { &*t };
                            let tid = c_str_opt(tr.psz_id).unwrap_or_else(|| tr.i_id.to_string());
                            if tid == id || tr.i_id.to_string() == id {
                                unsafe { libvlc_media_player_select_track(self.player, t) };
                                matched = true;
                                break;
                            }
                        }
                        unsafe { libvlc_media_tracklist_delete(list) };
                    }
                    if !matched {
                        if let Ok(c_id) = CString::new(id) {
                            unsafe {
                                libvlc_media_player_select_tracks_by_ids(
                                    self.player,
                                    vlc_type,
                                    c_id.as_ptr(),
                                );
                            }
                        }
                    }
                }
            }
        }

        pub fn add_subtitle_file(&self, path: &str) -> Result<(), PlayerError> {
            let uri = if path.contains("://") {
                path.to_string()
            } else {
                url::Url::from_file_path(path)
                    .map_err(|_| PlayerError::MediaOpenFailed(path.to_string()))?
                    .into()
            };
            let c_uri = CString::new(uri).map_err(|_| PlayerError::InvalidString)?;
            let rc = unsafe {
                libvlc_media_player_add_slave(
                    self.player,
                    libvlc_media_slave_type_t::libvlc_media_slave_type_subtitle,
                    c_uri.as_ptr(),
                    true,
                )
            };
            if rc == 0 {
                Ok(())
            } else {
                Err(PlayerError::CommandFailed("add_subtitle_file"))
            }
        }

        pub fn set_subtitle_delay_us(&self, delay_us: i64) {
            unsafe {
                let _ = libvlc_video_set_spu_delay(self.player, delay_us);
            }
        }

        pub fn subtitle_delay_us(&self) -> i64 {
            unsafe { libvlc_video_get_spu_delay(self.player) }
        }

        pub fn set_aspect_ratio(&self, ratio: AspectRatio) {
            match ratio.as_libvlc_str() {
                Some(s) => {
                    if let Ok(c) = CString::new(s) {
                        unsafe { libvlc_video_set_aspect_ratio(self.player, c.as_ptr()) };
                    }
                }
                None => unsafe { libvlc_video_set_aspect_ratio(self.player, ptr::null()) },
            }
        }

        pub fn take_snapshot(&self, output_path: &str) -> Result<(), PlayerError> {
            let c_path = CString::new(output_path).map_err(|_| PlayerError::InvalidString)?;
            let rc = unsafe { libvlc_video_take_snapshot(self.player, 0, c_path.as_ptr(), 0, 0) };
            if rc == 0 {
                Ok(())
            } else {
                Err(PlayerError::CommandFailed("take_snapshot"))
            }
        }
    }

    impl Drop for PlayerEngine {
        fn drop(&mut self) {
            unsafe {
                // Clear GL callbacks before releasing player to avoid dangling opaque pointers.
                libvlc_video_set_output_callbacks(
                    self.player,
                    libvlc_video_engine_t::libvlc_video_engine_disable,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    ptr::null_mut(),
                );
                libvlc_media_player_release(self.player);
                libvlc_release(self.instance);
            }
        }
    }

    fn c_str_opt(ptr: *const c_char) -> Option<String> {
        if ptr.is_null() {
            None
        } else {
            unsafe { Some(CStr::from_ptr(ptr).to_string_lossy().into_owned()) }
        }
    }
}

#[cfg(all(feature = "mock", not(feature = "libvlc")))]
mod imp {
    use super::*;
    use std::cell::Cell;

    /// In-memory mock backend for compiling/testing the GTK4 UI without libvlc 4.0 installed.
    pub struct PlayerEngine {
        tx: Sender<PlayerEvent>,
        playing: Cell<bool>,
        time_us: Cell<i64>,
        length_us: Cell<i64>,
        rate: Cell<f32>,
        volume: Cell<i32>,
        muted: Cell<bool>,
        audio_delay_us: Cell<i64>,
        spu_delay_us: Cell<i64>,
    }

    impl PlayerEngine {
        pub fn new(_hardware_decoding: bool, tx: Sender<PlayerEvent>) -> Result<Self, PlayerError> {
            Ok(Self {
                tx,
                playing: Cell::new(false),
                time_us: Cell::new(0),
                length_us: Cell::new(0),
                rate: Cell::new(1.0),
                volume: Cell::new(100),
                muted: Cell::new(false),
                audio_delay_us: Cell::new(0),
                spu_delay_us: Cell::new(0),
            })
        }

        pub fn version() -> String {
            "mock-4.0.0-dev".into()
        }

        pub fn open_and_play(&self, _location: &str, _is_local: bool) -> Result<(), PlayerError> {
            self.length_us.set(185_000_000);
            self.time_us.set(0);
            self.playing.set(true);
            let _ = self.tx.send(PlayerEvent::LengthChanged(185_000_000));
            let _ = self.tx.send(PlayerEvent::StateChanged(PlaybackState::Playing));
            let _ = self.tx.send(PlayerEvent::TracksChanged);
            Ok(())
        }

        pub fn play(&self) -> Result<(), PlayerError> {
            self.playing.set(true);
            let _ = self.tx.send(PlayerEvent::StateChanged(PlaybackState::Playing));
            Ok(())
        }

        pub fn toggle_pause(&self) {
            let next = !self.playing.get();
            self.playing.set(next);
            let state = if next {
                PlaybackState::Playing
            } else {
                PlaybackState::Paused
            };
            let _ = self.tx.send(PlayerEvent::StateChanged(state));
        }

        pub fn set_paused(&self, paused: bool) {
            self.playing.set(!paused);
            let state = if paused {
                PlaybackState::Paused
            } else {
                PlaybackState::Playing
            };
            let _ = self.tx.send(PlayerEvent::StateChanged(state));
        }

        pub fn stop(&self) {
            self.playing.set(false);
            self.time_us.set(0);
            let _ = self.tx.send(PlayerEvent::StateChanged(PlaybackState::Stopped));
        }

        pub fn is_playing(&self) -> bool {
            self.playing.get()
        }

        pub fn length_us(&self) -> i64 {
            self.length_us.get()
        }

        pub fn time_us(&self) -> i64 {
            self.time_us.get()
        }

        pub fn seek_time_us(&self, time_us: i64, _fast: bool) {
            let clamped = time_us.clamp(0, self.length_us.get().max(0));
            self.time_us.set(clamped);
            let len = self.length_us.get().max(1) as f64;
            let _ = self.tx.send(PlayerEvent::PositionChanged {
                time_us: clamped,
                position: clamped as f64 / len,
            });
        }

        pub fn jump_time_us(&self, delta_us: i64) {
            self.seek_time_us(self.time_us.get() + delta_us, false);
        }

        pub fn set_position(&self, pos: f64, _fast: bool) {
            let target = (self.length_us.get() as f64 * pos.clamp(0.0, 1.0)) as i64;
            self.seek_time_us(target, true);
        }

        pub fn set_rate(&self, rate: f32) {
            let r = rate.clamp(0.25, 4.0);
            self.rate.set(r);
            let _ = self.tx.send(PlayerEvent::RateChanged(r));
        }

        pub fn rate(&self) -> f32 {
            self.rate.get()
        }

        pub fn set_volume(&self, volume_percent: i32) {
            let v = volume_percent.clamp(0, 200);
            self.volume.set(v);
            let _ = self.tx.send(PlayerEvent::VolumeChanged(v as f32 / 100.0));
        }

        pub fn volume(&self) -> i32 {
            self.volume.get()
        }

        pub fn set_mute(&self, muted: bool) {
            self.muted.set(muted);
            let _ = self.tx.send(PlayerEvent::MuteChanged(muted));
        }

        pub fn is_muted(&self) -> bool {
            self.muted.get()
        }

        pub fn set_audio_delay_us(&self, delay_us: i64) {
            self.audio_delay_us.set(delay_us);
        }

        pub fn audio_delay_us(&self) -> i64 {
            self.audio_delay_us.get()
        }

        pub fn next_frame(&self) {
            self.set_paused(true);
            self.jump_time_us(33_333);
        }

        pub fn previous_frame(&self) {
            self.set_paused(true);
            self.jump_time_us(-33_333);
        }

        pub fn tracks(&self, kind: TrackKind) -> Vec<TrackInfo> {
            match kind {
                TrackKind::Audio => vec![TrackInfo {
                    id: "audio/1".into(),
                    kind,
                    name: "Default Audio".into(),
                    language: Some("eng".into()),
                    description: Some("Stereo (mock)".into()),
                    selected: true,
                }],
                TrackKind::Subtitle => vec![TrackInfo {
                    id: "spu/1".into(),
                    kind,
                    name: "English".into(),
                    language: Some("eng".into()),
                    description: None,
                    selected: false,
                }],
                TrackKind::Video => vec![TrackInfo {
                    id: "video/1".into(),
                    kind,
                    name: "Video 1".into(),
                    language: None,
                    description: Some("1080p (mock)".into()),
                    selected: true,
                }],
            }
        }

        pub fn select_track(&self, _kind: TrackKind, _track_id: Option<&str>) {
            let _ = self.tx.send(PlayerEvent::TracksChanged);
        }

        pub fn add_subtitle_file(&self, _path: &str) -> Result<(), PlayerError> {
            let _ = self.tx.send(PlayerEvent::TracksChanged);
            Ok(())
        }

        pub fn set_subtitle_delay_us(&self, delay_us: i64) {
            self.spu_delay_us.set(delay_us);
        }

        pub fn subtitle_delay_us(&self) -> i64 {
            self.spu_delay_us.get()
        }

        pub fn set_aspect_ratio(&self, _ratio: AspectRatio) {}

        pub fn take_snapshot(&self, output_path: &str) -> Result<(), PlayerError> {
            let _ = self
                .tx
                .send(PlayerEvent::ScreenshotTaken(output_path.to_string()));
            Ok(())
        }
    }
}

pub use imp::PlayerEngine;
