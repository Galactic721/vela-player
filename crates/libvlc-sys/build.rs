use std::env;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-env-changed=LIBVLC_DIR");
    println!("cargo:rerun-if-env-changed=LIBVLC_NO_LINK");

    // Allow type-checking and mock-backend builds when libvlc 4.0 is not yet installed.
    if env::var_os("LIBVLC_NO_LINK").is_some() {
        return;
    }

    if let Ok(dir) = env::var("LIBVLC_DIR") {
        let lib_dir = PathBuf::from(&dir).join("lib");
        if lib_dir.exists() {
            println!("cargo:rustc-link-search=native={}", lib_dir.display());
            println!("cargo:rustc-link-lib=dylib=vlc");
            println!("cargo:rustc-link-arg=-Wl,-rpath,{}", lib_dir.display());
            return;
        }
        println!(
            "cargo:warning=LIBVLC_DIR={} set, but {}/lib does not exist",
            dir, dir
        );
    }

    // Standard pkg-config discovery (used inside Flatpak and system installs).
    if pkg_config::Config::new()
        .atleast_version("4.0.0")
        .probe("libvlc")
        .is_ok()
    {
        return;
    }

    // Fallback: emit -lvlc directly only if explicitly requested; otherwise warn cleanly.
    println!("cargo:rustc-link-lib=dylib=vlc");
}
