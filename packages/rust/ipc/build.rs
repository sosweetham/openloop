//! Compiles the NSXPC protocol (objc/OpenLoopIPC.m) with Xcode's clang and SDK.

use std::env;
use std::process::Command;

const SOURCE: &str = "objc/OpenLoopIPC.m";

// Pinned like scripts/openxr-sdk.sh: the Command Line Tools can ship an SDK newer than their own
// linker understands.
const XCODE: &str = "/Applications/Xcode.app/Contents/Developer";

fn main() {
    println!("cargo:rerun-if-changed={SOURCE}");
    println!("cargo:rerun-if-env-changed=DEVELOPER_DIR");
    println!("cargo:rerun-if-env-changed=OPENLOOP_TEAM_ID");
    let macos = env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos");
    let team = env::var("OPENLOOP_TEAM_ID").unwrap_or_default();
    // An Apple team ID is ten upper-case letters and digits.
    assert!(
        team.is_empty()
            || (team.len() == 10
                && team
                    .bytes()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())),
        "OPENLOOP_TEAM_ID {team:?} is not an Apple team ID"
    );
    println!("cargo:rustc-env=OPENLOOP_TEAM_ID={team}");
    if team.is_empty() && macos {
        println!(
            "cargo:warning=OPENLOOP_TEAM_ID is not set: the runtime will accept a openloopd by its signing identifier alone. scripts/signing.sh sets it from your Apple Development certificate."
        );
    }
    if !macos {
        return;
    }

    let developer_dir = env::var("DEVELOPER_DIR").unwrap_or_else(|_| XCODE.to_owned());
    let xcrun = |args: &[&str]| {
        let out = Command::new("xcrun")
            .env("DEVELOPER_DIR", &developer_dir)
            .args(args)
            .output()
            .expect("run xcrun");
        assert!(
            out.status.success(),
            "xcrun {args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout)
            .expect("xcrun output")
            .trim()
            .to_owned()
    };
    let sdk = xcrun(&["--sdk", "macosx", "--show-sdk-path"]);
    let clang = xcrun(&["--sdk", "macosx", "-f", "clang"]);
    let ar = xcrun(&["--sdk", "macosx", "-f", "ar"]);

    cc::Build::new()
        .file(SOURCE)
        .compiler(&clang)
        .archiver(&ar)
        .env("DEVELOPER_DIR", &developer_dir)
        .env("SDKROOT", &sdk)
        .flag("-fobjc-arc")
        .warnings(true)
        .extra_warnings(true)
        .compile("openloop_ipc_objc");

    println!("cargo:rustc-link-lib=framework=Foundation");
}
