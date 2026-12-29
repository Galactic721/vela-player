# Vela

A minimal, modern media player written in **Rust** with **GTK4 + Libadwaita**, powered by a stripped-down **`libvlc` 4.0** engine from a companion VLC fork.

## Architecture

- **`vlc-minimal` (fork of `videolan/vlc` `master`):** Builds only `libvlc.so.12` + essential playback/subtitle/hardware-decode plugins via `scripts/meson-minimal.ini`. Strips Qt, Skins2, Lua, HTTP/RC servers, VLM, streaming outputs, encoders, TV tuners, capture cards, visualizations, gimmick filters, **audio equalizer**, **DVD/Blu-ray/CD disc playback**, and **Chromecast**.
- **`vela-player` (this repo):**
  - `crates/libvlc-sys` — Thin Rust FFI bindings verified directly against VLC 4.0 (`ABI 12`) headers.
  - `crates/player-core` — Safe playback engine wrapper (`libvlc_media_player_cbs`), triple-buffered OpenGL FBO bridge (`libvlc_video_set_output_callbacks`), queue/playlist with sibling auto-discovery, and XDG JSON resume/preferences persistence.
  - `crates/vela-app` — Dark-first GTK4/Libadwaita UI with auto-hiding floating pill OSD, drag-and-drop media & subtitles, track/aspect-ratio popover, speed controls, queue sidebar, shortcuts overlay, screenshot button, and idle inhibition.

## Installing via Flatpak

Once GitHub Actions publishes the repo & release (replace `Galactic721` with your GitHub username):

```bash
# Auto-updating GitHub Pages Flatpak repo
flatpak install --user https://Galactic721.github.io/vela-player/vela.flatpakref

# Or single-file bundle from GitHub Releases
flatpak install --user ./vela-x86_64.flatpak
```

## Building Locally

### 1. Build stripped `libvlc` 4.0 (from companion fork)

```bash
cd ../vlc-minimal
./scripts/build-libvlc.sh
```

### 2. Build Vela against stripped `libvlc`

```bash
LIBVLC_DIR=../vlc-minimal/build-minimal/install cargo build --release -p vela-app --features libvlc
```

### 3. Build / test the UI without compiling VLC (mock backend)

```bash
cargo test --no-default-features -p player-core --features player-core/mock
cargo run --no-default-features -p vela-app --features vela-app/mock
```

## Note on Naming & License

- **License:** GPL-3.0-or-later (compatible with VLC / `libvlc` GPLv2+).
- **Branding:** Replace `Galactic721` in `flatpak/`, `data/`, and `Cargo.toml` with your GitHub username before publishing. Vela uses original branding and icon to respect VideoLAN's VLC trademark.
