fn main() {
    // Rust's path remapping does not affect the Mach-O install name set by the linker.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo::rustc-link-arg-cdylib=-Wl,-install_name,@rpath/libresona_audio.dylib");
    }
}
