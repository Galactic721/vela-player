use crate::gl_video::VideoSurface;
use crate::prefs::{apply_theme, show_preferences_dialog};
use crate::shortcuts::show_shortcuts_window;
use adw::prelude::*;
use glib::clone;
use gtk::gdk;
use gtk::gio;
use player_core::{
    format_time_us, is_media_file, is_subtitle_file, AppState, AspectRatio, PlaybackState,
    PlayerEngine, PlayerEvent, Playlist, PlaylistItem, TrackKind,
};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

const OSD_HIDE_DELAY: Duration = Duration::from_secs(1);
const HUD_HIDE_DELAY: Duration = Duration::from_millis(950);
const SPEEDS: &[f32] = &[0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, 4.0];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum LoopMode {
    #[default]
    Off,
    One,
    Queue,
}

impl LoopMode {
    fn next(self) -> Self {
        match self {
            Self::Off => Self::One,
            Self::One => Self::Queue,
            Self::Queue => Self::Off,
        }
    }

    fn icon_name(self) -> &'static str {
        match self {
            Self::Off => "media-playlist-consecutive-symbolic",
            Self::One => "media-playlist-repeat-song-symbolic",
            Self::Queue => "media-playlist-repeat-symbolic",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Off => "Loop: Off",
            Self::One => "Loop: This Video",
            Self::Queue => "Loop: Queue",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum HoverZone {
    #[default]
    None,
    Top,
    Bottom,
}

pub struct VelaWindow {
    pub window: adw::ApplicationWindow,
    ctx: Rc<AppCtx>,
}

struct AppCtx {
    app: adw::Application,
    window: adw::ApplicationWindow,
    toast_overlay: adw::ToastOverlay,
    split_view: adw::OverlaySplitView,
    root_stack: gtk::Stack,
    video_overlay: gtk::Overlay,
    title_label: gtk::Label,
    header_revealer: gtk::Revealer,
    osd_revealer: gtk::Revealer,
    hud_revealer: gtk::Revealer,
    hud_label: gtk::Label,
    play_btn: gtk::Button,
    seek_scale: gtk::Scale,
    time_label: gtk::Label,
    duration_btn: gtk::Button,
    speed_btn: gtk::MenuButton,
    speed_box: gtk::Box,
    speed_popover: gtk::Popover,
    aspect_btn: gtk::MenuButton,
    aspect_box: gtk::Box,
    aspect_popover: gtk::Popover,
    loop_btn: gtk::Button,
    mute_btn: gtk::Button,
    volume_scale: gtk::Scale,
    queue_list: gtk::ListBox,
    recents_list: gtk::ListBox,
    tracks_box: gtk::Box,
    tracks_btn: gtk::MenuButton,
    tracks_popover: gtk::Popover,
    menu_btn: gtk::MenuButton,
    video_surface: VideoSurface,
    gl_attached: Cell<bool>,
    engine: RefCell<PlayerEngine>,
    state: Rc<RefCell<AppState>>,
    playlist: RefCell<Playlist>,
    playback_state: Cell<PlaybackState>,
    aspect_ratio: Cell<AspectRatio>,
    loop_mode: Cell<LoopMode>,
    show_remaining: Cell<bool>,
    duration_us: Cell<i64>,
    position_us: Cell<i64>,
    seeking_guard: Cell<bool>,
    inhibit_cookie: Cell<u32>,
    hover_zone: Cell<HoverZone>,
    open_popovers: Cell<u32>,
    cursor_hidden: Cell<bool>,
    last_activity: Cell<Instant>,
    hud_until: Cell<Option<Instant>>,
    last_save: Cell<Instant>,
}

impl VelaWindow {
    pub fn new(app: &adw::Application) -> Self {
        let app_state = Rc::new(RefCell::new(AppState::load()));
        apply_theme(app_state.borrow().preferences.theme);

        let (tx, rx) = mpsc::channel::<PlayerEvent>();
        let hw_decode = app_state.borrow().preferences.hardware_decoding;
        #[allow(unused_mut)]
        let mut engine = PlayerEngine::new(hw_decode, tx).expect("failed to initialize engine");

        let video_surface = VideoSurface::new();

        let max_vol = app_state.borrow().preferences.max_volume_percent as f64;
        let default_vol = app_state.borrow().preferences.default_volume_percent as i32;
        engine.set_volume(default_vol);

        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title("Vela")
            .default_width(1120)
            .default_height(680)
            .build();
        window.add_css_class("vela-window");

        // --- Home screen (distraction-free drop zone + recents) ---
        let home_box = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Center)
            .spacing(24)
            .build();

        let drop_card = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .halign(gtk::Align::Center)
            .spacing(14)
            .build();
        drop_card.add_css_class("home-drop-card");

        let hero_icon = gtk::Image::builder()
            .icon_name("media-playback-start-symbolic")
            .pixel_size(52)
            .build();
        let hero_title = gtk::Label::new(Some("Vela"));
        hero_title.add_css_class("home-title");
        let hero_sub = gtk::Label::new(Some("Drop a video or subtitle file here to start watching"));
        hero_sub.add_css_class("home-subtitle");

        let cta_row = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .halign(gtk::Align::Center)
            .spacing(12)
            .margin_top(6)
            .build();
        let open_cta = gtk::Button::with_label("Open File");
        open_cta.add_css_class("accent-cta");
        let url_cta = gtk::Button::with_label("Open URL");
        url_cta.add_css_class("osd-pill-btn");
        cta_row.append(&open_cta);
        cta_row.append(&url_cta);

        drop_card.append(&hero_icon);
        drop_card.append(&hero_title);
        drop_card.append(&hero_sub);
        drop_card.append(&cta_row);
        home_box.append(&drop_card);

        let recents_list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .width_request(440)
            .build();
        recents_list.add_css_class("boxed-list");
        home_box.append(&recents_list);

        let home_stage = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .hexpand(true)
            .vexpand(true)
            .build();
        home_stage.add_css_class("home-stage");
        let home_scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .child(&home_box)
            .build();
        home_stage.append(&home_scroll);

        // --- Video stage with floating header & floating bottom OSD pill ---
        let video_overlay = gtk::Overlay::new();
        video_overlay.set_child(Some(video_surface.widget()));

        // Top floating header
        let header_box = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(8)
            .build();
        header_box.add_css_class("floating-header");

        let title_label = gtk::Label::builder()
            .label("Vela")
            .halign(gtk::Align::Start)
            .hexpand(true)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .build();
        title_label.add_css_class("window-title-pill");

        let open_hdr_btn = icon_btn("document-open-symbolic", "Open file (Ctrl+O)");
        let queue_hdr_btn = icon_btn("view-list-symbolic", "Toggle queue (Ctrl+P)");
        let menu_btn = gtk::MenuButton::builder()
            .icon_name("open-menu-symbolic")
            .tooltip_text("Menu")
            .build();
        menu_btn.add_css_class("floating-icon-btn");
        menu_btn.set_menu_model(Some(&build_primary_menu()));

        let window_controls = gtk::WindowControls::new(gtk::PackType::End);
        header_box.append(&title_label);
        header_box.append(&open_hdr_btn);
        header_box.append(&queue_hdr_btn);
        header_box.append(&menu_btn);
        header_box.append(&window_controls);

        let header_revealer = gtk::Revealer::builder()
            .transition_type(gtk::RevealerTransitionType::Crossfade)
            .transition_duration(220)
            .reveal_child(true)
            .valign(gtk::Align::Start)
            .child(&header_box)
            .build();
        video_overlay.add_overlay(&header_revealer);

        // Bottom floating pill OSD
        let osd_pill = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(6)
            .halign(gtk::Align::Center)
            .build();
        osd_pill.add_css_class("floating-osd");

        // Seek row
        let seek_row = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(10)
            .build();
        let time_label = gtk::Label::new(Some("0:00"));
        time_label.add_css_class("osd-time");
        time_label.set_xalign(1.0);

        let seek_adj = gtk::Adjustment::new(0.0, 0.0, 1.0, 0.001, 0.05, 0.0);
        let seek_scale = gtk::Scale::builder()
            .orientation(gtk::Orientation::Horizontal)
            .adjustment(&seek_adj)
            .draw_value(false)
            .hexpand(true)
            .width_request(320)
            .build();
        seek_scale.add_css_class("osd-seek");

        let duration_btn = gtk::Button::builder()
            .label("0:00")
            .tooltip_text("Click to toggle remaining time (R)")
            .build();
        duration_btn.add_css_class("osd-time-btn");

        seek_row.append(&time_label);
        seek_row.append(&seek_scale);
        seek_row.append(&duration_btn);

        // Controls row — gtk::CenterBox keeps the play cluster mathematically centered
        let left_cluster = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(4)
            .valign(gtk::Align::Center)
            .build();
        let center_cluster = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(2)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Center)
            .build();
        let right_cluster = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(2)
            .valign(gtk::Align::Center)
            .build();

        let prev_btn = osd_btn("media-skip-backward-symbolic", "Previous (P)");
        let back_btn = osd_btn("media-seek-backward-symbolic", "Seek back");
        let play_btn = gtk::Button::builder()
            .icon_name("media-playback-start-symbolic")
            .tooltip_text("Play / Pause (Space)")
            .build();
        play_btn.add_css_class("osd-play-btn");
        let fwd_btn = osd_btn("media-seek-forward-symbolic", "Seek forward");
        let next_btn = osd_btn("media-skip-forward-symbolic", "Next (N)");

        // Volume slider (0–max_vol%)
        let mute_btn = osd_btn("audio-volume-high-symbolic", "Mute (M)");
        let volume_scale = gtk::Scale::builder()
            .orientation(gtk::Orientation::Horizontal)
            .adjustment(&gtk::Adjustment::new(
                default_vol as f64,
                0.0,
                max_vol,
                5.0,
                10.0,
                0.0,
            ))
            .draw_value(false)
            .width_request(92)
            .tooltip_text("Volume (Up/Down or scroll wheel)")
            .build();
        volume_scale.add_css_class("osd-seek");

        // Loop toggle
        let loop_btn = osd_btn("media-playlist-consecutive-symbolic", "Loop: Off (Shift+L)");

        // Aspect ratio & Fill/Crop selector popover
        let aspect_box = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(2)
            .margin_top(2)
            .margin_bottom(2)
            .margin_start(2)
            .margin_end(2)
            .width_request(128)
            .build();
        let aspect_popover = gtk::Popover::builder().child(&aspect_box).build();
        aspect_popover.add_css_class("vela-popover");
        let aspect_btn = gtk::MenuButton::builder()
            .label("Auto")
            .popover(&aspect_popover)
            .direction(gtk::ArrowType::Up)
            .tooltip_text("Aspect ratio & Fill (C)")
            .build();
        aspect_btn.add_css_class("osd-pill-btn");

        // Tracks & subtitles popover
        let tracks_box = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(3)
            .margin_top(4)
            .margin_bottom(4)
            .margin_start(4)
            .margin_end(4)
            .width_request(260)
            .build();
        let tracks_popover = gtk::Popover::builder().child(&tracks_box).build();
        tracks_popover.add_css_class("vela-popover");
        let tracks_btn = gtk::MenuButton::builder()
            .icon_name("media-view-subtitles-symbolic")
            .popover(&tracks_popover)
            .direction(gtk::ArrowType::Up)
            .tooltip_text("Audio & Subtitles")
            .build();
        tracks_btn.add_css_class("osd-btn");

        // Speed selector popover
        let speed_box = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(2)
            .margin_top(2)
            .margin_bottom(2)
            .margin_start(2)
            .margin_end(2)
            .width_request(144)
            .build();
        let speed_popover = gtk::Popover::builder().child(&speed_box).build();
        speed_popover.add_css_class("vela-popover");
        let speed_btn = gtk::MenuButton::builder()
            .label("1×")
            .popover(&speed_popover)
            .direction(gtk::ArrowType::Up)
            .tooltip_text("Playback speed ([ / ])")
            .build();
        speed_btn.add_css_class("osd-pill-btn");

        let shot_btn = osd_btn("camera-photo-symbolic", "Screenshot (Shift+S)");
        let fullscreen_btn = osd_btn("view-fullscreen-symbolic", "Fullscreen (F)");

        let divider = gtk::Box::new(gtk::Orientation::Vertical, 0);
        divider.add_css_class("osd-divider");

        left_cluster.append(&mute_btn);
        left_cluster.append(&volume_scale);

        center_cluster.append(&prev_btn);
        center_cluster.append(&back_btn);
        center_cluster.append(&play_btn);
        center_cluster.append(&fwd_btn);
        center_cluster.append(&next_btn);

        right_cluster.append(&aspect_btn);
        right_cluster.append(&speed_btn);
        right_cluster.append(&divider);
        right_cluster.append(&loop_btn);
        right_cluster.append(&tracks_btn);
        right_cluster.append(&shot_btn);
        right_cluster.append(&fullscreen_btn);

        let ctrl_row = gtk::CenterBox::builder()
            .orientation(gtk::Orientation::Horizontal)
            .start_widget(&left_cluster)
            .center_widget(&center_cluster)
            .end_widget(&right_cluster)
            .build();

        osd_pill.append(&seek_row);
        osd_pill.append(&ctrl_row);

        let osd_wrap = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .halign(gtk::Align::Fill)
            .valign(gtk::Align::End)
            .build();
        osd_wrap.add_css_class("floating-osd-wrap");
        osd_wrap.append(&osd_pill);

        let osd_revealer = gtk::Revealer::builder()
            .transition_type(gtk::RevealerTransitionType::Crossfade)
            .transition_duration(180)
            .reveal_child(true)
            .valign(gtk::Align::End)
            .child(&osd_wrap)
            .build();
        video_overlay.add_overlay(&osd_revealer);

        // Transient center HUD pill for quick feedback (volume, speed, seek, ratio, subtitles)
        let hud_label = gtk::Label::new(None);
        hud_label.add_css_class("hud-pill");
        let hud_revealer = gtk::Revealer::builder()
            .transition_type(gtk::RevealerTransitionType::Crossfade)
            .transition_duration(140)
            .reveal_child(false)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Start)
            .margin_top(68)
            .can_target(false)
            .child(&hud_label)
            .build();
        video_overlay.add_overlay(&hud_revealer);

        // --- Stack: home vs video ---
        let root_stack = gtk::Stack::builder()
            .transition_type(gtk::StackTransitionType::Crossfade)
            .transition_duration(220)
            .build();
        root_stack.add_named(&home_stage, Some("home"));
        root_stack.add_named(&video_overlay, Some("player"));
        root_stack.set_visible_child_name("home");

        // --- Collapsible Queue Sidebar ---
        let sidebar = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .width_request(290)
            .build();
        sidebar.add_css_class("queue-sidebar");

        let side_hdr = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .margin_top(14)
            .margin_bottom(10)
            .margin_start(14)
            .margin_end(10)
            .build();
        let side_title = gtk::Label::builder()
            .label("Queue")
            .halign(gtk::Align::Start)
            .hexpand(true)
            .build();
        side_title.add_css_class("title-4");
        let clear_queue_btn = gtk::Button::builder()
            .icon_name("user-trash-symbolic")
            .tooltip_text("Clear queue")
            .css_classes(["flat"])
            .build();
        let close_side_btn = gtk::Button::builder()
            .icon_name("window-close-symbolic")
            .tooltip_text("Close queue")
            .css_classes(["flat"])
            .build();
        side_hdr.append(&side_title);
        side_hdr.append(&clear_queue_btn);
        side_hdr.append(&close_side_btn);

        let queue_list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .margin_start(8)
            .margin_end(8)
            .margin_bottom(12)
            .build();
        let queue_scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .child(&queue_list)
            .build();
        sidebar.append(&side_hdr);
        sidebar.append(&queue_scroll);

        let split_view = adw::OverlaySplitView::builder()
            .sidebar_position(gtk::PackType::End)
            .show_sidebar(false)
            .collapsed(true)
            .content(&root_stack)
            .sidebar(&sidebar)
            .build();

        let toast_overlay = adw::ToastOverlay::new();
        toast_overlay.set_child(Some(&split_view));
        window.set_content(Some(&toast_overlay));

        let ctx = Rc::new(AppCtx {
            app: app.clone(),
            window: window.clone(),
            toast_overlay,
            split_view,
            root_stack,
            video_overlay: video_overlay.clone(),
            title_label,
            header_revealer,
            osd_revealer,
            hud_revealer,
            hud_label,
            play_btn: play_btn.clone(),
            seek_scale: seek_scale.clone(),
            time_label,
            duration_btn: duration_btn.clone(),
            speed_btn,
            speed_box,
            speed_popover: speed_popover.clone(),
            aspect_btn,
            aspect_box,
            aspect_popover: aspect_popover.clone(),
            loop_btn: loop_btn.clone(),
            mute_btn: mute_btn.clone(),
            volume_scale: volume_scale.clone(),
            queue_list,
            recents_list,
            tracks_box,
            tracks_btn: tracks_btn.clone(),
            tracks_popover: tracks_popover.clone(),
            menu_btn: menu_btn.clone(),
            video_surface: video_surface.clone(),
            gl_attached: Cell::new(false),
            engine: RefCell::new(engine),
            state: app_state,
            playlist: RefCell::new(Playlist::new()),
            playback_state: Cell::new(PlaybackState::Idle),
            aspect_ratio: Cell::new(AspectRatio::Default),
            loop_mode: Cell::new(LoopMode::Off),
            show_remaining: Cell::new(false),
            duration_us: Cell::new(0),
            position_us: Cell::new(0),
            seeking_guard: Cell::new(false),
            inhibit_cookie: Cell::new(0),
            hover_zone: Cell::new(HoverZone::None),
            open_popovers: Cell::new(0),
            cursor_hidden: Cell::new(false),
            last_activity: Cell::new(Instant::now()),
            hud_until: Cell::new(None),
            last_save: Cell::new(Instant::now()),
        });

        // Track open popovers so auto-hide never collapses menus while interacting.
        for pop in [&speed_popover, &aspect_popover, &tracks_popover] {
            pop.connect_show(clone!(#[strong] ctx, move |_| {
                ctx.open_popovers.set(ctx.open_popovers.get().saturating_add(1));
                ctx.last_activity.set(Instant::now());
            }));
            pop.connect_closed(clone!(#[strong] ctx, move |_| {
                ctx.open_popovers.set(ctx.open_popovers.get().saturating_sub(1));
                ctx.last_activity.set(Instant::now());
            }));
        }
        if let Some(mp) = menu_btn.popover() {
            mp.connect_show(clone!(#[strong] ctx, move |_| {
                ctx.open_popovers.set(ctx.open_popovers.get().saturating_add(1));
                ctx.last_activity.set(Instant::now());
            }));
            mp.connect_closed(clone!(#[strong] ctx, move |_| {
                ctx.open_popovers.set(ctx.open_popovers.get().saturating_sub(1));
                ctx.last_activity.set(Instant::now());
            }));
        }

        // Populate speed & aspect ratio popovers dynamically on open
        speed_popover.connect_show(clone!(#[strong] ctx, move |_| {
            ctx.rebuild_speed_popover();
        }));
        aspect_popover.connect_show(clone!(#[strong] ctx, move |_| {
            ctx.rebuild_aspect_popover();
        }));
        ctx.rebuild_speed_popover();
        ctx.rebuild_aspect_popover();

        // Wire controls
        open_cta.connect_clicked(clone!(#[strong] ctx, move |_| ctx.open_file_dialog()));
        open_hdr_btn.connect_clicked(clone!(#[strong] ctx, move |_| ctx.open_file_dialog()));
        url_cta.connect_clicked(clone!(#[strong] ctx, move |_| ctx.open_url_dialog()));
        queue_hdr_btn.connect_clicked(clone!(#[strong] ctx, move |_| {
            let open = ctx.split_view.shows_sidebar();
            ctx.split_view.set_show_sidebar(!open);
        }));
        close_side_btn.connect_clicked(clone!(#[strong] ctx, move |_| {
            ctx.split_view.set_show_sidebar(false);
        }));
        clear_queue_btn.connect_clicked(clone!(#[strong] ctx, move |_| {
            ctx.playlist.borrow_mut().clear();
            ctx.rebuild_queue();
        }));
        play_btn.connect_clicked(clone!(#[strong] ctx, move |_| ctx.toggle_pause()));
        prev_btn.connect_clicked(clone!(#[strong] ctx, move |_| { ctx.play_previous(); }));
        next_btn.connect_clicked(clone!(#[strong] ctx, move |_| { ctx.play_next(); }));
        back_btn.connect_clicked(clone!(#[strong] ctx, move |_| ctx.seek_relative(-1)));
        fwd_btn.connect_clicked(clone!(#[strong] ctx, move |_| ctx.seek_relative(1)));
        duration_btn.connect_clicked(clone!(#[strong] ctx, move |_| ctx.toggle_remaining_time()));
        loop_btn.connect_clicked(clone!(#[strong] ctx, move |_| ctx.cycle_loop_mode()));
        mute_btn.connect_clicked(clone!(#[strong] ctx, move |_| ctx.toggle_mute()));
        shot_btn.connect_clicked(clone!(#[strong] ctx, move |_| ctx.take_screenshot()));
        fullscreen_btn.connect_clicked(clone!(#[strong] ctx, move |_| ctx.toggle_fullscreen()));

        seek_scale.connect_change_value(clone!(#[strong] ctx, move |_, _, val| {
            ctx.seeking_guard.set(true);
            ctx.engine.borrow().set_position(val, true);
            let dur = ctx.duration_us.get();
            if dur > 0 {
                let target = (dur as f64 * val.clamp(0.0, 1.0)) as i64;
                ctx.position_us.set(target);
                ctx.time_label.set_label(&format_time_us(target));
                ctx.update_duration_label();
            }
            ctx.seeking_guard.set(false);
            ctx.bump_zone(HoverZone::Bottom);
            glib::Propagation::Proceed
        }));

        volume_scale.connect_value_changed(clone!(#[strong] ctx, move |scale| {
            let vol = scale.value().round() as i32;
            ctx.engine.borrow().set_volume(vol);
            if vol > 0 && ctx.engine.borrow().is_muted() {
                ctx.engine.borrow().set_mute(false);
            }
            ctx.update_volume_icon(vol, false);
            if vol > 100 {
                scale.add_css_class("vol-boost");
            } else {
                scale.remove_css_class("vol-boost");
            }
            ctx.show_hud(&format!("Volume {vol}%"));
            ctx.last_activity.set(Instant::now());
        }));

        tracks_popover.connect_show(clone!(#[strong] ctx, move |_| {
            ctx.rebuild_tracks_popover();
        }));

        // Wire drag-and-drop (media files + subtitles)
        let drop_target = gtk::DropTarget::new(gio::File::static_type(), gdk::DragAction::COPY);
        drop_target.connect_drop(clone!(#[strong] ctx, move |_, value, _, _| {
            if let Ok(file) = value.get::<gio::File>() {
                if let Some(path) = file.path() {
                    ctx.handle_dropped_path(&path);
                    return true;
                }
            }
            false
        }));
        window.add_controller(drop_target);

        // Strict zone-based hover reveal: dock only near bottom edge, header only near top edge.
        let motion = gtk::EventControllerMotion::new();
        motion.connect_motion(clone!(#[strong] ctx, move |_, _x, y| {
            ctx.on_pointer_motion(y);
        }));
        motion.connect_leave(clone!(#[strong] ctx, move |_| {
            ctx.hover_zone.set(HoverZone::None);
            // Do not hide immediately on leave: moving the pointer from the dock
            // into a GtkPopover subsurface fires `leave` before `show`/`map`,
            // which would otherwise collapse the popover right as you click it.
        }));
        video_overlay.add_controller(motion);

        // Mouse wheel on video smoothly adjusts volume.
        let scroll = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
        scroll.connect_scroll(clone!(#[strong] ctx, move |_, _dx, dy| {
            let max = ctx.state.borrow().preferences.max_volume_percent as f64;
            let delta = if dy < 0.0 { 5.0 } else { -5.0 };
            let next = (ctx.volume_scale.value() + delta).clamp(0.0, max);
            ctx.volume_scale.set_value(next);
            glib::Propagation::Stop
        }));
        video_surface.widget().add_controller(scroll);

        // Double-click zones: left third = -10s, right third = +10s, center = fullscreen.
        let dbl_click = gtk::GestureClick::new();
        dbl_click.connect_pressed(clone!(#[strong] ctx, move |_, n_press, x, _y| {
            if n_press == 2 {
                let w = ctx.video_surface.widget().width().max(1) as f64;
                if x < w * 0.3 {
                    ctx.seek_relative(-1);
                } else if x > w * 0.7 {
                    ctx.seek_relative(1);
                } else {
                    ctx.toggle_fullscreen();
                }
            }
        }));
        video_surface.widget().add_controller(dbl_click);

        // Keyboard shortcuts
        let key_ctrl = gtk::EventControllerKey::new();
        key_ctrl.connect_key_pressed(clone!(#[strong] ctx, move |_, key, _, mods| {
            ctx.handle_key(key, mods)
        }));
        window.add_controller(key_ctrl);

        // Actions for menu items
        register_actions(&window, ctx.clone());

        // Populate recents on launch
        ctx.rebuild_recents();

        // Poll libvlc event queue + OSD auto-hide timer (60ms tick, zero mutex overhead)
        glib::timeout_add_local(
            Duration::from_millis(60),
            clone!(#[strong] ctx, move || {
                while let Ok(ev) = rx.try_recv() {
                    ctx.handle_event(ev);
                }
                ctx.tick_osd_autohide();
                glib::ControlFlow::Continue
            }),
        );

        // Save resume timestamp on close
        window.connect_close_request(clone!(#[strong] ctx, move |_| {
            ctx.persist_current_position();
            ctx.engine.borrow().stop();
            ctx.set_inhibit(false);
            glib::Propagation::Proceed
        }));

        Self { window, ctx }
    }

    pub fn open_path(&self, path: &Path) {
        self.ctx.open_local_file(path);
    }

    pub fn open_url(&self, url: &str) {
        self.ctx.open_stream_url(url);
    }
}

impl AppCtx {
    fn handle_event(self: &Rc<Self>, ev: PlayerEvent) {
        match ev {
            PlayerEvent::StateChanged(st) => {
                self.playback_state.set(st);
                let playing = st == PlaybackState::Playing;
                self.play_btn.set_icon_name(if playing {
                    "media-playback-pause-symbolic"
                } else {
                    "media-playback-start-symbolic"
                });
                self.set_inhibit(playing);
                if !playing {
                    self.osd_revealer.set_reveal_child(true);
                    self.header_revealer.set_reveal_child(true);
                }
            }
            PlayerEvent::LengthChanged(len) => {
                self.duration_us.set(len.max(0));
                self.update_duration_label();
            }
            PlayerEvent::PositionChanged { time_us, position } => {
                self.position_us.set(time_us);
                if !self.seeking_guard.get() {
                    self.time_label.set_label(&format_time_us(time_us));
                    self.seek_scale.set_value(position.clamp(0.0, 1.0));
                    if self.show_remaining.get() {
                        self.update_duration_label();
                    }
                }
                if self.last_save.get().elapsed() > Duration::from_secs(5) {
                    self.persist_current_position();
                }
            }
            PlayerEvent::RateChanged(r) => {
                self.update_speed_btn(r);
            }
            PlayerEvent::VolumeChanged(v) => {
                let pct = (v * 100.0).round() as i32;
                self.update_volume_icon(pct, self.engine.borrow().is_muted());
            }
            PlayerEvent::MuteChanged(muted) => {
                self.update_volume_icon(self.engine.borrow().volume(), muted);
            }
            PlayerEvent::EndOfStream => {
                self.persist_current_position();
                match self.loop_mode.get() {
                    LoopMode::One => {
                        self.engine.borrow().seek_time_us(0, false);
                        let _ = self.engine.borrow().play();
                    }
                    LoopMode::Queue => {
                        if !self.play_next() {
                            let first = self.playlist.borrow_mut().set_current(0).cloned();
                            if let Some(it) = first {
                                self.start_item(&it);
                                self.rebuild_queue();
                            }
                        }
                    }
                    LoopMode::Off => {
                        if !self.play_next() {
                            self.playback_state.set(PlaybackState::Ended);
                            self.play_btn.set_icon_name("media-playback-start-symbolic");
                            self.set_inhibit(false);
                        }
                    }
                }
            }
            PlayerEvent::ErrorOccurred => {
                self.show_toast("Playback error — unable to play media");
            }
            PlayerEvent::ScreenshotTaken(path) => {
                self.show_toast(&format!("Saved screenshot: {path}"));
            }
            PlayerEvent::TracksChanged | PlayerEvent::BufferingChanged(_) => {}
        }
    }

    fn open_local_file(self: &Rc<Self>, path: &Path) {
        if is_subtitle_file(path) {
            if let Err(err) = self.engine.borrow().add_subtitle_file(&path.to_string_lossy()) {
                self.show_toast(&format!("Subtitle error: {err}"));
            } else {
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("subtitle");
                self.show_toast(&format!("Loaded subtitle: {name}"));
            }
            return;
        }

        let item = {
            let mut pl = self.playlist.borrow_mut();
            if self.state.borrow().preferences.auto_load_siblings {
                pl.replace_with_siblings(path).cloned()
            } else {
                let idx = pl.push(PlaylistItem::from_path(path));
                pl.set_current(idx).cloned()
            }
        };
        if let Some(item) = item {
            self.start_item(&item);
            self.rebuild_queue();
        }
    }

    fn open_stream_url(self: &Rc<Self>, url: &str) {
        let trimmed = url.trim();
        if trimmed.is_empty() {
            return;
        }
        let item = {
            let mut pl = self.playlist.borrow_mut();
            let idx = pl.push(PlaylistItem::from_url(trimmed));
            pl.set_current(idx).cloned()
        };
        if let Some(item) = item {
            self.start_item(&item);
            self.rebuild_queue();
        }
    }

    fn start_item(self: &Rc<Self>, item: &PlaylistItem) {
        self.title_label.set_label(&item.title);
        self.window.set_title(Some(&format!("{} — Vela", item.title)));
        self.root_stack.set_visible_child_name("player");
        self.bump_osd();

        if !self.video_surface.is_realized() {
            let this = self.clone();
            let item = item.clone();
            let attempts = Rc::new(Cell::new(0u32));
            glib::timeout_add_local(Duration::from_millis(20), move || {
                let n = attempts.get() + 1;
                attempts.set(n);
                if this.video_surface.is_realized() || n >= 75 {
                    this.start_item_realized(&item);
                    return glib::ControlFlow::Break;
                }
                glib::ControlFlow::Continue
            });
            return;
        }
        self.start_item_realized(item);
    }

    fn start_item_realized(self: &Rc<Self>, item: &PlaylistItem) {
        #[cfg(feature = "libvlc")]
        if !self.gl_attached.get() && self.video_surface.is_realized() {
            let gl_cbs = self.video_surface.build_gl_callbacks();
            if self.engine.borrow_mut().attach_gl_callbacks(gl_cbs) {
                self.gl_attached.set(true);
            } else {
                tracing::error!("libvlc declined OpenGL/GLES output callbacks");
            }
        }
        #[cfg(not(feature = "libvlc"))]
        let _ = self.gl_attached.get();

        if let Err(err) = self
            .engine
            .borrow()
            .open_and_play(&item.location, item.is_local)
        {
            self.show_toast(&format!("Failed to open: {err}"));
            return;
        }

        // Reset per-file sync offsets cleanly when starting a new video.
        self.engine.borrow().set_audio_delay_us(0);
        self.engine.borrow().set_subtitle_delay_us(0);
        self.tracks_btn.remove_css_class("osd-btn-active");

        if let Some(resume_us) = self.state.borrow().resume_position_for(&item.location) {
            // Fast keyframe seek on resume prevents HEVC VA-API decode stalls at startup.
            self.engine.borrow().seek_time_us(resume_us, true);
            let toast = adw::Toast::builder()
                .title(format!("Resumed at {}", format_time_us(resume_us)))
                .button_label("Start Over")
                .timeout(5)
                .build();
            let this = self.clone();
            toast.connect_button_clicked(move |_| {
                this.engine.borrow().seek_time_us(0, false);
            });
            self.toast_overlay.add_toast(toast);
        }

        self.state
            .borrow_mut()
            .record_playback(&item.location, &item.title, 0, self.duration_us.get());
        self.state.borrow().save();
        self.rebuild_recents();
    }

    fn handle_dropped_path(self: &Rc<Self>, path: &Path) {
        if is_subtitle_file(path) || is_media_file(path) {
            self.open_local_file(path);
        } else {
            self.show_toast("Unsupported file type");
        }
    }

    fn toggle_pause(self: &Rc<Self>) {
        if self.root_stack.visible_child_name().as_deref() != Some("player") {
            self.open_file_dialog();
            return;
        }
        self.engine.borrow().toggle_pause();
        self.bump_osd();
    }

    fn play_next(self: &Rc<Self>) -> bool {
        let next = self.playlist.borrow_mut().next().cloned();
        if let Some(item) = next {
            self.start_item(&item);
            self.rebuild_queue();
            true
        } else {
            false
        }
    }

    fn play_previous(self: &Rc<Self>) -> bool {
        let prev = self.playlist.borrow_mut().previous().cloned();
        if let Some(item) = prev {
            self.start_item(&item);
            self.rebuild_queue();
            true
        } else {
            false
        }
    }

    fn seek_relative(&self, dir: i64) {
        let step_s = self.state.borrow().preferences.seek_step_seconds as i64;
        let delta_s = dir * step_s;
        self.engine
            .borrow()
            .jump_time_us(delta_s * 1_000_000);
        let label = if delta_s > 0 {
            format!("+{delta_s}s")
        } else {
            format!("−{}s", delta_s.abs())
        };
        self.show_hud(&label);
    }

    fn toggle_mute(&self) {
        let cur = self.engine.borrow().is_muted();
        self.engine.borrow().set_mute(!cur);
        let vol = self.engine.borrow().volume();
        self.update_volume_icon(vol, !cur);
        self.show_hud(if !cur { "Muted" } else { "Unmuted" });
    }

    fn toggle_remaining_time(&self) {
        self.show_remaining.set(!self.show_remaining.get());
        self.update_duration_label();
    }

    fn update_duration_label(&self) {
        let dur = self.duration_us.get();
        if self.show_remaining.get() && dur > 0 {
            let rem = (dur - self.position_us.get()).max(0);
            self.duration_btn.set_label(&format!("−{}", format_time_us(rem)));
        } else {
            self.duration_btn.set_label(&format_time_us(dur));
        }
    }

    fn cycle_loop_mode(&self) {
        let next = self.loop_mode.get().next();
        self.loop_mode.set(next);
        self.loop_btn.set_icon_name(next.icon_name());
        self.loop_btn.set_tooltip_text(Some(&format!("{} (Shift+L)", next.label())));
        if next == LoopMode::Off {
            self.loop_btn.remove_css_class("osd-btn-active");
        } else {
            self.loop_btn.add_css_class("osd-btn-active");
        }
        self.show_hud(next.label());
    }

    fn apply_aspect_ratio(&self, ar: AspectRatio) {
        self.aspect_ratio.set(ar);
        self.aspect_btn.set_label(ar.label());
        if ar == AspectRatio::Default {
            self.aspect_btn.remove_css_class("pill-active");
        } else {
            self.aspect_btn.add_css_class("pill-active");
        }
        // Drive scaling directly in the GL quad renderer so every ratio & Fill works immediately.
        self.video_surface.set_aspect_ratio(ar);
        self.engine.borrow().set_aspect_ratio(AspectRatio::Default);
        self.show_hud(&format!("Aspect: {}", ar.label()));
    }

    fn update_speed_btn(&self, spd: f32) {
        self.speed_btn.set_label(&format!("{spd}×"));
        if (spd - 1.0).abs() < 0.01 {
            self.speed_btn.remove_css_class("pill-active");
        } else {
            self.speed_btn.add_css_class("pill-active");
        }
    }

    fn rebuild_speed_popover(self: &Rc<Self>) {
        while let Some(child) = self.speed_box.first_child() {
            self.speed_box.remove(&child);
        }
        let cur = self.engine.borrow().rate();
        for &spd in SPEEDS {
            let active = (spd - cur).abs() < 0.02;
            let lbl = if (spd - 1.0).abs() < 0.01 {
                "1× (Normal)".to_string()
            } else {
                format!("{spd}×")
            };
            let b = menu_item_btn(&lbl, active);
            let c = self.clone();
            b.connect_clicked(move |_| {
                c.engine.borrow().set_rate(spd);
                c.update_speed_btn(spd);
                c.show_hud(&format!("Speed {spd}×"));
                c.speed_popover.popdown();
            });
            self.speed_box.append(&b);
        }
    }

    fn rebuild_aspect_popover(self: &Rc<Self>) {
        while let Some(child) = self.aspect_box.first_child() {
            self.aspect_box.remove(&child);
        }
        let cur = self.aspect_ratio.get();
        for &ar in AspectRatio::all() {
            let b = menu_item_btn(ar.label(), ar == cur);
            let c = self.clone();
            b.connect_clicked(move |_| {
                c.apply_aspect_ratio(ar);
                c.aspect_popover.popdown();
            });
            self.aspect_box.append(&b);
        }
    }

    fn update_volume_icon(&self, pct: i32, muted: bool) {
        let icon = if muted || pct == 0 {
            "audio-volume-muted-symbolic"
        } else if pct < 35 {
            "audio-volume-low-symbolic"
        } else if pct < 75 {
            "audio-volume-medium-symbolic"
        } else {
            "audio-volume-high-symbolic"
        };
        self.mute_btn.set_icon_name(icon);
    }

    fn toggle_fullscreen(&self) {
        if self.window.is_fullscreen() {
            self.window.unfullscreen();
        } else {
            self.window.fullscreen();
        }
        self.last_activity.set(Instant::now());
    }

    fn take_screenshot(self: &Rc<Self>) {
        let dir = dirs::picture_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("/tmp"));
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let path = dir.join(format!("vela-shot-{ts}.png"));
        let this = self.clone();
        self.video_surface.request_screenshot(path, move |res| match res {
            Ok(saved) => {
                let name = saved
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("screenshot.png");
                this.show_hud("Screenshot saved");
                this.show_toast(&format!("Saved screenshot: {name}"));
            }
            Err(err) => {
                this.show_toast(&format!("Screenshot failed: {err}"));
            }
        });
    }

    fn open_file_dialog(self: &Rc<Self>) {
        let filter = gtk::FileFilter::new();
        filter.set_name(Some("Video & Audio"));
        for ext in player_core::playlist::MEDIA_EXTENSIONS {
            filter.add_pattern(&format!("*.{ext}"));
            filter.add_pattern(&format!("*.{}", ext.to_ascii_uppercase()));
        }
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);

        let dialog = gtk::FileDialog::builder()
            .title("Open Media")
            .filters(&filters)
            .build();
        let this = self.clone();
        dialog.open(Some(&self.window), gio::Cancellable::NONE, move |res| {
            if let Ok(file) = res {
                if let Some(path) = file.path() {
                    this.open_local_file(&path);
                }
            }
        });
    }

    fn open_subtitle_dialog(self: &Rc<Self>) {
        let filter = gtk::FileFilter::new();
        filter.set_name(Some("Subtitles"));
        for ext in player_core::playlist::SUBTITLE_EXTENSIONS {
            filter.add_pattern(&format!("*.{ext}"));
        }
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);

        let dialog = gtk::FileDialog::builder()
            .title("Add Subtitle File")
            .filters(&filters)
            .build();
        let this = self.clone();
        dialog.open(Some(&self.window), gio::Cancellable::NONE, move |res| {
            if let Ok(file) = res {
                if let Some(path) = file.path() {
                    this.open_local_file(&path);
                }
            }
        });
    }

    fn open_url_dialog(self: &Rc<Self>) {
        let entry = gtk::Entry::builder()
            .placeholder_text("https://example.com/stream.m3u8")
            .activates_default(true)
            .build();
        let dialog = adw::AlertDialog::builder()
            .heading("Open Stream URL")
            .body("Paste an HTTP, HLS, DASH, or RTSP media link")
            .extra_child(&entry)
            .build();
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("open", "Play");
        dialog.set_response_appearance("open", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("open"));

        let this = self.clone();
        dialog.choose(&self.window, gio::Cancellable::NONE, move |resp| {
            if resp == "open" {
                this.open_stream_url(&entry.text());
            }
        });
    }

    fn rebuild_tracks_popover(self: &Rc<Self>) {
        while let Some(child) = self.tracks_box.first_child() {
            self.tracks_box.remove(&child);
        }

        // Audio tracks
        let a_hdr = gtk::Label::builder()
            .label("AUDIO")
            .xalign(0.0)
            .css_classes(["popover-section-label"])
            .build();
        self.tracks_box.append(&a_hdr);

        let audio_tracks = self.engine.borrow().tracks(TrackKind::Audio);
        if audio_tracks.is_empty() {
            self.tracks_box.append(&muted_label("No audio tracks"));
        } else {
            for t in audio_tracks {
                let label_text = t.display_label();
                let b = menu_item_btn(&label_text, t.selected);
                let tid = t.id.clone();
                let this = self.clone();
                b.connect_clicked(move |_| {
                    this.engine.borrow().select_track(TrackKind::Audio, Some(&tid));
                    this.show_hud(&format!("Audio: {label_text}"));
                    this.tracks_popover.popdown();
                });
                self.tracks_box.append(&b);
            }
        }

        // Audio sync delay control (±50ms steps, click readout to reset)
        let ad_hdr = gtk::Label::builder()
            .label("AUDIO SYNC")
            .xalign(0.0)
            .css_classes(["popover-section-label"])
            .build();
        self.tracks_box.append(&ad_hdr);
        self.tracks_box.append(&self.build_sync_row(true, 50_000));

        // Subtitle tracks
        let s_hdr = gtk::Label::builder()
            .label("SUBTITLES")
            .xalign(0.0)
            .css_classes(["popover-section-label"])
            .build();
        self.tracks_box.append(&s_hdr);

        let sub_tracks = self.engine.borrow().tracks(TrackKind::Subtitle);
        let any_sub_selected = sub_tracks.iter().any(|t| t.selected);

        let off_btn = menu_item_btn("Off", !any_sub_selected);
        let this_off = self.clone();
        off_btn.connect_clicked(move |_| {
            this_off.engine.borrow().select_track(TrackKind::Subtitle, None);
            this_off.update_tracks_btn_highlight(false);
            this_off.show_hud("Subtitles: Off");
            this_off.tracks_popover.popdown();
        });
        self.tracks_box.append(&off_btn);

        for t in sub_tracks {
            let label_text = t.display_label();
            let b = menu_item_btn(&label_text, t.selected);
            let tid = t.id.clone();
            let this = self.clone();
            b.connect_clicked(move |_| {
                this.engine
                    .borrow()
                    .select_track(TrackKind::Subtitle, Some(&tid));
                this.update_tracks_btn_highlight(true);
                this.show_hud(&format!("Subtitles: {label_text}"));
                this.tracks_popover.popdown();
            });
            self.tracks_box.append(&b);
        }

        // Subtitle sync delay control (±100ms steps, click readout to reset)
        let d_hdr = gtk::Label::builder()
            .label("SUBTITLE SYNC")
            .xalign(0.0)
            .css_classes(["popover-section-label"])
            .build();
        self.tracks_box.append(&d_hdr);
        self.tracks_box.append(&self.build_sync_row(false, 100_000));

        let load_sub = gtk::Button::builder()
            .label("Load Subtitle File…")
            .css_classes(["flat", "vela-menu-item"])
            .margin_top(4)
            .build();
        let this_load = self.clone();
        load_sub.connect_clicked(move |_| {
            this_load.tracks_popover.popdown();
            this_load.open_subtitle_dialog();
        });
        self.tracks_box.append(&load_sub);
    }

    fn rebuild_queue(self: &Rc<Self>) {
        while let Some(child) = self.queue_list.first_child() {
            self.queue_list.remove(&child);
        }
        let pl = self.playlist.borrow();
        let cur = pl.current_index();
        for (idx, item) in pl.items().iter().enumerate() {
            let row = gtk::Box::builder()
                .orientation(gtk::Orientation::Horizontal)
                .spacing(8)
                .margin_top(6)
                .margin_bottom(6)
                .margin_start(8)
                .margin_end(8)
                .build();
            if cur == Some(idx) {
                row.add_css_class("queue-row-active");
            }
            let lbl = gtk::Label::builder()
                .label(&item.title)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .xalign(0.0)
                .hexpand(true)
                .build();
            let play_row_btn = gtk::Button::builder()
                .icon_name(if cur == Some(idx) {
                    "media-playback-start-symbolic"
                } else {
                    "go-next-symbolic"
                })
                .css_classes(["flat"])
                .build();
            let this = self.clone();
            play_row_btn.connect_clicked(move |_| {
                let picked = this.playlist.borrow_mut().set_current(idx).cloned();
                if let Some(it) = picked {
                    this.start_item(&it);
                    this.rebuild_queue();
                }
            });
            row.append(&lbl);
            row.append(&play_row_btn);
            self.queue_list.append(&row);
        }
    }

    fn rebuild_recents(self: &Rc<Self>) {
        while let Some(child) = self.recents_list.first_child() {
            self.recents_list.remove(&child);
        }
        let recents = self.state.borrow().recents.clone();
        self.recents_list.set_visible(!recents.is_empty());
        for entry in recents.into_iter().take(6) {
            let row = adw::ActionRow::builder()
                .title(&entry.title)
                .subtitle(if entry.last_position_us > 0 {
                    format!("Resume at {}", format_time_us(entry.last_position_us))
                } else {
                    entry.location.clone()
                })
                .activatable(true)
                .build();
            row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
            let this = self.clone();
            row.connect_activated(move |_| {
                let p = PathBuf::from(&entry.location);
                if p.exists() {
                    this.open_local_file(&p);
                } else {
                    this.open_stream_url(&entry.location);
                }
            });
            self.recents_list.append(&row);
        }
    }

    fn handle_key(self: &Rc<Self>, key: gdk::Key, mods: gdk::ModifierType) -> glib::Propagation {
        let ctrl = mods.contains(gdk::ModifierType::CONTROL_MASK);
        let shift = mods.contains(gdk::ModifierType::SHIFT_MASK);

        if ctrl {
            return match key {
                gdk::Key::o | gdk::Key::O => {
                    self.open_file_dialog();
                    glib::Propagation::Stop
                }
                gdk::Key::l | gdk::Key::L => {
                    self.open_url_dialog();
                    glib::Propagation::Stop
                }
                gdk::Key::p | gdk::Key::P => {
                    let open = self.split_view.shows_sidebar();
                    self.split_view.set_show_sidebar(!open);
                    glib::Propagation::Stop
                }
                gdk::Key::comma => {
                    self.show_prefs();
                    glib::Propagation::Stop
                }
                _ => glib::Propagation::Proceed,
            };
        }

        match key {
            gdk::Key::space => {
                self.toggle_pause();
                glib::Propagation::Stop
            }
            gdk::Key::Left | gdk::Key::j | gdk::Key::J => {
                self.seek_relative(-1);
                glib::Propagation::Stop
            }
            gdk::Key::L if shift => {
                self.cycle_loop_mode();
                glib::Propagation::Stop
            }
            gdk::Key::Right | gdk::Key::l | gdk::Key::L => {
                self.seek_relative(1);
                glib::Propagation::Stop
            }
            gdk::Key::Up => {
                let max = self.state.borrow().preferences.max_volume_percent as f64;
                let v = (self.volume_scale.value() + 5.0).min(max);
                self.volume_scale.set_value(v);
                self.bump_osd();
                glib::Propagation::Stop
            }
            gdk::Key::Down => {
                let v = (self.volume_scale.value() - 5.0).max(0.0);
                self.volume_scale.set_value(v);
                self.bump_osd();
                glib::Propagation::Stop
            }
            gdk::Key::m | gdk::Key::M => {
                self.toggle_mute();
                glib::Propagation::Stop
            }
            gdk::Key::f | gdk::Key::F => {
                self.toggle_fullscreen();
                glib::Propagation::Stop
            }
            gdk::Key::n | gdk::Key::N => {
                self.play_next();
                glib::Propagation::Stop
            }
            gdk::Key::p | gdk::Key::P => {
                self.play_previous();
                glib::Propagation::Stop
            }
            gdk::Key::c | gdk::Key::C => {
                self.apply_aspect_ratio(self.aspect_ratio.get().next());
                glib::Propagation::Stop
            }
            gdk::Key::r | gdk::Key::R => {
                self.toggle_remaining_time();
                glib::Propagation::Stop
            }
            gdk::Key::s | gdk::Key::S if !shift => {
                self.cycle_track(TrackKind::Subtitle);
                glib::Propagation::Stop
            }
            gdk::Key::a | gdk::Key::A => {
                self.cycle_track(TrackKind::Audio);
                glib::Propagation::Stop
            }
            gdk::Key::bracketleft => {
                let next = (self.engine.borrow().rate() - 0.25).max(0.25);
                self.engine.borrow().set_rate(next);
                self.update_speed_btn(next);
                self.show_hud(&format!("Speed {next}×"));
                glib::Propagation::Stop
            }
            gdk::Key::bracketright => {
                let next = (self.engine.borrow().rate() + 0.25).min(4.0);
                self.engine.borrow().set_rate(next);
                self.update_speed_btn(next);
                self.show_hud(&format!("Speed {next}×"));
                glib::Propagation::Stop
            }
            gdk::Key::period => {
                self.engine.borrow().next_frame();
                glib::Propagation::Stop
            }
            gdk::Key::comma => {
                self.engine.borrow().previous_frame();
                glib::Propagation::Stop
            }
            gdk::Key::g | gdk::Key::G => {
                let d = self.engine.borrow().audio_delay_us() - 50_000;
                self.apply_audio_delay(d);
                glib::Propagation::Stop
            }
            gdk::Key::h | gdk::Key::H => {
                let d = self.engine.borrow().audio_delay_us() + 50_000;
                self.apply_audio_delay(d);
                glib::Propagation::Stop
            }
            gdk::Key::z | gdk::Key::Z => {
                let d = self.engine.borrow().subtitle_delay_us() - 100_000;
                self.apply_subtitle_delay(d);
                glib::Propagation::Stop
            }
            gdk::Key::x | gdk::Key::X => {
                let d = self.engine.borrow().subtitle_delay_us() + 100_000;
                self.apply_subtitle_delay(d);
                glib::Propagation::Stop
            }
            gdk::Key::S if shift => {
                self.take_screenshot();
                glib::Propagation::Stop
            }
            gdk::Key::question => {
                show_shortcuts_window(&self.window);
                glib::Propagation::Stop
            }
            gdk::Key::Escape => {
                if self.window.is_fullscreen() {
                    self.window.unfullscreen();
                } else if self.split_view.shows_sidebar() {
                    self.split_view.set_show_sidebar(false);
                }
                glib::Propagation::Stop
            }
            _ => glib::Propagation::Proceed,
        }
    }

    fn apply_audio_delay(&self, delay_us: i64) {
        self.engine.borrow().set_audio_delay_us(delay_us);
        let has_sub = self
            .engine
            .borrow()
            .tracks(TrackKind::Subtitle)
            .iter()
            .any(|t| t.selected);
        self.update_tracks_btn_highlight(has_sub);
        self.show_hud(&format!("Audio delay: {}", format_delay_us(delay_us)));
    }

    fn apply_subtitle_delay(&self, delay_us: i64) {
        self.engine.borrow().set_subtitle_delay_us(delay_us);
        let has_sub = self
            .engine
            .borrow()
            .tracks(TrackKind::Subtitle)
            .iter()
            .any(|t| t.selected);
        self.update_tracks_btn_highlight(has_sub);
        self.show_hud(&format!("Subtitle delay: {}", format_delay_us(delay_us)));
    }

    fn update_tracks_btn_highlight(&self, sub_selected: bool) {
        let non_zero_delay = self.engine.borrow().audio_delay_us() != 0
            || self.engine.borrow().subtitle_delay_us() != 0;
        if sub_selected || non_zero_delay {
            self.tracks_btn.add_css_class("osd-btn-active");
        } else {
            self.tracks_btn.remove_css_class("osd-btn-active");
        }
    }

    fn build_sync_row(self: &Rc<Self>, is_audio: bool, step_us: i64) -> gtk::Box {
        let row = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(2)
            .halign(gtk::Align::Fill)
            .build();
        row.add_css_class("sync-row");

        let cur = if is_audio {
            self.engine.borrow().audio_delay_us()
        } else {
            self.engine.borrow().subtitle_delay_us()
        };

        let step_ms = step_us / 1_000;
        let minus_btn = gtk::Button::builder()
            .label(&format!("−{step_ms}"))
            .tooltip_text(if is_audio {
                "Play audio earlier (G)"
            } else {
                "Show subtitles earlier (Z)"
            })
            .build();
        minus_btn.add_css_class("sync-btn");

        let readout_btn = gtk::Button::builder()
            .label(&format_delay_us(cur))
            .hexpand(true)
            .tooltip_text("Click to reset to 0 ms")
            .build();
        readout_btn.add_css_class("sync-readout");
        if cur != 0 {
            readout_btn.add_css_class("sync-nonzero");
        }

        let plus_btn = gtk::Button::builder()
            .label(&format!("+{step_ms}"))
            .tooltip_text(if is_audio {
                "Play audio later (H)"
            } else {
                "Show subtitles later (X)"
            })
            .build();
        plus_btn.add_css_class("sync-btn");

        let update_readout = |btn: &gtk::Button, val: i64| {
            btn.set_label(&format_delay_us(val));
            if val != 0 {
                btn.add_css_class("sync-nonzero");
            } else {
                btn.remove_css_class("sync-nonzero");
            }
        };

        {
            let this = self.clone();
            let ro = readout_btn.clone();
            minus_btn.connect_clicked(move |_| {
                let next = if is_audio {
                    let v = this.engine.borrow().audio_delay_us() - step_us;
                    this.apply_audio_delay(v);
                    v
                } else {
                    let v = this.engine.borrow().subtitle_delay_us() - step_us;
                    this.apply_subtitle_delay(v);
                    v
                };
                update_readout(&ro, next);
            });
        }
        {
            let this = self.clone();
            let ro = readout_btn.clone();
            readout_btn.connect_clicked(move |_| {
                if is_audio {
                    this.apply_audio_delay(0);
                } else {
                    this.apply_subtitle_delay(0);
                }
                update_readout(&ro, 0);
            });
        }
        {
            let this = self.clone();
            let ro = readout_btn.clone();
            plus_btn.connect_clicked(move |_| {
                let next = if is_audio {
                    let v = this.engine.borrow().audio_delay_us() + step_us;
                    this.apply_audio_delay(v);
                    v
                } else {
                    let v = this.engine.borrow().subtitle_delay_us() + step_us;
                    this.apply_subtitle_delay(v);
                    v
                };
                update_readout(&ro, next);
            });
        }

        row.append(&minus_btn);
        row.append(&readout_btn);
        row.append(&plus_btn);
        row
    }

    fn cycle_track(&self, kind: TrackKind) {
        let tracks = self.engine.borrow().tracks(kind);
        if tracks.is_empty() {
            let what = if kind == TrackKind::Subtitle {
                "No subtitles"
            } else {
                "No audio tracks"
            };
            self.show_hud(what);
            return;
        }
        let cur_idx = tracks.iter().position(|t| t.selected);
        match (kind, cur_idx) {
            (TrackKind::Subtitle, Some(i)) if i + 1 == tracks.len() => {
                self.engine.borrow().select_track(TrackKind::Subtitle, None);
                self.show_hud("Subtitles: Off");
            }
            (_, Some(i)) => {
                let next = &tracks[(i + 1) % tracks.len()];
                self.engine.borrow().select_track(kind, Some(&next.id));
                let prefix = if kind == TrackKind::Subtitle {
                    "Subtitles"
                } else {
                    "Audio"
                };
                self.show_hud(&format!("{prefix}: {}", next.display_label()));
            }
            (_, None) => {
                let first = &tracks[0];
                self.engine.borrow().select_track(kind, Some(&first.id));
                let prefix = if kind == TrackKind::Subtitle {
                    "Subtitles"
                } else {
                    "Audio"
                };
                self.show_hud(&format!("{prefix}: {}", first.display_label()));
            }
        }
    }

    fn any_popover_open(&self) -> bool {
        self.open_popovers.get() > 0
            || self.speed_btn.is_active()
            || self.aspect_btn.is_active()
            || self.tracks_btn.is_active()
            || self.menu_btn.is_active()
            || self.speed_popover.is_visible()
            || self.aspect_popover.is_visible()
            || self.tracks_popover.is_visible()
    }

    fn on_pointer_motion(&self, y: f64) {
        self.last_activity.set(Instant::now());
        self.set_cursor_hidden(false);

        let h = self.video_overlay.height().max(1) as f64;
        let zone = if y <= 76.0 {
            HoverZone::Top
        } else if y >= h - 130.0 {
            HoverZone::Bottom
        } else {
            HoverZone::None
        };
        self.hover_zone.set(zone);

        if self.playback_state.get() != PlaybackState::Playing || self.any_popover_open() {
            set_revealed_if_changed(
                &self.header_revealer,
                self.playback_state.get() != PlaybackState::Playing
                    || self.menu_btn.is_active()
                    || zone == HoverZone::Top,
            );
            set_revealed_if_changed(
                &self.osd_revealer,
                self.playback_state.get() != PlaybackState::Playing
                    || self.speed_btn.is_active()
                    || self.aspect_btn.is_active()
                    || self.tracks_btn.is_active()
                    || self.speed_popover.is_visible()
                    || self.aspect_popover.is_visible()
                    || self.tracks_popover.is_visible()
                    || zone == HoverZone::Bottom,
            );
            return;
        }

        // Strict zone reveal: dock shows ONLY when moving into the bottom zone;
        // title header shows ONLY when moving into the top zone.
        set_revealed_if_changed(&self.header_revealer, zone == HoverZone::Top);
        set_revealed_if_changed(&self.osd_revealer, zone == HoverZone::Bottom);
    }

    fn bump_zone(&self, zone: HoverZone) {
        self.last_activity.set(Instant::now());
        self.set_cursor_hidden(false);
        self.hover_zone.set(zone);
        if zone == HoverZone::Bottom {
            self.osd_revealer.set_reveal_child(true);
        } else if zone == HoverZone::Top {
            self.header_revealer.set_reveal_child(true);
        }
    }

    fn bump_osd(&self) {
        self.last_activity.set(Instant::now());
        self.set_cursor_hidden(false);
        self.osd_revealer.set_reveal_child(true);
        self.header_revealer.set_reveal_child(true);
    }

    fn set_cursor_hidden(&self, hidden: bool) {
        if self.cursor_hidden.get() == hidden {
            return;
        }
        self.cursor_hidden.set(hidden);
        if hidden {
            self.video_overlay.set_cursor_from_name(Some("none"));
        } else {
            self.video_overlay.set_cursor_from_name(None);
        }
    }

    fn show_hud(&self, text: &str) {
        self.hud_label.set_label(text);
        self.hud_revealer.set_reveal_child(true);
        self.hud_until.set(Some(Instant::now() + HUD_HIDE_DELAY));
    }

    fn tick_osd_autohide(&self) {
        if let Some(deadline) = self.hud_until.get() {
            if Instant::now() >= deadline {
                self.hud_revealer.set_reveal_child(false);
                self.hud_until.set(None);
            }
        }

        if self.playback_state.get() == PlaybackState::Playing
            && !self.any_popover_open()
            && !self.split_view.shows_sidebar()
            && self.last_activity.get().elapsed() >= OSD_HIDE_DELAY
        {
            set_revealed_if_changed(&self.osd_revealer, false);
            set_revealed_if_changed(&self.header_revealer, false);
            self.set_cursor_hidden(true);
        }
    }

    fn set_inhibit(&self, active: bool) {
        let cur = self.inhibit_cookie.get();
        if active && cur == 0 {
            let cookie = self.app.inhibit(
                Some(&self.window),
                gtk::ApplicationInhibitFlags::IDLE,
                Some("Video playback active"),
            );
            self.inhibit_cookie.set(cookie);
        } else if !active && cur != 0 {
            self.app.uninhibit(cur);
            self.inhibit_cookie.set(0);
        }
    }

    fn persist_current_position(&self) {
        if let Some(item) = self.playlist.borrow().current_item() {
            self.state.borrow_mut().record_playback(
                &item.location,
                &item.title,
                self.position_us.get(),
                self.duration_us.get(),
            );
            self.state.borrow().save();
        }
        self.last_save.set(Instant::now());
    }

    fn show_prefs(self: &Rc<Self>) {
        let this = self.clone();
        show_preferences_dialog(
            &self.window,
            self.state.clone(),
            Rc::new(move || {
                let max = this.state.borrow().preferences.max_volume_percent as f64;
                this.volume_scale.adjustment().set_upper(max);
            }),
        );
    }

    fn show_toast(&self, msg: &str) {
        let toast = adw::Toast::builder().title(msg).timeout(3).build();
        self.toast_overlay.add_toast(toast);
    }
}

fn register_actions(window: &adw::ApplicationWindow, ctx: Rc<AppCtx>) {
    let open = gio::SimpleAction::new("open-file", None);
    open.connect_activate(clone!(#[strong] ctx, move |_, _| ctx.open_file_dialog()));
    window.add_action(&open);

    let url = gio::SimpleAction::new("open-url", None);
    url.connect_activate(clone!(#[strong] ctx, move |_, _| ctx.open_url_dialog()));
    window.add_action(&url);

    let sub = gio::SimpleAction::new("open-sub", None);
    sub.connect_activate(clone!(#[strong] ctx, move |_, _| ctx.open_subtitle_dialog()));
    window.add_action(&sub);

    let prefs = gio::SimpleAction::new("preferences", None);
    prefs.connect_activate(clone!(#[strong] ctx, move |_, _| ctx.show_prefs()));
    window.add_action(&prefs);

    let shortcuts = gio::SimpleAction::new("shortcuts", None);
    shortcuts.connect_activate(clone!(#[strong] ctx, move |_, _| {
        show_shortcuts_window(&ctx.window);
    }));
    window.add_action(&shortcuts);

    let about = gio::SimpleAction::new("about", None);
    about.connect_activate(clone!(#[strong] ctx, move |_, _| {
        let dlg = adw::AboutDialog::builder()
            .application_name("Vela")
            .application_icon("io.github.Galactic721.Vela")
            .developer_name("Vela Contributors")
            .version(env!("CARGO_PKG_VERSION"))
            .comments(format!(
                "Minimal, modern media player built in Rust &amp; GTK4.\nEngine: libvlc {}",
                PlayerEngine::version()
            ))
            .license_type(gtk::License::Gpl30)
            .build();
        dlg.present(Some(&ctx.window));
    }));
    window.add_action(&about);
}

fn build_primary_menu() -> gio::Menu {
    let menu = gio::Menu::new();
    let files = gio::Menu::new();
    files.append(Some("Open File…"), Some("win.open-file"));
    files.append(Some("Open URL…"), Some("win.open-url"));
    files.append(Some("Load Subtitle…"), Some("win.open-sub"));
    menu.append_section(None, &files);

    let app_sec = gio::Menu::new();
    app_sec.append(Some("Preferences"), Some("win.preferences"));
    app_sec.append(Some("Keyboard Shortcuts"), Some("win.shortcuts"));
    app_sec.append(Some("About Vela"), Some("win.about"));
    menu.append_section(None, &app_sec);
    menu
}

fn icon_btn(icon: &str, tooltip: &str) -> gtk::Button {
    let btn = gtk::Button::builder()
        .icon_name(icon)
        .tooltip_text(tooltip)
        .build();
    btn.add_css_class("floating-icon-btn");
    btn
}

fn osd_btn(icon: &str, tooltip: &str) -> gtk::Button {
    let btn = gtk::Button::builder()
        .icon_name(icon)
        .tooltip_text(tooltip)
        .build();
    btn.add_css_class("osd-btn");
    btn
}

fn menu_item_btn(label: &str, selected: bool) -> gtk::Button {
    let row = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .halign(gtk::Align::Fill)
        .build();
    let dot = gtk::Label::builder()
        .label(if selected { "●" } else { "" })
        .width_chars(2)
        .xalign(0.5)
        .build();
    let text = gtk::Label::builder()
        .label(label)
        .xalign(0.0)
        .hexpand(true)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .build();
    row.append(&dot);
    row.append(&text);
    let btn = gtk::Button::builder()
        .child(&row)
        .halign(gtk::Align::Fill)
        .build();
    btn.add_css_class("flat");
    btn.add_css_class("vela-menu-item");
    if selected {
        btn.add_css_class("selected");
    }
    btn
}

fn set_revealed_if_changed(rev: &gtk::Revealer, want: bool) {
    if rev.reveals_child() != want {
        rev.set_reveal_child(want);
    }
}

fn format_delay_us(us: i64) -> String {
    let ms = us / 1_000;
    if ms == 0 {
        "0 ms".to_string()
    } else if ms.abs() >= 1_000 {
        let secs = ms as f64 / 1_000.0;
        if secs >= 0.0 {
            format!("+{secs:.2} s")
        } else {
            format!("−{:.2} s", secs.abs())
        }
    } else if ms > 0 {
        format!("+{ms} ms")
    } else {
        format!("−{} ms", ms.abs())
    }
}

fn muted_label(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .xalign(0.0)
        .css_classes(["dim-label"])
        .build()
}
