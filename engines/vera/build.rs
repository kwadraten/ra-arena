// Match the Windows stack reserve of the VERA20K desktop loader. Debug
// scenario construction exceeds the default 1 MiB main-thread stack.
fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        match std::env::var("CARGO_CFG_TARGET_ENV").as_deref() {
            Ok("msvc") => println!("cargo::rustc-link-arg=/STACK:8388608"),
            Ok("gnu") => println!("cargo::rustc-link-arg=-Wl,--stack,8388608"),
            _ => {}
        }
    }
}
