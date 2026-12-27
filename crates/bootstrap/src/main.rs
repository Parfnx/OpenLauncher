// language: Rust, file: crates/bootstrap/src/main.rs, target: Windows 10/11 x64 (MSVC & GNU)
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::ffi::c_void;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{exit, Command};
use std::ptr::{null, null_mut};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use winreg::enums::*;
use winreg::RegKey;

const SETUP_UI_BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/setup_ui.bin"));
const PAYLOAD_BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/payload_exe.bin"));
const WV2_LOADER_BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/webview2_loader.dll"));
const WV2_SETUP_BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/wv2_bootstrapper.exe"));

const WV2_CLIENT_GUID: &str = r"{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";
const WV2_BOOTSTRAPPER_URL: &str = "https://go.microsoft.com/fwlink/p/?LinkId=2124703";
const WV2_MIN_BOOTSTRAPPER_BYTES: u64 = 500_000;
const ERROR_SUCCESS_REBOOT_REQUIRED: i32 = 3010;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

type HWND = *mut c_void;
type HINSTANCE = *mut c_void;
type HICON = *mut c_void;
type HCURSOR = *mut c_void;
type HBRUSH = *mut c_void;
type HMENU = *mut c_void;
type HDC = *mut c_void;
type HFONT = *mut c_void;
type HGDIOBJ = *mut c_void;

#[repr(C)]
struct POINT {
    x: i32,
    y: i32,
}

#[repr(C)]
struct MSG {
    hwnd: HWND,
    message: u32,
    w_param: usize,
    l_param: isize,
    time: u32,
    pt: POINT,
}

#[repr(C)]
struct WNDCLASSW {
    style: u32,
    lpfn_wnd_proc: Option<unsafe extern "system" fn(HWND, u32, usize, isize) -> isize>,
    cb_cls_extra: i32,
    cb_wnd_extra: i32,
    h_instance: HINSTANCE,
    h_icon: HICON,
    h_cursor: HCURSOR,
    hbr_background: HBRUSH,
    lpsz_menu_name: *const u16,
    lpsz_class_name: *const u16,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(lp_module_name: *const u16) -> HINSTANCE;
}

#[link(name = "gdi32")]
extern "system" {
    fn CreateSolidBrush(color: u32) -> HBRUSH;
    fn CreateFontW(
        c_height: i32,
        c_width: i32,
        c_escapement: i32,
        c_orientation: i32,
        c_weight: i32,
        b_italic: u32,
        b_underline: u32,
        b_strike_out: u32,
        i_char_set: u32,
        i_out_precision: u32,
        i_clip_precision: u32,
        i_quality: u32,
        i_pitch_and_family: u32,
        psz_face_name: *const u16,
    ) -> HFONT;
    fn DeleteObject(ho: HGDIOBJ) -> i32;
    fn SetTextColor(hdc: HDC, color: u32) -> u32;
    fn SetBkColor(hdc: HDC, color: u32) -> u32;
    fn SetBkMode(hdc: HDC, mode: i32) -> i32;
}

#[link(name = "user32")]
extern "system" {
    fn RegisterClassW(lp_wnd_class: *const WNDCLASSW) -> u16;
    fn CreateWindowExW(
        dw_ex_style: u32,
        lp_class_name: *const u16,
        lp_window_name: *const u16,
        dw_style: u32,
        x: i32,
        y: i32,
        n_width: i32,
        n_height: i32,
        hwnd_parent: HWND,
        h_menu: HMENU,
        h_instance: HINSTANCE,
        lp_param: *mut c_void,
    ) -> HWND;
    fn DefWindowProcW(hwnd: HWND, msg: u32, w_param: usize, l_param: isize) -> isize;
    fn DestroyWindow(hwnd: HWND) -> i32;
    fn PostQuitMessage(n_exit_code: i32);
    fn PostMessageW(hwnd: HWND, msg: u32, w_param: usize, l_param: isize) -> i32;
    fn SendMessageW(hwnd: HWND, msg: u32, w_param: usize, l_param: isize) -> isize;
    fn GetMessageW(lp_msg: *mut MSG, hwnd: HWND, min: u32, max: u32) -> i32;
    fn TranslateMessage(lp_msg: *const MSG) -> i32;
    fn DispatchMessageW(lp_msg: *const MSG) -> isize;
    fn ShowWindow(hwnd: HWND, n_cmd_show: i32) -> i32;
    fn SetWindowTextW(hwnd: HWND, lp_string: *const u16) -> i32;
    fn SetWindowLongPtrW(hwnd: HWND, n_index: i32, dw_new_long: isize) -> isize;
    fn GetWindowLongPtrW(hwnd: HWND, n_index: i32) -> isize;
    fn LoadCursorW(h_instance: HINSTANCE, lp_cursor_name: *const u16) -> HCURSOR;
    fn LoadIconW(h_instance: HINSTANCE, lp_icon_name: *const u16) -> HICON;
    fn GetSystemMetrics(n_index: i32) -> i32;
    fn MessageBoxW(hwnd: HWND, text: *const u16, caption: *const u16, utype: u32) -> i32;
}

const WS_CAPTION: u32 = 0x00C0_0000;
const WS_SYSMENU: u32 = 0x0008_0000;
const WS_CHILD: u32 = 0x4000_0000;
const WS_VISIBLE: u32 = 0x1000_0000;
const SS_NOPREFIX: u32 = 0x0080;

const WM_DESTROY: u32 = 0x0002;
const WM_CLOSE: u32 = 0x0010;
const WM_SETFONT: u32 = 0x0030;
const WM_CTLCOLORSTATIC: u32 = 0x0138;
const WM_USER: u32 = 0x0400;
const WM_APP_STATUS: u32 = WM_USER + 1;
const WM_APP_DONE: u32 = WM_USER + 2;

const GWLP_USERDATA: i32 = -21;
const SM_CXSCREEN: i32 = 0;
const SM_CYSCREEN: i32 = 1;
const SW_SHOW: i32 = 5;
const TRANSPARENT: i32 = 1;
const MB_OK: u32 = 0x0000_0000;
const MB_ICONERROR: u32 = 0x0000_0010;
const IDC_ARROW: *const u16 = 32512usize as *const u16;

// COLORREF layout is 0x00BBGGRR.
const COLOR_BG: u32 = 0x0008_0808;
const COLOR_TEXT: u32 = 0x00F1_F3F3;
const COLOR_MUTED: u32 = 0x009E_A0A0;

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn show_error(msg: &str) {
    let text = to_wide(msg);
    let title = to_wide("Установка OpenLauncher — ошибка");
    unsafe {
        MessageBoxW(null_mut(), text.as_ptr(), title.as_ptr(), MB_OK | MB_ICONERROR);
    }
}

struct TempDirGuard(PathBuf);

impl TempDirGuard {
    fn create() -> Result<Self, String> {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("OpenLauncher-Setup-{}-{stamp}", std::process::id()));
        fs::create_dir_all(&dir)
            .map_err(|e| format!("Не удалось создать временную папку установки: {e}"))?;
        Ok(Self(dir))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        if !self.0.exists() {
            return;
        }
        for attempt in 0..15 {
            if fs::remove_dir_all(&self.0).is_ok() || !self.0.exists() {
                return;
            }
            if attempt < 14 {
                thread::sleep(Duration::from_millis(200));
            }
        }
    }
}

fn read_pv(root: &RegKey, subkey: &str, flags: u32) -> Option<String> {
    let key = root.open_subkey_with_flags(subkey, flags).ok()?;
    let pv: String = key.get_value("pv").ok()?;
    let trimmed = pv.trim();
    if trimmed.is_empty() || trimmed == "0.0.0.0" {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn detect_webview2_version() -> Option<String> {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let wow64_path = format!(r"SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{WV2_CLIENT_GUID}");
    let native_path = format!(r"SOFTWARE\Microsoft\EdgeUpdate\Clients\{WV2_CLIENT_GUID}");
    let hkcu_path = format!(r"Software\Microsoft\EdgeUpdate\Clients\{WV2_CLIENT_GUID}");

    read_pv(&hklm, &wow64_path, KEY_READ | KEY_WOW64_32KEY)
        .or_else(|| read_pv(&hklm, &wow64_path, KEY_READ))
        .or_else(|| read_pv(&hklm, &native_path, KEY_READ | KEY_WOW64_64KEY))
        .or_else(|| read_pv(&hklm, &native_path, KEY_READ | KEY_WOW64_32KEY))
        .or_else(|| read_pv(&hkcu, &hkcu_path, KEY_READ))
        .or_else(|| read_pv(&hkcu, &hkcu_path, KEY_READ | KEY_WOW64_32KEY))
}

fn download_webview2_bootstrapper(dest: &Path) -> Result<(), String> {
    let escaped = dest.to_string_lossy().replace('\'', "''");
    let script = format!(
        "$ErrorActionPreference = 'Stop'; \
         [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12; \
         Invoke-WebRequest -Uri '{WV2_BOOTSTRAPPER_URL}' -OutFile '{escaped}' -UseBasicParsing"
    );
    let mut cmd = Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &script]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let output = cmd
        .output()
        .map_err(|e| format!("Не удалось запустить PowerShell для загрузки WebView2: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr.trim();
        return Err(if detail.is_empty() {
            format!(
                "Не удалось скачать Microsoft Edge WebView2 Bootstrapper (код {:?}).",
                output.status.code()
            )
        } else {
            format!("Не удалось скачать Microsoft Edge WebView2 Bootstrapper: {detail}")
        });
    }
    let size = fs::metadata(dest).map(|m| m.len()).unwrap_or(0);
    if size < WV2_MIN_BOOTSTRAPPER_BYTES {
        return Err(format!(
            "Скачанный файл установщика WebView2 повреждён или неполон ({size} байт)."
        ));
    }
    Ok(())
}

struct SharedWorkerState {
    status: String,
    result: Option<Result<bool, String>>, // Ok(reboot_required)
}

struct WindowCtx {
    bg_brush: HBRUSH,
    title_hwnd: HWND,
    status_hwnd: HWND,
    shared: Arc<Mutex<SharedWorkerState>>,
    cancelled: bool,
}

unsafe extern "system" fn status_wnd_proc(
    hwnd: HWND,
    msg: u32,
    w_param: usize,
    l_param: isize,
) -> isize {
    let ctx_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WindowCtx;
    match msg {
        WM_CTLCOLORSTATIC if !ctx_ptr.is_null() => {
            let ctx = &*ctx_ptr;
            let hdc = w_param as HDC;
            let ctrl = l_param as HWND;
            SetBkMode(hdc, TRANSPARENT);
            SetBkColor(hdc, COLOR_BG);
            if ctrl == ctx.title_hwnd {
                SetTextColor(hdc, COLOR_TEXT);
            } else {
                SetTextColor(hdc, COLOR_MUTED);
            }
            ctx.bg_brush as isize
        }
        WM_APP_STATUS if !ctx_ptr.is_null() => {
            let ctx = &*ctx_ptr;
            if let Ok(guard) = ctx.shared.lock() {
                let wide = to_wide(&guard.status);
                SetWindowTextW(ctx.status_hwnd, wide.as_ptr());
            }
            0
        }
        WM_APP_DONE => {
            DestroyWindow(hwnd);
            0
        }
        WM_CLOSE => {
            if !ctx_ptr.is_null() {
                (*ctx_ptr).cancelled = true;
            }
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, w_param, l_param),
    }
}

fn install_webview2_worker(
    temp_dir: PathBuf,
    hwnd_addr: usize,
    shared: Arc<Mutex<SharedWorkerState>>,
) {
    let update_status = |text: &str| {
        if let Ok(mut guard) = shared.lock() {
            guard.status = text.to_string();
        }
        unsafe {
            PostMessageW(hwnd_addr as HWND, WM_APP_STATUS, 0, 0);
        }
    };

    let outcome = (|| -> Result<bool, String> {
        let bootstrapper_exe = temp_dir.join("MicrosoftEdgeWebview2Setup.exe");
        if !WV2_SETUP_BYTES.is_empty() {
            update_status("Подготовка Microsoft Edge WebView2 Runtime…");
            fs::write(&bootstrapper_exe, WV2_SETUP_BYTES)
                .map_err(|e| format!("Не удалось распаковать установщик WebView2: {e}"))?;
        } else {
            update_status("Загрузка Microsoft Edge WebView2 Runtime…");
            download_webview2_bootstrapper(&bootstrapper_exe)?;
        }

        update_status("Установка Microsoft Edge WebView2 Runtime… Это может занять 1–2 минуты.");
        let status = Command::new(&bootstrapper_exe)
            .args(["/silent", "/install"])
            .status()
            .map_err(|e| format!("Не удалось запустить установщик WebView2: {e}"))?;

        let code = status.code();
        let reboot_required = code == Some(ERROR_SUCCESS_REBOOT_REQUIRED);

        // EdgeUpdate can return before the background child finishes registering `pv`.
        let wait_limit = if matches!(code, Some(0) | Some(ERROR_SUCCESS_REBOOT_REQUIRED)) {
            Duration::from_secs(180)
        } else {
            Duration::from_secs(15)
        };
        let deadline = Instant::now() + wait_limit;
        loop {
            if detect_webview2_version().is_some() {
                return Ok(reboot_required);
            }
            if Instant::now() >= deadline {
                break;
            }
            thread::sleep(Duration::from_secs(1));
        }

        Err(match code {
            Some(c) if c != 0 && c != ERROR_SUCCESS_REBOOT_REQUIRED => format!(
                "Не удалось установить Microsoft Edge WebView2 Runtime (код выхода {c}).\n\
                 Проверьте подключение к интернету или установите компонент вручную:\n\
                 {WV2_BOOTSTRAPPER_URL}"
            ),
            _ => format!(
                "Не удалось подтвердить установку Microsoft Edge WebView2 Runtime.\n\
                 Попробуйте перезагрузить ПК или установить компонент вручную:\n\
                 {WV2_BOOTSTRAPPER_URL}"
            ),
        })
    })();

    if let Ok(mut guard) = shared.lock() {
        guard.result = Some(outcome);
    }
    unsafe {
        PostMessageW(hwnd_addr as HWND, WM_APP_DONE, 0, 0);
    }
}

enum EnsureOutcome {
    Ready { reboot_required: bool },
    Cancelled,
}

fn ensure_webview2_with_ui(temp_dir: &Path) -> Result<EnsureOutcome, String> {
    let shared = Arc::new(Mutex::new(SharedWorkerState {
        status: "Проверка Microsoft Edge WebView2 Runtime…".to_string(),
        result: None,
    }));

    unsafe {
        let hinstance = GetModuleHandleW(null());
        let bg_brush = CreateSolidBrush(COLOR_BG);
        let class_name = to_wide("OpenLauncherSetupBootstrapClass");
        let wc = WNDCLASSW {
            style: 0,
            lpfn_wnd_proc: Some(status_wnd_proc),
            cb_cls_extra: 0,
            cb_wnd_extra: 0,
            h_instance: hinstance,
            h_icon: LoadIconW(hinstance, 1usize as *const u16),
            h_cursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbr_background: bg_brush,
            lpsz_menu_name: null(),
            lpsz_class_name: class_name.as_ptr(),
        };
        RegisterClassW(&wc);

        let win_w = 480;
        let win_h = 152;
        let screen_w = GetSystemMetrics(SM_CXSCREEN);
        let screen_h = GetSystemMetrics(SM_CYSCREEN);
        let x = ((screen_w - win_w) / 2).max(0);
        let y = ((screen_h - win_h) / 2).max(0);

        let window_title = to_wide("Установка OpenLauncher");
        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            window_title.as_ptr(),
            WS_CAPTION | WS_SYSMENU,
            x,
            y,
            win_w,
            win_h,
            null_mut(),
            null_mut(),
            hinstance,
            null_mut(),
        );
        if hwnd.is_null() {
            DeleteObject(bg_brush);
            return Err("Не удалось создать окно подготовки установки.".to_string());
        }

        let static_class = to_wide("STATIC");
        let title_text = to_wide("OPENLAUNCHER");
        let initial_status = to_wide("Проверка Microsoft Edge WebView2 Runtime…");
        let font_name = to_wide("Segoe UI");

        let font_title = CreateFontW(-19, 0, 0, 0, 700, 0, 0, 0, 1, 0, 0, 5, 0, font_name.as_ptr());
        let font_body = CreateFontW(-14, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, font_name.as_ptr());

        let title_hwnd = CreateWindowExW(
            0,
            static_class.as_ptr(),
            title_text.as_ptr(),
            WS_CHILD | WS_VISIBLE | SS_NOPREFIX,
            24,
            20,
            420,
            28,
            hwnd,
            null_mut(),
            hinstance,
            null_mut(),
        );
        let status_hwnd = CreateWindowExW(
            0,
            static_class.as_ptr(),
            initial_status.as_ptr(),
            WS_CHILD | WS_VISIBLE | SS_NOPREFIX,
            24,
            56,
            420,
            48,
            hwnd,
            null_mut(),
            hinstance,
            null_mut(),
        );

        SendMessageW(title_hwnd, WM_SETFONT, font_title as usize, 1);
        SendMessageW(status_hwnd, WM_SETFONT, font_body as usize, 1);

        let mut ctx = WindowCtx {
            bg_brush,
            title_hwnd,
            status_hwnd,
            shared: Arc::clone(&shared),
            cancelled: false,
        };
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, (&mut ctx as *mut WindowCtx) as isize);
        ShowWindow(hwnd, SW_SHOW);

        let worker_dir = temp_dir.to_path_buf();
        let worker_shared = Arc::clone(&shared);
        let hwnd_addr = hwnd as usize;
        let _handle = thread::spawn(move || {
            install_webview2_worker(worker_dir, hwnd_addr, worker_shared);
        });

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        DeleteObject(font_title);
        DeleteObject(font_body);
        DeleteObject(bg_brush);

        if ctx.cancelled {
            return Ok(EnsureOutcome::Cancelled);
        }
    }

    let result = shared.lock().ok().and_then(|mut g| g.result.take());
    match result {
        Some(Ok(reboot_required)) => Ok(EnsureOutcome::Ready { reboot_required }),
        Some(Err(e)) => Err(e),
        None => Err(format!(
            "Установка Microsoft Edge WebView2 Runtime завершилась неожиданно.\n\
             Попробуйте установить компонент вручную:\n{WV2_BOOTSTRAPPER_URL}"
        )),
    }
}

fn sibling_path(name: &str) -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join(name)))
        .filter(|p| p.is_file())
}

fn run() -> Result<i32, String> {
    let temp = TempDirGuard::create()?;

    let mut reboot_required = false;
    if detect_webview2_version().is_none() {
        match ensure_webview2_with_ui(temp.path())? {
            EnsureOutcome::Ready { reboot_required: r } => reboot_required = r,
            EnsureOutcome::Cancelled => return Ok(1),
        }
    }

    let setup_ui_path = temp.path().join("OpenLauncher-Setup-UI.exe");
    if !SETUP_UI_BYTES.is_empty() {
        fs::write(&setup_ui_path, SETUP_UI_BYTES)
            .map_err(|e| format!("Не удалось распаковать окно установщика: {e}"))?;
    } else if let Some(src) = sibling_path("OpenLauncher-Setup-UI.exe") {
        fs::copy(&src, &setup_ui_path)
            .map_err(|e| format!("Не удалось скопировать OpenLauncher-Setup-UI.exe: {e}"))?;
    } else {
        return Err("В установщик не встроен OpenLauncher-Setup-UI.exe.".to_string());
    }

    let mut loader_source: Option<PathBuf> = None;
    let loader_path = temp.path().join("WebView2Loader.dll");
    if !WV2_LOADER_BYTES.is_empty() {
        fs::write(&loader_path, WV2_LOADER_BYTES)
            .map_err(|e| format!("Не удалось распаковать WebView2Loader.dll: {e}"))?;
        loader_source = Some(loader_path);
    } else if let Some(src) = sibling_path("WebView2Loader.dll") {
        fs::copy(&src, &loader_path)
            .map_err(|e| format!("Не удалось скопировать WebView2Loader.dll: {e}"))?;
        loader_source = Some(loader_path);
    }

    let mut payload_source: Option<PathBuf> = None;
    if !PAYLOAD_BYTES.is_empty() {
        let payload_path = temp.path().join("OpenLauncher.exe");
        fs::write(&payload_path, PAYLOAD_BYTES)
            .map_err(|e| format!("Не удалось распаковать OpenLauncher.exe: {e}"))?;
        payload_source = Some(payload_path);
    } else if let Some(src) = sibling_path("OpenLauncher.exe") {
        payload_source = Some(src);
    }

    let mut cmd = Command::new(&setup_ui_path);
    cmd.current_dir(temp.path());
    cmd.args(std::env::args_os().skip(1));
    if let Some(p) = payload_source {
        cmd.env("OL_PAYLOAD_SOURCE", p);
    }
    if let Some(l) = loader_source {
        cmd.env("OL_WV2_LOADER_SOURCE", l);
    }

    let status = cmd
        .status()
        .map_err(|e| format!("Не удалось запустить интерфейс установщика: {e}"))?;
    let code = status.code().unwrap_or(1);

    if code != 0 && reboot_required {
        return Err(
            "WebView2 Runtime установлен, но Windows требует перезагрузки для завершения настройки.\n\
             Перезагрузите компьютер и запустите OpenLauncher-Setup.exe снова."
                .to_string(),
        );
    }
    Ok(code)
}

fn main() {
    match run() {
        Ok(code) => exit(code),
        Err(msg) => {
            show_error(&msg);
            exit(1);
        }
    }
}
