#[path = "../../build/shaders.rs"]
mod shaders;

fn main() {
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    println!("cargo:rerun-if-changed=../../build/shaders.rs");
    shaders::compile(&out, "src/materials/glass/glass.hlsl");
}
