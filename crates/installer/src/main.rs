#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;
use tauri::AppHandle;
use tauri_plugin_dialog::DialogExt;
use winreg::enums::*;
use winreg::RegKey;

const PAYLOAD_BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/payload_embed.bin"));
const WEBVIEW2_LOADER_BYTES: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/webview2_loader.dll"));
const ICON_BYTES: &[u8] = include_bytes!("../../../assets/icons/icon.ico");

#[derive(Debug, Clone, Serialize)]
struct InstallerDefaults {
    install_dir: String,
    data_root: String,
    has_embedded_payload: bool,
    payload_size_mb: f64,
}

#[derive(Debug, Clone, Deserialize)]
struct InstallRequest {
    install_dir: String,
    data_root: String,
    desktop_shortcut: bool,
    start_menu_shortcut: bool,
    launch_after: bool,
}

#[derive(Debug, Clone, Serialize)]
struct InstallResponse {
    exe_path: String,
    data_root: String,
}

#[derive(Debug, Clone, Serialize)]
struct BootstrapPayload {
    data_root: String,
    install_dir: String,
    setup_completed: bool,
}

fn resolve_external_file(env_key: &str, sibling_name: &str) -> Option<PathBuf> {
    if let Ok(path) = std::env::var(env_key) {
        let p = PathBuf::from(path);
        if p.is_file() {
            return Some(p);
        }
    }
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join(sibling_name)))
        .filter(|p| p.is_file())
}

#[tauri::command]
async fn pick_folder(title: Option<String>, app: AppHandle) -> Result<Option<String>, String> {
    let (tx, rx) = std::sync::mpsc::channel();
    let mut dialog = app.dialog().file();
    if let Some(t) = title {
        dialog = dialog.set_title(&t);
    }
    dialog.pick_folder(move |res| {
        let _ = tx.send(res.map(|p| p.to_string()));
    });
    rx.recv().map_err(|e| e.to_string())
}

#[tauri::command]
fn get_defaults() -> InstallerDefaults {
    let local = dirs::data_local_dir().unwrap_or_else(|| PathBuf::from(r"C:\Program Files"));
    let install_dir = local.join("Programs").join("OpenLauncher");
    let data_root = install_dir.join("data");
    let (has_embedded_payload, payload_size_bytes) = if !PAYLOAD_BYTES.is_empty() {
        (true, PAYLOAD_BYTES.len() as u64)
    } else if let Some(src) = resolve_external_file("OL_PAYLOAD_SOURCE", "OpenLauncher.exe") {
        let len = std::fs::metadata(&src).map(|m| m.len()).unwrap_or(0);
        (true, len)
    } else {
        (false, 0)
    };
    InstallerDefaults {
        install_dir: install_dir.to_string_lossy().to_string(),
        data_root: data_root.to_string_lossy().to_string(),
        has_embedded_payload,
        payload_size_mb: (payload_size_bytes as f64) / (1024.0 * 1024.0),
    }
}

#[tauri::command]
fn run_install(req: InstallRequest, app: AppHandle) -> Result<InstallResponse, String> {
    let install_dir = PathBuf::from(req.install_dir.trim());
    let data_root = PathBuf::from(req.data_root.trim());
    if install_dir.as_os_str().is_empty() || data_root.as_os_str().is_empty() {
        return Err("Укажите обе папки: установки и данных".to_string());
    }

    std::fs::create_dir_all(&install_dir)
        .map_err(|e| format!("Не удалось создать папку установки: {e}"))?;
    for sub in [
        "shared/assets",
        "shared/libraries",
        "shared/versions",
        "shared/runtimes",
        "shared/cache",
        "instances",
    ] {
        std::fs::create_dir_all(data_root.join(sub))
            .map_err(|e| format!("Не удалось создать папку данных: {e}"))?;
    }

    let target_exe = install_dir.join("OpenLauncher.exe");
    let target_ico = install_dir.join("icon.ico");
    std::fs::write(&target_ico, ICON_BYTES)
        .map_err(|e| format!("Не удалось записать icon.ico: {e}"))?;
    if !WEBVIEW2_LOADER_BYTES.is_empty() {
        std::fs::write(install_dir.join("WebView2Loader.dll"), WEBVIEW2_LOADER_BYTES)
            .map_err(|e| format!("Не удалось записать WebView2Loader.dll: {e}"))?;
    } else if let Some(src) = resolve_external_file("OL_WV2_LOADER_SOURCE", "WebView2Loader.dll") {
        std::fs::copy(src, install_dir.join("WebView2Loader.dll"))
            .map_err(|e| format!("Не удалось скопировать WebView2Loader.dll: {e}"))?;
    }

    if !PAYLOAD_BYTES.is_empty() {
        std::fs::write(&target_exe, PAYLOAD_BYTES)
            .map_err(|e| format!("Не удалось записать OpenLauncher.exe: {e}"))?;
    } else if let Some(src) = resolve_external_file("OL_PAYLOAD_SOURCE", "OpenLauncher.exe") {
        std::fs::copy(&src, &target_exe)
            .map_err(|e| format!("Не удалось скопировать OpenLauncher.exe: {e}"))?;
    } else {
        return Err(
            "В установщик не встроен OpenLauncher.exe и рядом с установщиком файл не найден"
                .to_string(),
        );
    }

    // Write bootstrap pointer read by OpenLauncher.exe
    let bs_dir = dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("OpenLauncher");
    std::fs::create_dir_all(&bs_dir)
        .map_err(|e| format!("Не удалось создать bootstrap-папку: {e}"))?;
    let bs = BootstrapPayload {
        data_root: data_root.to_string_lossy().to_string(),
        install_dir: install_dir.to_string_lossy().to_string(),
        setup_completed: true,
    };
    let bs_json = serde_json::to_string_pretty(&bs).map_err(|e| e.to_string())?;
    std::fs::write(bs_dir.join("bootstrap.json"), bs_json)
        .map_err(|e| format!("Не удалось сохранить bootstrap.json: {e}"))?;

    // Write uninstall helper script & HKCU Uninstall entry (no admin required)
    let uninstall_ps1 = install_dir.join("uninstall.ps1");
    let script = format!(
        "Remove-Item -LiteralPath '{}' -Recurse -Force -ErrorAction SilentlyContinue\nRemove-Item -LiteralPath 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\OpenLauncher' -Recurse -Force -ErrorAction SilentlyContinue\nRemove-Item -LiteralPath ([Environment]::GetFolderPath('Desktop') + '\\OpenLauncher.lnk') -Force -ErrorAction SilentlyContinue\nRemove-Item -LiteralPath ([Environment]::GetFolderPath('Programs') + '\\OpenLauncher.lnk') -Force -ErrorAction SilentlyContinue\n",
        install_dir.to_string_lossy().replace('\'', "''")
    );
    let _ = std::fs::write(&uninstall_ps1, script);
    let _ = register_uninstaller(&install_dir, &target_exe, &target_ico, &uninstall_ps1);

    // Shortcuts
    if req.desktop_shortcut {
        if let Some(desktop) = dirs::desktop_dir() {
            let _ = create_shortcut(&desktop.join("OpenLauncher.lnk"), &target_exe, &install_dir, &target_ico);
        }
    }
    if req.start_menu_shortcut {
        if let Some(roaming) = dirs::data_dir() {
            let programs = roaming.join("Microsoft\\Windows\\Start Menu\\Programs");
            let _ = std::fs::create_dir_all(&programs);
            let _ = create_shortcut(&programs.join("OpenLauncher.lnk"), &target_exe, &install_dir, &target_ico);
        }
    }

    if req.launch_after {
        let _ = Command::new(&target_exe).current_dir(&install_dir).spawn();
    }

    // Close installer automatically 3 seconds after successful installation.
    let app_close = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(3));
        app_close.exit(0);
    });

    Ok(InstallResponse {
        exe_path: target_exe.to_string_lossy().to_string(),
        data_root: data_root.to_string_lossy().to_string(),
    })
}

fn create_shortcut(lnk_path: &Path, target: &Path, work_dir: &Path, icon: &Path) -> std::io::Result<()> {
    let ps = format!(
        "$ws = New-Object -ComObject WScript.Shell; $s = $ws.CreateShortcut('{}'); $s.TargetPath = '{}'; $s.WorkingDirectory = '{}'; $s.IconLocation = '{}'; $s.Save()",
        lnk_path.to_string_lossy().replace('\'', "''"),
        target.to_string_lossy().replace('\'', "''"),
        work_dir.to_string_lossy().replace('\'', "''"),
        icon.to_string_lossy().replace('\'', "''"),
    );
    let mut cmd = Command::new("powershell");
    cmd.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &ps]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let _ = cmd.output()?;
    Ok(())
}

fn register_uninstaller(
    install_dir: &Path,
    exe: &Path,
    ico: &Path,
    uninstall_ps1: &Path,
) -> Result<(), std::io::Error> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) =
        hkcu.create_subkey(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\OpenLauncher")?;
    key.set_value("DisplayName", &"OpenLauncher")?;
    key.set_value("DisplayVersion", &env!("CARGO_PKG_VERSION"))?;
    key.set_value("Publisher", &"OpenLauncher")?;
    key.set_value("InstallLocation", &install_dir.to_string_lossy().to_string())?;
    key.set_value("DisplayIcon", &ico.to_string_lossy().to_string())?;
    let uninst = format!(
        "powershell.exe -NoProfile -ExecutionPolicy Bypass -File \"{}\"",
        uninstall_ps1.display()
    );
    key.set_value("UninstallString", &uninst)?;
    key.set_value("NoModify", &1u32)?;
    key.set_value("NoRepair", &1u32)?;
    let _ = exe;
    Ok(())
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![pick_folder, get_defaults, run_install])
        .run(tauri::generate_context!())
        .expect("error running OpenLauncher Setup");
}
