//! Compile the SQLite3 Multiple Ciphers amalgamation.
//!
//! The game's metadata database is encrypted with SQLite3MC, and no mature Rust
//! wrapper exists (see `docs/STATUS.md`). `sqlite3mc-src` ships the untouched
//! amalgamation; compiling it here keeps the source pinned by `Cargo.lock` while
//! every flag stays ours.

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
}
