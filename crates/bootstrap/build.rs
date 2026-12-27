use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn stage_optional(out_dir: &Path, dest_name: &str, env_var: &str, fallbacks: &[&str]) {
    println!("cargo:rerun-if-env-changed={env_var}");
    let dest = out_dir.join(dest_name);

    let candidate = env::var(env_var)
        .ok()
        .filter(|v| !v.trim().is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            fallbacks
                .iter()
                .map(PathBuf::from)
                .find(|p| p.is_file())
        });

    if let Some(src) = candidate.filter(|p| p.is_file()) {
        println!("cargo:rerun-if-changed={}", src.display());
        fs::copy(&src, &dest).unwrap_or_else(|e| {
            panic!("failed copying {} -> {}: {e}", src.display(), dest.display())
        });
    } else {
        fs::write(&dest, &[]).unwrap_or_else(|e| {
            panic!("failed writing empty marker {}: {e}", dest.display())
        });
    }
}

fn main() {
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR missing"));

    stage_optional(
        &out_dir,
        "setup_ui.bin",
        "OL_SETUP_UI_EXE",
        &["../../target/release/OpenLauncher-Setup-UI.exe"],
    );
    stage_optional(
        &out_dir,
        "payload_exe.bin",
        "OL_PAYLOAD_EXE",
        &["../../target/release/OpenLauncher.exe"],
    );
    stage_optional(
        &out_dir,
        "webview2_loader.dll",
        "OL_WEBVIEW2_LOADER",
        &["../../target/release/WebView2Loader.dll"],
    );
    stage_optional(
        &out_dir,
        "wv2_bootstrapper.exe",
        "OL_WEBVIEW2_BOOTSTRAPPER",
        &[
            "../../target/release/MicrosoftEdgeWebview2Setup.exe",
            "../../assets/webview2/MicrosoftEdgeWebview2Setup.exe",
        ],
    );

    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let icon = PathBuf::from("../../assets/icons/icon.ico");
        let mut res = tauri_winres::WindowsResource::new();
        if icon.is_file() {
            println!("cargo:rerun-if-changed={}", icon.display());
            res.set_icon("../../assets/icons/icon.ico");
        }
        res.set("ProductName", "OpenLauncher Setup");
        res.set("FileDescription", "OpenLauncher Setup");
        if let Err(e) = res.compile() {
            eprintln!("tauri-winres failed: {e}");
            std::process::exit(1);
        }
    }
}
