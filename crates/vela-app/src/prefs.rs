use adw::prelude::*;
use player_core::{AppState, ThemePreference};
use std::cell::RefCell;
use std::rc::Rc;

pub fn show_preferences_dialog(
    parent: &impl IsA<gtk::Widget>,
    state: Rc<RefCell<AppState>>,
    on_change: Rc<dyn Fn()>,
) {
    let dialog = adw::PreferencesDialog::builder()
        .title("Preferences")
        .build();

    let page = adw::PreferencesPage::builder()
        .title("General")
        .icon_name("preferences-system-symbolic")
        .build();

    // Appearance
    let appearance = adw::PreferencesGroup::builder()
        .title("Appearance")
        .build();

    let theme_model = gtk::StringList::new(&["Dark", "Follow System", "Light"]);
    let current_theme = match state.borrow().preferences.theme {
        ThemePreference::Dark => 0,
        ThemePreference::System => 1,
        ThemePreference::Light => 2,
    };
    let theme_row = adw::ComboRow::builder()
        .title("Theme")
        .subtitle("Vela is tuned for distraction-free dark viewing")
        .model(&theme_model)
        .selected(current_theme)
        .build();
    {
        let state = state.clone();
        let on_change = on_change.clone();
        theme_row.connect_selected_notify(move |row| {
            let pref = match row.selected() {
                1 => ThemePreference::System,
                2 => ThemePreference::Light,
                _ => ThemePreference::Dark,
            };
            state.borrow_mut().preferences.theme = pref;
            state.borrow().save();
            apply_theme(pref);
            on_change();
        });
    }
    appearance.add(&theme_row);
    page.add(&appearance);

    // Playback
    let playback = adw::PreferencesGroup::builder()
        .title("Playback")
        .build();

    let hw_row = adw::SwitchRow::builder()
        .title("Hardware Video Decoding")
        .subtitle("Use VA-API / NVDEC when available (takes effect on restart)")
        .active(state.borrow().preferences.hardware_decoding)
        .build();
    {
        let state = state.clone();
        hw_row.connect_active_notify(move |row| {
            state.borrow_mut().preferences.hardware_decoding = row.is_active();
            state.borrow().save();
        });
    }
    playback.add(&hw_row);

    let resume_row = adw::SwitchRow::builder()
        .title("Resume Playback")
        .subtitle("Continue videos where you left off")
        .active(state.borrow().preferences.resume_playback)
        .build();
    {
        let state = state.clone();
        resume_row.connect_active_notify(move |row| {
            state.borrow_mut().preferences.resume_playback = row.is_active();
            state.borrow().save();
        });
    }
    playback.add(&resume_row);

    let siblings_row = adw::SwitchRow::builder()
        .title("Auto-Queue Folder Files")
        .subtitle("Automatically queue sibling videos in the same directory")
        .active(state.borrow().preferences.auto_load_siblings)
        .build();
    {
        let state = state.clone();
        siblings_row.connect_active_notify(move |row| {
            state.borrow_mut().preferences.auto_load_siblings = row.is_active();
            state.borrow().save();
        });
    }
    playback.add(&siblings_row);

    let seek_adj = gtk::Adjustment::new(
        state.borrow().preferences.seek_step_seconds as f64,
        1.0,
        60.0,
        1.0,
        5.0,
        0.0,
    );
    let seek_row = adw::SpinRow::builder()
        .title("Seek Step (seconds)")
        .adjustment(&seek_adj)
        .build();
    {
        let state = state.clone();
        seek_row.connect_value_notify(move |row| {
            state.borrow_mut().preferences.seek_step_seconds = row.value() as u32;
            state.borrow().save();
        });
    }
    playback.add(&seek_row);

    let vol_adj = gtk::Adjustment::new(
        state.borrow().preferences.max_volume_percent as f64,
        100.0,
        200.0,
        10.0,
        25.0,
        0.0,
    );
    let vol_row = adw::SpinRow::builder()
        .title("Max Volume Boost (%)")
        .subtitle("Allow software amplification above 100%")
        .adjustment(&vol_adj)
        .build();
    {
        let state = state.clone();
        let on_change = on_change.clone();
        vol_row.connect_value_notify(move |row| {
            state.borrow_mut().preferences.max_volume_percent = row.value() as u32;
            state.borrow().save();
            on_change();
        });
    }
    playback.add(&vol_row);
    page.add(&playback);

    // Languages
    let langs = adw::PreferencesGroup::builder()
        .title("Tracks &amp; Subtitles")
        .description("Optional ISO-639 codes such as eng, jpn, hin, spa")
        .build();

    let audio_lang_row = adw::EntryRow::builder()
        .title("Preferred Audio Language")
        .text(&state.borrow().preferences.preferred_audio_lang)
        .build();
    {
        let state = state.clone();
        audio_lang_row.connect_changed(move |row| {
            state.borrow_mut().preferences.preferred_audio_lang = row.text().trim().to_string();
            state.borrow().save();
        });
    }
    langs.add(&audio_lang_row);

    let sub_lang_row = adw::EntryRow::builder()
        .title("Preferred Subtitle Language")
        .text(&state.borrow().preferences.preferred_subtitle_lang)
        .build();
    {
        let state = state.clone();
        sub_lang_row.connect_changed(move |row| {
            state.borrow_mut().preferences.preferred_subtitle_lang = row.text().trim().to_string();
            state.borrow().save();
        });
    }
    langs.add(&sub_lang_row);
    page.add(&langs);

    dialog.add(&page);
    dialog.present(Some(parent));
}

pub fn apply_theme(pref: ThemePreference) {
    let mgr = adw::StyleManager::default();
    let scheme = match pref {
        ThemePreference::Dark => adw::ColorScheme::ForceDark,
        ThemePreference::System => adw::ColorScheme::Default,
        ThemePreference::Light => adw::ColorScheme::ForceLight,
    };
    mgr.set_color_scheme(scheme);
}
