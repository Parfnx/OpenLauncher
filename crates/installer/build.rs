use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-env-changed=OL_PAYLOAD_EXE");
    println!("cargo:rerun-if-env-changed=OL_SKIP_EMBED_PAYLOAD");
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let dest = out_dir.join("payload_embed.bin");
    let wv2_dest = out_dir.join("webview2_loader.dll");

    let skip_embed = env::var("OL_SKIP_EMBED_PAYLOAD").as_deref() == Ok("1");
    if skip_embed {
        fs::write(&dest, &[]).expect("failed writing empty payload marker");
        fs::write(&wv2_dest, &[]).expect("failed writing empty webview2 marker");
        tauri_build::build();
        return;
    }

    let candidate = env::var("OL_PAYLOAD_EXE")
        .ok()
        .map(PathBuf::from)
        .or_else(|| {
            let p = PathBuf::from("payload/OpenLauncher.exe");
            p.exists().then_some(p)
        })
        .or_else(|| {
            let p = PathBuf::from("../../target/release/OpenLauncher.exe");
            p.exists().then_some(p)
        });

    if let Some(src) = candidate.filter(|p| p.is_file()) {
        println!("cargo:rerun-if-changed={}", src.display());
        fs::copy(&src, &dest).expect("failed copying payload exe");
    } else {
        fs::write(&dest, &[]).expect("failed writing empty payload marker");
    }

    let wv2_src = PathBuf::from("../../target/release/WebView2Loader.dll");
    if wv2_src.is_file() {
        println!("cargo:rerun-if-changed={}", wv2_src.display());
        fs::copy(&wv2_src, &wv2_dest).expect("failed copying WebView2Loader.dll");
    } else {
        fs::write(&wv2_dest, &[]).expect("failed writing empty webview2 marker");
    }

    tauri_build::build();
}
