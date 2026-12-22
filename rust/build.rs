//! Compile the SQLite3 Multiple Ciphers amalgamation, and prepare the app icon.
//!
//! The game's metadata database is encrypted with SQLite3MC, and no mature Rust
//! wrapper exists (see `docs/STATUS.md`). `sqlite3mc-src` ships the untouched
//! amalgamation; compiling it here keeps the source pinned by `Cargo.lock` while
//! every flag stays ours.
//!
//! The icon takes two forms because two different parts of Windows read it:
//!   assets/icon.ico -> a Win32 resource in the executable (Explorer, shortcuts,
//!                      taskbar, the installer's uninstall entry)
//!   assets/icon.png -> raw RGBA written to OUT_DIR, which the window sets at runtime
//!                      with `with_window_icon` so the title bar and taskbar match.

fn main() {
    let directory = sqlite3mc_src::source_dir();
    let source = directory.join(sqlite3mc_src::SOURCE_FILE);
    println!("cargo:rerun-if-changed={}", source.display());

    cc::Build::new()
        .file(&source)
        .include(directory)
        .define("SQLITE3MC_STATIC", None)
        .define("SQLITE_THREADSAFE", "0")
        .define("SQLITE_OMIT_LOAD_EXTENSION", None)
        .warnings(false)
        .compile("sqlite3mc");

    prepare_icon();
}

/// Decodes the PNG into the flat RGBA buffer `tao::window::Icon::from_rgba` wants.
fn prepare_icon() {
    let png_path = std::path::Path::new("assets").join("icon.png");
    println!("cargo:rerun-if-changed={}", png_path.display());

    let file = std::fs::File::open(&png_path)
        .unwrap_or_else(|error| panic!("icon source {} unreadable: {error}", png_path.display()));
    let mut decoder = png::Decoder::new(std::io::BufReader::new(file));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().expect("icon png header");
    let mut buffer = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buffer).expect("icon png frame");
    buffer.truncate(info.buffer_size());

    // RGBA is what the window API wants; a palette or grayscale PNG has to be widened.
    let rgba: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => buffer,
        png::ColorType::Rgb => {
            let mut wide = Vec::with_capacity(buffer.len() / 3 * 4);
            for pixel in buffer.chunks(3) {
                if let [r, g, b] = pixel {
                    wide.extend_from_slice(&[*r, *g, *b, 255]);
                }
            }
            wide
        }
        other => panic!("icon must be RGB or RGBA, got {other:?}"),
    };

    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    std::fs::write(out.join("icon.rgba"), &rgba).expect("write icon.rgba");
    println!("cargo:rustc-env=ICON_WIDTH={}", info.width);
    println!("cargo:rustc-env=ICON_HEIGHT={}", info.height);

    #[cfg(windows)]
    {
        let ico = std::path::Path::new("..").join("packaging").join("windows").join("umml.ico");
        println!("cargo:rerun-if-changed={}", ico.display());
        let mut resource = winres::WindowsResource::new();
        resource.set_icon(ico.to_str().expect("icon path"));
        resource
            .compile()
            .expect("embed assets/icon.ico as a Win32 resource");
    }
}
