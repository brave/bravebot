//! This build script gives the setup program and the launcher the app's icon, which Explorer shows
//! for each.
//!
//! A Windows program carries its icon as a resource. `zig rc` compiles icon.rc into an object
//! file, which is linked into both programs. The cross-build image has zig. Where zig is missing,
//! as in the lint of the Windows target on Linux, the programs are built without an icon, and
//! ui/scripts/check-windows-install.mjs fails on an installer built that way.

#![forbid(unsafe_code)]

use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() -> Result<(), String> {
    println!("cargo:rerun-if-changed=icon.rc");
    println!("cargo:rerun-if-changed=../../ui/build/icon.ico");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return Ok(());
    }
    let (Ok(arch), Some(out_dir)) = (env::var("CARGO_CFG_TARGET_ARCH"), env::var_os("OUT_DIR"))
    else {
        return Err("Cargo did not set CARGO_CFG_TARGET_ARCH and OUT_DIR".to_owned());
    };
    let object = PathBuf::from(out_dir).join("icon.o");
    #[expect(
        clippy::disallowed_methods,
        reason = "starts the resource compiler of the toolchain that builds the release, with no input but icon.rc"
    )]
    let compiled = Command::new("zig")
        .args([
            "rc",
            "/:output-format",
            "coff",
            "/:target",
            &arch,
            "--",
            "icon.rc",
        ])
        .arg(&object)
        .status();
    match compiled {
        Ok(status) if status.success() => {
            println!("cargo:rustc-link-arg-bins={}", object.display());
            Ok(())
        }
        Ok(status) => Err(format!("zig rc failed to compile icon.rc: {status}")),
        Err(error) => {
            println!(
                "cargo:warning=the Windows programs have no icon, because zig cannot be started: {error}"
            );
            Ok(())
        }
    }
}
