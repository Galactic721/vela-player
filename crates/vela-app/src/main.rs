mod app_window;
mod gl_video;
mod prefs;
mod shortcuts;

use adw::prelude::*;
use app_window::VelaWindow;
use gtk::{gdk, gio};

const APP_ID: &str = "io.github.Galactic721.Vela";

fn main() -> glib::ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let app = adw::Application::builder()
        .application_id(APP_ID)
        .flags(gio::ApplicationFlags::HANDLES_OPEN)
        .build();

    app.connect_startup(|_| load_css());

    app.connect_activate(|app| {
        let win = VelaWindow::new(app);
        win.window.present();
    });

    app.connect_open(|app, files, _| {
        let win = VelaWindow::new(app);
        win.window.present();
        if let Some(first) = files.first() {
            if let Some(path) = first.path() {
                win.open_path(&path);
            } else {
                let uri = first.uri();
                win.open_url(&uri);
            }
        }
    });

    app.run()
}

fn load_css() {
    let provider = gtk::CssProvider::new();
    provider.load_from_string(include_str!("style.css"));
    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}
