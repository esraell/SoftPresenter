//! Compiles the bridge to the DeckLink driver, on a Mac and on Linux only. Windows' DeckLink
//! interface comes as an IDL file that needs Microsoft's MIDL compiler, so there the crate is
//! built without the bridge and behaves as on a computer without the driver.

fn main() {
    println!("cargo::rerun-if-changed=bridge/bridge.cpp");
    println!("cargo::rerun-if-changed=build.rs");
    // The system being built for, not the one building: a check for Windows made on a Mac
    // must not compile the bridge.
    let target = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let headers = match target.as_str() {
        "macos" => "Mac",
        "linux" => "Linux",
        _ => return,
    };
    // This crate's folder as Cargo gives it to the run, not as it was when the script was
    // compiled (`env!`): a build folder copied from another checkout keeps the compiled script,
    // which would otherwise look for the headers in that checkout, gone or out of date.
    let manifest = std::env::var_os("CARGO_MANIFEST_DIR").expect("Cargo sets CARGO_MANIFEST_DIR");
    let include = std::path::Path::new(&manifest).join("../../third_party/decklink-sdk").join(headers).join("include");
    println!("cargo::rerun-if-changed={}", include.display());
    cc::Build::new().cpp(true).std("c++17").include(&include).file("bridge/bridge.cpp").compile("sp_decklink_bridge");
    if target == "macos" {
        println!("cargo::rustc-link-lib=framework=CoreFoundation");
    } else {
        println!("cargo::rustc-link-lib=dylib=dl");
        println!("cargo::rustc-link-lib=dylib=pthread");
    }
}
