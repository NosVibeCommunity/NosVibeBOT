//! Builds apps/dll with CMake and exposes the resulting DLL path to the crate
//! (`NOSVIBEBOT_DLL_PATH`), where it is embedded with `include_bytes!`. Also links the DLL's
//! reading code into the app itself. The link directives stay here, with the `extern "C"`
//! block they are for (src/peek.rs).

use std::{
    env,
    path::{Path, PathBuf},
    process::Command,
};

fn run(cmd: &mut Command) {
    let status = cmd.status().unwrap_or_else(|e| panic!("failed to start {cmd:?}: {e} (is CMake on PATH?)"));
    assert!(status.success(), "{cmd:?} failed with {status}");
}

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let dll_src = manifest_dir.join("../../apps/dll");
    let build_dir = PathBuf::from(env::var("OUT_DIR").unwrap()).join("dll");

    // The DLL's architecture must match the *target process*, not this app.
    // Win32 = 32-bit (default), x64 = 64-bit.
    let arch = env::var("NOSVIBEBOT_DLL_ARCH").unwrap_or_else(|_| "Win32".into());
    let config = if env::var("PROFILE").as_deref() == Ok("release") { "Release" } else { "Debug" };

    println!("cargo:rerun-if-changed={}", dll_src.join("CMakeLists.txt").display());
    println!("cargo:rerun-if-changed={}", dll_src.join("src").display());
    println!("cargo:rerun-if-env-changed=NOSVIBEBOT_DLL_ARCH");

    run(Command::new("cmake").arg("-S").arg(&dll_src).arg("-B").arg(&build_dir).args(["-A", &arch]));
    run(Command::new("cmake").arg("--build").arg(&build_dir).args(["--config", config, "--target", "nosvibebot_dll"]));

    let dll = build_dir.join(config).join("nosvibebot.dll");
    assert!(dll.exists(), "expected DLL at {}", dll.display());
    println!("cargo:rustc-env=NOSVIBEBOT_DLL_PATH={}", dll.display());
    println!("cargo:rustc-env=NOSVIBEBOT_DLL_ARCH={arch}");

    link_reader(&dll_src, &PathBuf::from(env::var("OUT_DIR").unwrap()).join("reader"));
}

/// Builds the DLL's reading code as a static library for this app's own architecture and
/// links it in (see apps/dll/src/peek/peek.hpp). Always the Release configuration: Rust
/// links the release C runtime in every profile, and the library must use the same one:
/// the static one when Rust links that (`crt-static`, .cargo/config.toml), else the DLL one.
fn link_reader(dll_src: &Path, build_dir: &Path) {
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("x86") => "Win32",
        _ => "x64",
    };
    let crt_static = env::var("CARGO_CFG_TARGET_FEATURE").is_ok_and(|features| features.split(',').any(|f| f == "crt-static"));
    let crt = if crt_static { "-DNOSVIBEBOT_APP_CRT=OFF" } else { "-DNOSVIBEBOT_APP_CRT=ON" };
    run(Command::new("cmake").arg("-S").arg(dll_src).arg("-B").arg(build_dir).args(["-A", arch, crt]));
    run(Command::new("cmake").arg("--build").arg(build_dir).args(["--config", "Release", "--target", "nosvibebot_reader"]));

    println!("cargo:rustc-link-search=native={}", build_dir.join("Release").display());
    println!("cargo:rustc-link-lib=static=nosvibebot_reader");
    println!("cargo:rustc-link-lib=static=nosvibebot_layout");
}
