use cudarc::nvrtc::{CompileOptions, compile_ptx_with_opts};
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=kernels/terrain.cu");
    println!("cargo:rerun-if-changed=native/interop.cpp");
    println!("cargo:rerun-if-changed=native/view.cpp");
    println!("cargo:rerun-if-changed=kernels/terrain.h");
    println!("cargo:rerun-if-changed=kernels/scene.cuh");
    println!("cargo:rerun-if-changed=kernels/hud.cuh");
    println!("cargo:rerun-if-changed=kernels/pose.cuh");
    println!("cargo:rerun-if-env-changed=CUDA_PATH");
    let toolkit = PathBuf::from(
        std::env::var_os("CUDA_PATH").expect("CUDA_PATH must point to the CUDA toolkit"),
    );
    println!(
        "cargo:rustc-link-search=native={}",
        toolkit.join("lib/x64").display()
    );
    cc::Build::new()
        .cpp(true)
        .include(toolkit.join("include"))
        .include("kernels")
        .flag("/utf-8")
        .flag("/std:c++17")
        .file("native/interop.cpp")
        .file("native/view.cpp")
        .compile("rush_interop");
    for lib in [
        "gdi32",
        "user32",
        "ole32",
        "mfplat",
        "mfreadwrite",
        "mfuuid",
    ] {
        println!("cargo:rustc-link-lib={lib}");
    }
    println!("cargo:rustc-link-lib=cudart");

    // NVRTC compiles just the device code in-process. Only MSVC sees Win32
    // and COM headers. Embed the resulting PTX in the Rust executable.
    let opts = CompileOptions {
        arch: Some("compute_89"),
        include_paths: vec!["kernels".into()],
        ..Default::default()
    };
    let ptx = compile_ptx_with_opts(include_str!("kernels/terrain.cu"), opts)
        .expect("NVRTC failed to compile terrain.cu");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    std::fs::write(out.join("terrain.ptx"), ptx.to_src() + "\0").unwrap();
}
