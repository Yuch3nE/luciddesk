//! Produce the same Shader Model 4 blobs used by the D3D11 pipelines. Keeping
//! the compiler on the build host avoids loading it on the user's desktop.
use std::path::Path;
use windows::{
    Win32::Graphics::Direct3D::{Fxc::D3DCompile, ID3DBlob},
    core::{PCSTR, s},
};

pub(super) fn compile(out: &Path) {
    for (name, file) in [
        ("glass", "src/pane/acrylic/refraction/glass.hlsl"),
        ("shadow", "src/pane/render/text_layer/shadow.hlsl"),
    ] {
        println!("cargo:rerun-if-changed={file}");
        let source = std::fs::read(file).unwrap_or_else(|error| panic!("{file}: {error}"));
        for (stage, entry, profile) in [
            ("vertex", s!("vertex"), s!("vs_4_0")),
            ("pixel", s!("pixel"), s!("ps_4_0")),
        ] {
            let (mut code, mut messages) = (None, None);
            // D3DCOMPILE_OPTIMIZATION_LEVEL3. The sources have no includes or defines.
            let result = unsafe {
                D3DCompile(
                    source.as_ptr().cast(),
                    source.len(),
                    PCSTR::null(),
                    None,
                    None,
                    entry,
                    profile,
                    1 << 15,
                    0,
                    &raw mut code,
                    Some(&raw mut messages),
                )
            };
            if let Some(log) = messages {
                for line in String::from_utf8_lossy(bytes(&log))
                    .trim_end_matches('\0')
                    .lines()
                {
                    println!("cargo:warning={file} ({stage}) {line}");
                }
            }
            result.unwrap_or_else(|error| panic!("failed to compile {file} ({stage}): {error}"));
            let code = code.expect("D3DCompile did not return shader bytecode");
            std::fs::write(out.join(format!("{name}.{stage}.cso")), bytes(&code))
                .expect("failed to write compiled shader");
        }
    }
}

fn bytes(blob: &ID3DBlob) -> &[u8] {
    // The blob owns this buffer and stays alive for the entire borrow.
    unsafe { std::slice::from_raw_parts(blob.GetBufferPointer().cast(), blob.GetBufferSize()) }
}
