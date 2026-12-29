fn main() {
    let manifest = std::path::PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap())
        .join("native-controls.manifest");
    println!("cargo:rerun-if-changed=native-controls.manifest");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        // Native Shell-view unit tests also require v6 common controls, just as
        // the injected DLL and examples do. Apply the same manifest to tests.
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg=/MANIFESTINPUT:{}", manifest.display());

        // The hook is resolved with GetProcAddress. Skip unused import files
        // and LINK's localized creation message, keeping real diagnostics.
        println!("cargo:rustc-link-arg-cdylib=/NOIMPLIB");
        println!("cargo:rustc-link-arg-cdylib=/NOEXP");
    }
}
