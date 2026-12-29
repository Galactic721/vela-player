use gtk::prelude::*;

pub fn show_shortcuts_window(parent: &impl IsA<gtk::Window>) {
    let section = gtk::ShortcutsSection::builder()
        .section_name("shortcuts")
        .max_height(14)
        .build();

    let playback = gtk::ShortcutsGroup::builder().title("Playback").build();
    add(&playback, "space", "Play / Pause");
    add(&playback, "Left Right", "Seek backward / forward");
    add(&playback, "j l", "Seek −10s / +10s");
    add(&playback, "bracketleft bracketright", "Decrease / increase speed");
    add(&playback, "comma period", "Previous / next video frame");
    add(&playback, "n p", "Next / previous item in queue");
    section.append(&playback);

    let av = gtk::ShortcutsGroup::builder()
        .title("Audio, Subtitles & View")
        .build();
    add(&av, "Up Down", "Volume up / down (or scroll wheel)");
    add(&av, "m", "Mute / unmute");
    add(&av, "f", "Toggle fullscreen (double-click center)");
    add(&av, "c", "Cycle aspect ratio / fill crop");
    add(&av, "r", "Toggle total / remaining time");
    add(&av, "<Shift>l", "Cycle loop mode (Off / One / Queue)");
    add(&av, "s", "Cycle subtitle track");
    add(&av, "a", "Cycle audio track");
    add(&av, "g h", "Audio delay −50ms / +50ms");
    add(&av, "z x", "Subtitle delay −100ms / +100ms");
    add(&av, "<Shift>s", "Take screenshot");
    section.append(&av);

    let app = gtk::ShortcutsGroup::builder().title("Application").build();
    add(&app, "<Control>o", "Open file");
    add(&app, "<Control>l", "Open stream URL");
    add(&app, "<Control>p", "Toggle queue sidebar");
    add(&app, "<Control>comma", "Preferences");
    add(&app, "question", "Show keyboard shortcuts");
    add(&app, "Escape", "Exit fullscreen / close sidebar");
    section.append(&app);

    let win = gtk::ShortcutsWindow::builder()
        .transient_for(parent)
        .modal(true)
        .build();
    win.add_section(&section);
    win.present();
}

fn add(group: &gtk::ShortcutsGroup, accelerator: &str, title: &str) {
    let shortcut = gtk::ShortcutsShortcut::builder()
        .accelerator(accelerator)
        .title(title)
        .build();
    group.append(&shortcut);
}
