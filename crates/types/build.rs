//! Compiles Luau and what connects it to Rust.

#[cfg(windows)]
use std::path::PathBuf;

use std::{env, error::Error, fs, path::Path};

fn main() -> Result<(), Box<dyn Error>> {
    // SAFETY: The build script has started no other threads.
    #[cfg(windows)]
    unsafe {
        let output = env::var_os("OUT_DIR").ok_or("Cargo did not provide OUT_DIR")?;

        env::set_var(
            "OUT_DIR",
            Path::new(&output).components().collect::<PathBuf>(),
        );
    }

    let mut luau = cmake::Config::new(".");

    if env::var("CARGO_CFG_TARGET_ENV")? == "msvc" {
        let is_static = env::var("CARGO_CFG_TARGET_FEATURE")?
            .split(',')
            .any(|feature| feature == "crt-static");

        luau.define(
            "CMAKE_MSVC_RUNTIME_LIBRARY",
            if is_static {
                "MultiThreaded"
            } else {
                "MultiThreadedDLL"
            },
        )
        .cxxflag("/EHsc");

        match luau.get_profile() {
            "Release" | "RelWithDebInfo" => {
                luau.cxxflag("/O2");
            }

            "MinSizeRel" => {
                luau.cxxflag("/O1");
            }

            _ => {}
        }
    }

    let destination = luau
        .define("LUAU_BUILD_CLI", "OFF")
        .define("LUAU_BUILD_TESTS", "OFF")
        .build_target("Luau.Analysis")
        .build();

    let mut bridge = cxx_build::bridge("src/bridge.rs");

    for entry in fs::read_dir("native")? {
        let path = entry?.path();

        if path.extension().is_some_and(|extension| extension == "cpp") {
            bridge.file(path);
        }
    }

    bridge
        .file("allocator.cpp")
        .include(".")
        .include(env::var("DEP_MIMALLOC_INCLUDE")?)
        .std("c++17")
        .extra_warnings(false)
        .flag_if_supported("/EHsc");

    for component in ["Analysis", "Ast", "Common", "Compiler", "Config", "VM"] {
        bridge.include(Path::new("vendor/luau").join(component).join("include"));
    }

    bridge.compile("instar");

    println!(
        "cargo:rustc-link-search=native={}",
        destination.join("build/lib").display()
    );

    for library in [
        "Analysis", "Config", "Compiler", "Bytecode", "Ast", "VM", "Common",
    ] {
        println!("cargo:rustc-link-lib=static=Luau.{library}");
    }

    for path in [
        "CMakeLists.txt",
        "allocator.cpp",
        "src/bridge.rs",
        "native",
        "vendor/luau",
    ] {
        println!("cargo:rerun-if-changed={path}");
    }

    Ok(())
}
