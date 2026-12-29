fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        // The host loads the DLL by path. Avoid unused import files and LINK's localized banner.
        println!("cargo:rustc-link-arg-cdylib=/NOIMPLIB");
        println!("cargo:rustc-link-arg-cdylib=/NOEXP");
    }
}
