use std::{env, fs, path::PathBuf, process::Command};

/// The icon, the manifest and the version go in through the SDK's own resource compiler.
fn main() {
    println!("cargo:rerun-if-changed=assets");
    println!("cargo:rerun-if-env-changed=CARGO_PKG_VERSION");
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let text = fs::read_to_string("assets/oyshot.rc").unwrap().replace("@VERSION@", &version).replace("@COMMAS@", &version.replace('.', ","));
    fs::write(out.join("oyshot.rc"), text).unwrap();
    let rc = fs::read_dir("C:/Program Files (x86)/Windows Kits/10/bin")
        .expect("the Windows SDK")
        .filter_map(|d| Some(d.ok()?.path().join("x64/rc.exe")))
        .filter(|p| p.exists())
        .max()
        .expect("rc.exe of the Windows SDK");
    let done = Command::new(rc).args(["/nologo", "/i", "assets", "/fo"]).arg(out.join("oyshot.res")).arg(out.join("oyshot.rc")).status().unwrap();
    assert!(done.success(), "rc.exe failed");
    println!("cargo:rustc-link-arg-bins={}", out.join("oyshot.res").display());
}
