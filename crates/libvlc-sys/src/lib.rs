//! Minimal Rust FFI bindings for **libvlc 4.0 (ABI major 12)**.
//!
//! Verified directly against `include/vlc/libvlc*.h` from `videolan/vlc` (`master`).
//! Only exposes the subset of libvlc needed by Vela (stripped player-only engine).

#![allow(non_camel_case_types, non_upper_case_globals, non_snake_case, dead_code)]

use libc::{c_char, c_double, c_float, c_int, c_uint, c_void, size_t};

pub type libvlc_time_t = i64;

#[repr(C)]
pub struct libvlc_instance_t {
    _private: [u8; 0],
}

#[repr(C)]
pub struct libvlc_media_t {
    _private: [u8; 0],
}

#[repr(C)]
pub struct libvlc_media_player_t {
    _private: [u8; 0],
}

#[repr(C)]
pub struct libvlc_media_tracklist_t {
    _private: [u8; 0],
}

#[repr(C)]
pub struct libvlc_picture_list_t {
    _private: [u8; 0],
}

#[repr(C)]
pub struct libvlc_title_description_t {
    pub i_duration: libvlc_time_t,
    pub psz_name: *mut c_char,
    pub i_flags: c_uint,
}

#[repr(C)]
pub struct libvlc_chapter_description_t {
    pub i_time_offset: libvlc_time_t,
    pub i_duration: libvlc_time_t,
    pub psz_name: *mut c_char,
}

pub type libvlc_capability_t = c_int;

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum libvlc_state_t {
    libvlc_NothingSpecial = 0,
    libvlc_Opening = 1,
    libvlc_Playing = 2,
    libvlc_Paused = 3,
    libvlc_Stopped = 4,
    libvlc_Stopping = 5,
    libvlc_Error = 6,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum libvlc_list_action_t {
    libvlc_list_action_added = 0,
    libvlc_list_action_removed = 1,
    libvlc_list_action_updated = 2,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum libvlc_stopping_reason_t {
    libvlc_stopping_reason_error = 0,
    libvlc_stopping_reason_eos = 1,
    libvlc_stopping_reason_user = 2,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum libvlc_track_type_t {
    libvlc_track_unknown = -1,
    libvlc_track_audio = 0,
    libvlc_track_video = 1,
    libvlc_track_text = 2,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum libvlc_media_slave_type_t {
    libvlc_media_slave_type_subtitle = 0,
    libvlc_media_slave_type_generic = 1,
}

pub const libvlc_media_slave_type_audio: libvlc_media_slave_type_t =
    libvlc_media_slave_type_t::libvlc_media_slave_type_generic;

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum libvlc_position_t {
    libvlc_position_disable = -1,
    libvlc_position_center = 0,
    libvlc_position_left = 1,
    libvlc_position_right = 2,
    libvlc_position_top = 3,
    libvlc_position_top_left = 4,
    libvlc_position_top_right = 5,
    libvlc_position_bottom = 6,
    libvlc_position_bottom_left = 7,
    libvlc_position_bottom_right = 8,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum libvlc_video_orient_t {
    libvlc_video_orient_top_left = 0,
    libvlc_video_orient_top_right = 1,
    libvlc_video_orient_bottom_left = 2,
    libvlc_video_orient_bottom_right = 3,
    libvlc_video_orient_left_top = 4,
    libvlc_video_orient_left_bottom = 5,
    libvlc_video_orient_right_top = 6,
    libvlc_video_orient_right_bottom = 7,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum libvlc_video_projection_t {
    libvlc_video_projection_rectangular = 0,
    libvlc_video_projection_equirectangular = 1,
    libvlc_video_projection_cubemap_layout_standard = 0x100,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum libvlc_video_multiview_t {
    libvlc_video_multiview_2d = 0,
    libvlc_video_multiview_stereo_sbs = 1,
    libvlc_video_multiview_stereo_tb = 2,
    libvlc_video_multiview_stereo_row = 3,
    libvlc_video_multiview_stereo_col = 4,
    libvlc_video_multiview_stereo_frame = 5,
    libvlc_video_multiview_stereo_checkerboard = 6,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum libvlc_video_color_primaries_t {
    libvlc_video_primaries_BT601_525 = 1,
    libvlc_video_primaries_BT601_625 = 2,
    libvlc_video_primaries_BT709 = 3,
    libvlc_video_primaries_BT2020 = 4,
    libvlc_video_primaries_DCI_P3 = 5,
    libvlc_video_primaries_BT470_M = 6,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum libvlc_video_color_space_t {
    libvlc_video_colorspace_BT601 = 1,
    libvlc_video_colorspace_BT709 = 2,
    libvlc_video_colorspace_BT2020 = 3,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum libvlc_video_transfer_func_t {
    libvlc_video_transfer_func_LINEAR = 1,
    libvlc_video_transfer_func_SRGB = 2,
    libvlc_video_transfer_func_BT470_BG = 3,
    libvlc_video_transfer_func_BT470_M = 4,
    libvlc_video_transfer_func_BT709 = 5,
    libvlc_video_transfer_func_PQ = 6,
    libvlc_video_transfer_func_SMPTE_240 = 7,
    libvlc_video_transfer_func_HLG = 8,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum libvlc_video_engine_t {
    libvlc_video_engine_disable = 0,
    libvlc_video_engine_opengl = 1,
    libvlc_video_engine_gles2 = 2,
    libvlc_video_engine_d3d11 = 3,
    libvlc_video_engine_d3d9 = 4,
    libvlc_video_engine_anw = 5,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum libvlc_video_output_mouse_button_t {
    libvlc_video_output_mouse_button_left = 0,
    libvlc_video_output_mouse_button_middle = 1,
    libvlc_video_output_mouse_button_right = 2,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum libvlc_video_metadata_type_t {
    libvlc_video_metadata_frame_hdr10 = 0,
}

#[repr(C)]
pub struct libvlc_audio_track_t {
    pub i_channels: c_uint,
    pub i_rate: c_uint,
}

#[repr(C)]
pub struct libvlc_video_viewpoint_t {
    pub f_yaw: c_float,
    pub f_pitch: c_float,
    pub f_roll: c_float,
    pub f_field_of_view: c_float,
}

#[repr(C)]
pub struct libvlc_video_track_t {
    pub i_height: c_uint,
    pub i_width: c_uint,
    pub i_sar_num: c_uint,
    pub i_sar_den: c_uint,
    pub i_frame_rate_num: c_uint,
    pub i_frame_rate_den: c_uint,
    pub i_orientation: libvlc_video_orient_t,
    pub i_projection: libvlc_video_projection_t,
    pub pose: libvlc_video_viewpoint_t,
    pub i_multiview: libvlc_video_multiview_t,
}

#[repr(C)]
pub struct libvlc_subtitle_track_t {
    pub psz_encoding: *mut c_char,
}

#[repr(C)]
pub union libvlc_media_track_data {
    pub audio: *mut libvlc_audio_track_t,
    pub video: *mut libvlc_video_track_t,
    pub subtitle: *mut libvlc_subtitle_track_t,
}

#[repr(C)]
pub struct libvlc_media_track_t {
    pub i_codec: u32,
    pub i_original_fourcc: u32,
    pub i_id: c_int,
    pub i_type: libvlc_track_type_t,
    pub i_profile: c_int,
    pub i_level: c_int,
    pub u: libvlc_media_track_data,
    pub i_bitrate: c_uint,
    pub psz_language: *mut c_char,
    pub psz_description: *mut c_char,
    pub psz_id: *const c_char,
    pub id_stable: bool,
    pub psz_name: *mut c_char,
    pub selected: bool,
}

#[repr(C)]
pub struct libvlc_video_setup_device_cfg_t {
    pub hardware_decoding: bool,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct libvlc_d3d11_device_info {
    pub device_context: *mut c_void,
    pub context_mutex: *mut c_void,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct libvlc_d3d9_device_info {
    pub device: *mut c_void,
    pub adapter: c_int,
}

#[repr(C)]
pub union libvlc_video_setup_device_data {
    pub d3d11: libvlc_d3d11_device_info,
    pub d3d9: libvlc_d3d9_device_info,
}

#[repr(C)]
pub struct libvlc_video_setup_device_info_t {
    pub u: libvlc_video_setup_device_data,
}

#[repr(C)]
pub struct libvlc_video_render_cfg_t {
    pub width: c_uint,
    pub height: c_uint,
    pub bitdepth: c_uint,
    pub full_range: bool,
    pub colorspace: libvlc_video_color_space_t,
    pub primaries: libvlc_video_color_primaries_t,
    pub transfer: libvlc_video_transfer_func_t,
    pub device: *mut c_void,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct libvlc_anw_surface_info {
    pub video: *mut c_void,
    pub subtitle: *mut c_void,
}

#[repr(C)]
pub union libvlc_video_output_format {
    pub dxgi_format: c_int,
    pub d3d9_format: u32,
    pub opengl_format: c_int,
    pub p_surface: *mut c_void,
    pub anw: libvlc_anw_surface_info,
}

#[repr(C)]
pub struct libvlc_video_output_cfg_t {
    pub u: libvlc_video_output_format,
    pub full_range: bool,
    pub colorspace: libvlc_video_color_space_t,
    pub primaries: libvlc_video_color_primaries_t,
    pub transfer: libvlc_video_transfer_func_t,
    pub orientation: libvlc_video_orient_t,
}

pub type libvlc_video_output_setup_cb = Option<
    unsafe extern "C" fn(
        opaque: *mut *mut c_void,
        cfg: *const libvlc_video_setup_device_cfg_t,
        out: *mut libvlc_video_setup_device_info_t,
    ) -> bool,
>;
pub type libvlc_video_output_cleanup_cb = Option<unsafe extern "C" fn(opaque: *mut c_void)>;
pub type libvlc_video_output_resize_cb =
    Option<unsafe extern "C" fn(report_opaque: *mut c_void, width: c_uint, height: c_uint)>;
pub type libvlc_video_output_mouse_move_cb =
    Option<unsafe extern "C" fn(opaque: *mut c_void, x: c_int, y: c_int)>;
pub type libvlc_video_output_mouse_press_cb = Option<
    unsafe extern "C" fn(opaque: *mut c_void, button: libvlc_video_output_mouse_button_t),
>;
pub type libvlc_video_output_mouse_release_cb = Option<
    unsafe extern "C" fn(opaque: *mut c_void, button: libvlc_video_output_mouse_button_t),
>;
pub type libvlc_video_output_set_window_cb = Option<
    unsafe extern "C" fn(
        opaque: *mut c_void,
        report_size_change: libvlc_video_output_resize_cb,
        report_mouse_move: libvlc_video_output_mouse_move_cb,
        report_mouse_pressed: libvlc_video_output_mouse_press_cb,
        report_mouse_released: libvlc_video_output_mouse_release_cb,
        report_opaque: *mut c_void,
    ),
>;
pub type libvlc_video_update_output_cb = Option<
    unsafe extern "C" fn(
        opaque: *mut c_void,
        cfg: *const libvlc_video_render_cfg_t,
        output: *mut libvlc_video_output_cfg_t,
    ) -> bool,
>;
pub type libvlc_video_swap_cb = Option<unsafe extern "C" fn(opaque: *mut c_void)>;
pub type libvlc_video_makeCurrent_cb =
    Option<unsafe extern "C" fn(opaque: *mut c_void, enter: bool) -> bool>;
pub type libvlc_video_getProcAddress_cb =
    Option<unsafe extern "C" fn(opaque: *mut c_void, fct_name: *const c_char) -> *mut c_void>;
pub type libvlc_video_frameMetadata_cb = Option<
    unsafe extern "C" fn(
        opaque: *mut c_void,
        metadata_type: libvlc_video_metadata_type_t,
        metadata: *const c_void,
    ),
>;
pub type libvlc_video_output_select_plane_cb = Option<
    unsafe extern "C" fn(opaque: *mut c_void, plane: size_t, output: *mut c_void) -> bool,
>;

#[repr(C)]
#[derive(Default)]
pub struct libvlc_media_player_cbs {
    pub version: u32,
    pub on_media_changed: Option<unsafe extern "C" fn(*mut c_void, *mut libvlc_media_t)>,
    pub on_media_stopping:
        Option<unsafe extern "C" fn(*mut c_void, *mut libvlc_media_t, libvlc_stopping_reason_t)>,
    pub on_state_changed: Option<unsafe extern "C" fn(*mut c_void, libvlc_state_t)>,
    pub on_buffering_changed: Option<unsafe extern "C" fn(*mut c_void, c_float)>,
    pub on_rate_changed: Option<unsafe extern "C" fn(*mut c_void, c_float)>,
    pub on_capabilities_changed:
        Option<unsafe extern "C" fn(*mut c_void, libvlc_capability_t, libvlc_capability_t)>,
    pub on_position_changed: Option<unsafe extern "C" fn(*mut c_void, libvlc_time_t, c_double)>,
    pub on_length_changed: Option<unsafe extern "C" fn(*mut c_void, libvlc_time_t)>,
    pub on_track_list_changed: Option<
        unsafe extern "C" fn(*mut c_void, libvlc_list_action_t, libvlc_track_type_t, *const c_char),
    >,
    pub on_track_selection_changed: Option<
        unsafe extern "C" fn(*mut c_void, libvlc_track_type_t, *const c_char, *const c_char),
    >,
    pub on_program_list_changed:
        Option<unsafe extern "C" fn(*mut c_void, libvlc_list_action_t, c_int)>,
    pub on_program_selection_changed: Option<unsafe extern "C" fn(*mut c_void, c_int, c_int)>,
    pub on_titles_changed: Option<unsafe extern "C" fn(*mut c_void)>,
    pub on_title_selection_changed:
        Option<unsafe extern "C" fn(*mut c_void, *const libvlc_title_description_t, c_uint)>,
    pub on_chapter_selection_changed: Option<
        unsafe extern "C" fn(
            *mut c_void,
            *const libvlc_title_description_t,
            c_uint,
            *const libvlc_chapter_description_t,
            c_uint,
        ),
    >,
    pub on_recording_changed: Option<unsafe extern "C" fn(*mut c_void, bool, *const c_char)>,
    pub on_screenshot_taken: Option<unsafe extern "C" fn(*mut c_void, *const c_char)>,
    pub on_media_parsed: Option<unsafe extern "C" fn(*mut c_void, *mut libvlc_media_t)>,
    pub on_media_meta_changed: Option<unsafe extern "C" fn(*mut c_void, *mut libvlc_media_t)>,
    pub on_media_subitems_changed: Option<unsafe extern "C" fn(*mut c_void, *mut libvlc_media_t)>,
    pub on_media_attachments_added:
        Option<unsafe extern "C" fn(*mut c_void, *mut libvlc_media_t, *mut libvlc_picture_list_t)>,
    pub on_next_frame_status: Option<unsafe extern "C" fn(*mut c_void, c_int)>,
    pub on_prev_frame_status: Option<unsafe extern "C" fn(*mut c_void, c_int)>,
    pub on_vout_changed: Option<unsafe extern "C" fn(*mut c_void, c_uint)>,
    pub on_cork_changed: Option<unsafe extern "C" fn(*mut c_void, bool)>,
    pub on_audio_volume_changed: Option<unsafe extern "C" fn(*mut c_void, c_float)>,
    pub on_audio_mute_changed: Option<unsafe extern "C" fn(*mut c_void, bool)>,
    pub on_audio_device_changed: Option<unsafe extern "C" fn(*mut c_void, *const c_char)>,
}

extern "C" {
    // Core instance
    pub fn libvlc_new(argc: c_int, argv: *const *const c_char) -> *mut libvlc_instance_t;
    pub fn libvlc_release(p_instance: *mut libvlc_instance_t);
    pub fn libvlc_get_version() -> *const c_char;
    pub fn libvlc_free(ptr: *mut c_void);

    // Media
    pub fn libvlc_media_new_location(psz_mrl: *const c_char) -> *mut libvlc_media_t;
    pub fn libvlc_media_new_path(path: *const c_char) -> *mut libvlc_media_t;
    pub fn libvlc_media_release(p_md: *mut libvlc_media_t);

    // Media player lifecycle & callbacks
    pub fn libvlc_media_player_new(
        p_libvlc_instance: *mut libvlc_instance_t,
        cbs: *const libvlc_media_player_cbs,
        cbs_opaque: *mut c_void,
    ) -> *mut libvlc_media_player_t;
    pub fn libvlc_media_player_release(p_mi: *mut libvlc_media_player_t);
    pub fn libvlc_media_player_set_media(p_mi: *mut libvlc_media_player_t, p_md: *mut libvlc_media_t);

    // Transport control
    pub fn libvlc_media_player_play(p_mi: *mut libvlc_media_player_t) -> c_int;
    pub fn libvlc_media_player_pause(p_mi: *mut libvlc_media_player_t);
    pub fn libvlc_media_player_set_pause(mp: *mut libvlc_media_player_t, do_pause: c_int);
    pub fn libvlc_media_player_stop_async(p_mi: *mut libvlc_media_player_t) -> c_int;
    pub fn libvlc_media_player_is_playing(p_mi: *mut libvlc_media_player_t) -> bool;
    pub fn libvlc_media_player_get_state(p_mi: *mut libvlc_media_player_t) -> libvlc_state_t;

    // Timing & seeking (VLC 4.0 uses microseconds!)
    pub fn libvlc_media_player_get_length(p_mi: *mut libvlc_media_player_t) -> libvlc_time_t;
    pub fn libvlc_media_player_get_time(p_mi: *mut libvlc_media_player_t) -> libvlc_time_t;
    pub fn libvlc_media_player_set_time(
        p_mi: *mut libvlc_media_player_t,
        i_time: libvlc_time_t,
        b_fast: bool,
    ) -> c_int;
    pub fn libvlc_media_player_jump_time(
        p_mi: *mut libvlc_media_player_t,
        i_time: libvlc_time_t,
    ) -> c_int;
    pub fn libvlc_media_player_get_position(p_mi: *mut libvlc_media_player_t) -> c_double;
    pub fn libvlc_media_player_set_position(
        p_mi: *mut libvlc_media_player_t,
        f_pos: c_double,
        b_fast: bool,
    ) -> c_int;
    pub fn libvlc_media_player_get_rate(p_mi: *mut libvlc_media_player_t) -> c_float;
    pub fn libvlc_media_player_set_rate(p_mi: *mut libvlc_media_player_t, rate: c_float) -> c_int;
    pub fn libvlc_media_player_next_frame(p_mi: *mut libvlc_media_player_t);
    pub fn libvlc_media_player_previous_frame(p_mi: *mut libvlc_media_player_t);

    // Tracks & external subtitles
    pub fn libvlc_media_player_get_tracklist(
        p_mi: *mut libvlc_media_player_t,
        track_type: libvlc_track_type_t,
        selected: bool,
    ) -> *mut libvlc_media_tracklist_t;
    pub fn libvlc_media_tracklist_count(list: *const libvlc_media_tracklist_t) -> size_t;
    pub fn libvlc_media_tracklist_at(
        list: *mut libvlc_media_tracklist_t,
        index: size_t,
    ) -> *mut libvlc_media_track_t;
    pub fn libvlc_media_tracklist_delete(list: *mut libvlc_media_tracklist_t);
    pub fn libvlc_media_player_select_track(
        p_mi: *mut libvlc_media_player_t,
        track: *const libvlc_media_track_t,
    );
    pub fn libvlc_media_player_select_tracks_by_ids(
        p_mi: *mut libvlc_media_player_t,
        track_type: libvlc_track_type_t,
        psz_ids: *const c_char,
    );
    pub fn libvlc_media_player_unselect_track_type(
        p_mi: *mut libvlc_media_player_t,
        track_type: libvlc_track_type_t,
    );
    pub fn libvlc_media_player_add_slave(
        p_mi: *mut libvlc_media_player_t,
        i_type: libvlc_media_slave_type_t,
        psz_uri: *const c_char,
        b_select: bool,
    ) -> c_int;

    // Video output callbacks & controls
    pub fn libvlc_video_set_output_callbacks(
        mp: *mut libvlc_media_player_t,
        engine: libvlc_video_engine_t,
        setup_cb: libvlc_video_output_setup_cb,
        cleanup_cb: libvlc_video_output_cleanup_cb,
        window_cb: libvlc_video_output_set_window_cb,
        update_output_cb: libvlc_video_update_output_cb,
        swap_cb: libvlc_video_swap_cb,
        makeCurrent_cb: libvlc_video_makeCurrent_cb,
        getProcAddress_cb: libvlc_video_getProcAddress_cb,
        metadata_cb: libvlc_video_frameMetadata_cb,
        select_plane_cb: libvlc_video_output_select_plane_cb,
        opaque: *mut c_void,
    ) -> bool;
    pub fn libvlc_media_player_set_video_title_display(
        p_mi: *mut libvlc_media_player_t,
        position: libvlc_position_t,
        timeout: c_uint,
    );
    pub fn libvlc_video_get_aspect_ratio(p_mi: *mut libvlc_media_player_t) -> *mut c_char;
    pub fn libvlc_video_set_aspect_ratio(p_mi: *mut libvlc_media_player_t, psz_aspect: *const c_char);
    pub fn libvlc_video_get_spu_delay(p_mi: *mut libvlc_media_player_t) -> libvlc_time_t;
    pub fn libvlc_video_set_spu_delay(
        p_mi: *mut libvlc_media_player_t,
        i_delay: libvlc_time_t,
    ) -> c_int;
    pub fn libvlc_video_take_snapshot(
        p_mi: *mut libvlc_media_player_t,
        num: c_uint,
        psz_filepath: *const c_char,
        i_width: c_uint,
        i_height: c_uint,
    ) -> c_int;

    // Audio
    pub fn libvlc_audio_get_volume(p_mi: *mut libvlc_media_player_t) -> c_int;
    pub fn libvlc_audio_set_volume(p_mi: *mut libvlc_media_player_t, i_volume: c_int) -> c_int;
    pub fn libvlc_audio_get_mute(p_mi: *mut libvlc_media_player_t) -> c_int;
    pub fn libvlc_audio_set_mute(p_mi: *mut libvlc_media_player_t, status: c_int);
    pub fn libvlc_audio_get_delay(p_mi: *mut libvlc_media_player_t) -> libvlc_time_t;
    pub fn libvlc_audio_set_delay(
        p_mi: *mut libvlc_media_player_t,
        i_delay: libvlc_time_t,
    ) -> c_int;
}
