use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::config::DEFAULT_DISCORD_RPC_IMAGE_URL;

const OP_HANDSHAKE: u32 = 0;
const OP_FRAME: u32 = 1;
const OP_CLOSE: u32 = 2;
const OP_PING: u32 = 3;
const OP_PONG: u32 = 4;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RpcSnapshot {
    pub status: String, // "disabled" | "missing_app_id" | "disconnected" | "connected"
    pub detail: String,
}

#[derive(Debug, Clone)]
pub struct RpcActivity {
    pub details: String,
    pub state: String,
    pub start_ts: i64,
}

enum RpcCmd {
    Configure {
        enabled: bool,
        app_id: String,
        image_url: String,
    },
    SetActivity(RpcActivity),
    #[allow(dead_code)]
    Shutdown,
}

#[derive(Clone)]
pub struct DiscordRpcHandle {
    tx: Sender<RpcCmd>,
    status: Arc<Mutex<RpcSnapshot>>,
}

impl DiscordRpcHandle {
    pub fn spawn(
        enabled: bool,
        app_id: String,
        image_url: String,
        initial_activity: RpcActivity,
    ) -> Self {
        let (tx, rx) = mpsc::channel::<RpcCmd>();
        let status = Arc::new(Mutex::new(RpcSnapshot {
            status: "disconnected".to_string(),
            detail: String::new(),
        }));
        let status_bg = status.clone();

        std::thread::Builder::new()
            .name("ol-discord-rpc".to_string())
            .spawn(move || {
                run_loop(rx, status_bg, enabled, app_id, image_url, initial_activity);
            })
            .ok();

        Self { tx, status }
    }

    pub fn configure(&self, enabled: bool, app_id: String, image_url: String) {
        let _ = self.tx.send(RpcCmd::Configure {
            enabled,
            app_id,
            image_url,
        });
    }

    pub fn set_activity(&self, details: impl Into<String>, state: impl Into<String>, start_ts: i64) {
        let _ = self.tx.send(RpcCmd::SetActivity(RpcActivity {
            details: details.into(),
            state: state.into(),
            start_ts,
        }));
    }

    pub fn snapshot(&self) -> RpcSnapshot {
        self.status.lock().unwrap().clone()
    }
}

fn set_status(slot: &Arc<Mutex<RpcSnapshot>>, status: &str, detail: &str) {
    let mut g = slot.lock().unwrap();
    g.status = status.to_string();
    g.detail = detail.to_string();
}

fn run_loop(
    rx: mpsc::Receiver<RpcCmd>,
    status: Arc<Mutex<RpcSnapshot>>,
    mut enabled: bool,
    mut app_id: String,
    mut image_url: String,
    mut activity: RpcActivity,
) {
    let mut conn: Option<DiscordIpc> = None;
    let mut nonce: u64 = 1;
    let mut dirty = true;

    loop {
        if !enabled {
            if let Some(mut c) = conn.take() {
                let _ = c.clear_activity(&mut nonce);
                let _ = c.close();
            }
            set_status(&status, "disabled", "");
            dirty = false;
        } else if app_id.trim().is_empty() {
            if let Some(mut c) = conn.take() {
                let _ = c.clear_activity(&mut nonce);
                let _ = c.close();
            }
            set_status(&status, "missing_app_id", "");
            dirty = false;
        } else {
            if conn.is_none() {
                match DiscordIpc::connect(app_id.trim()) {
                    Ok(c) => {
                        conn = Some(c);
                        dirty = true;
                        set_status(&status, "connected", "");
                    }
                    Err(err) => {
                        set_status(&status, "disconnected", &err);
                        dirty = false;
                    }
                }
            }
            if dirty {
                if let Some(c) = conn.as_mut() {
                    let img = if image_url.trim().is_empty() {
                        DEFAULT_DISCORD_RPC_IMAGE_URL
                    } else {
                        image_url.trim()
                    };
                    match c.set_activity(&activity, img, &mut nonce) {
                        Ok(()) => {
                            set_status(&status, "connected", "");
                            dirty = false;
                        }
                        Err(err) => {
                            conn = None;
                            set_status(&status, "disconnected", &err);
                        }
                    }
                }
            }
        }

        let wait = if !enabled || app_id.trim().is_empty() {
            Duration::from_secs(60)
        } else if conn.is_none() {
            Duration::from_secs(10)
        } else {
            Duration::from_secs(30)
        };

        match rx.recv_timeout(wait) {
            Ok(cmd) => match cmd {
                RpcCmd::Configure {
                    enabled: en,
                    app_id: id,
                    image_url: url,
                } => {
                    let id_changed = id.trim() != app_id.trim();
                    let url_changed = url.trim() != image_url.trim();
                    let en_changed = en != enabled;
                    enabled = en;
                    app_id = id;
                    image_url = url;
                    if id_changed || !enabled {
                        if let Some(mut c) = conn.take() {
                            let _ = c.clear_activity(&mut nonce);
                            let _ = c.close();
                        }
                    }
                    if id_changed || url_changed || en_changed {
                        dirty = true;
                    }
                }
                RpcCmd::SetActivity(act) => {
                    activity = act;
                    dirty = true;
                }
                RpcCmd::Shutdown => {
                    if let Some(mut c) = conn.take() {
                        let _ = c.clear_activity(&mut nonce);
                        let _ = c.close();
                    }
                    break;
                }
            },
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                if let Some(mut c) = conn.take() {
                    let _ = c.clear_activity(&mut nonce);
                    let _ = c.close();
                }
                break;
            }
        }
    }
}

struct DiscordIpc {
    #[cfg(windows)]
    pipe: std::fs::File,
}

impl DiscordIpc {
    #[cfg(windows)]
    fn connect(client_id: &str) -> Result<Self, String> {
        use std::fs::OpenOptions;

        let mut last_err = "Discord IPC pipe not found".to_string();
        for i in 0..10 {
            let path = format!(r"\\.\pipe\discord-ipc-{i}");
            match OpenOptions::new().read(true).write(true).open(&path) {
                Ok(pipe) => {
                    let mut ipc = Self { pipe };
                    ipc.send_frame(
                        OP_HANDSHAKE,
                        &json!({
                            "v": 1,
                            "client_id": client_id,
                        }),
                    )?;
                    let (op, body) = ipc.read_frame()?;
                    if op == OP_CLOSE {
                        let msg = body
                            .get("message")
                            .and_then(Value::as_str)
                            .unwrap_or("Discord closed IPC handshake");
                        return Err(msg.to_string());
                    }
                    if body.get("evt").and_then(Value::as_str) == Some("ERROR") {
                        let msg = body
                            .pointer("/data/message")
                            .and_then(Value::as_str)
                            .unwrap_or("Invalid Discord Application ID");
                        return Err(msg.to_string());
                    }
                    return Ok(ipc);
                }
                Err(e) => {
                    last_err = e.to_string();
                }
            }
        }
        Err(last_err)
    }

    #[cfg(not(windows))]
    fn connect(_client_id: &str) -> Result<Self, String> {
        Err("Discord IPC implemented for Windows".to_string())
    }

    #[cfg(windows)]
    fn send_frame(&mut self, opcode: u32, payload: &Value) -> Result<(), String> {
        let bytes = serde_json::to_vec(payload).map_err(|e| e.to_string())?;
        let mut buf = Vec::with_capacity(8 + bytes.len());
        buf.extend_from_slice(&opcode.to_le_bytes());
        buf.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        buf.extend_from_slice(&bytes);
        self.pipe.write_all(&buf).map_err(|e| e.to_string())?;
        self.pipe.flush().map_err(|e| e.to_string())?;
        Ok(())
    }

    #[cfg(windows)]
    fn read_frame(&mut self) -> Result<(u32, Value), String> {
        loop {
            let mut hdr = [0u8; 8];
            self.pipe.read_exact(&mut hdr).map_err(|e| e.to_string())?;
            let op = u32::from_le_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]);
            let len = u32::from_le_bytes([hdr[4], hdr[5], hdr[6], hdr[7]]) as usize;
            if len > 1024 * 1024 {
                return Err("IPC frame too large".to_string());
            }
            let mut data = vec![0u8; len];
            if len > 0 {
                self.pipe.read_exact(&mut data).map_err(|e| e.to_string())?;
            }
            let val: Value = serde_json::from_slice(&data).unwrap_or(Value::Null);
            if op == OP_PING {
                let _ = self.send_frame(OP_PONG, &val);
                continue;
            }
            return Ok((op, val));
        }
    }

    #[cfg(windows)]
    fn set_activity(&mut self, act: &RpcActivity, image_url: &str, nonce: &mut u64) -> Result<(), String> {
        let n = (*nonce).to_string();
        *nonce = nonce.wrapping_add(1);
        let payload = json!({
            "cmd": "SET_ACTIVITY",
            "args": {
                "pid": std::process::id(),
                "activity": {
                    "details": act.details,
                    "state": act.state,
                    "timestamps": {
                        "start": act.start_ts,
                    },
                    "assets": {
                        "large_image": image_url,
                        "large_text": "OpenLauncher",
                    }
                }
            },
            "nonce": n,
        });
        self.send_frame(OP_FRAME, &payload)?;
        let (op, body) = self.read_frame()?;
        if op == OP_CLOSE {
            return Err("Discord closed IPC".to_string());
        }
        if body.get("evt").and_then(Value::as_str) == Some("ERROR") {
            let msg = body
                .pointer("/data/message")
                .and_then(Value::as_str)
                .unwrap_or("SET_ACTIVITY rejected");
            return Err(msg.to_string());
        }
        Ok(())
    }

    #[cfg(not(windows))]
    fn set_activity(&mut self, _act: &RpcActivity, _image_url: &str, _nonce: &mut u64) -> Result<(), String> {
        Ok(())
    }

    #[cfg(windows)]
    fn clear_activity(&mut self, nonce: &mut u64) -> Result<(), String> {
        let n = (*nonce).to_string();
        *nonce = nonce.wrapping_add(1);
        let payload = json!({
            "cmd": "SET_ACTIVITY",
            "args": {
                "pid": std::process::id(),
                "activity": Value::Null,
            },
            "nonce": n,
        });
        self.send_frame(OP_FRAME, &payload)?;
        let _ = self.read_frame();
        Ok(())
    }

    #[cfg(not(windows))]
    fn clear_activity(&mut self, _nonce: &mut u64) -> Result<(), String> {
        Ok(())
    }

    #[cfg(windows)]
    fn close(&mut self) -> Result<(), String> {
        self.send_frame(OP_CLOSE, &json!({}))
    }

    #[cfg(not(windows))]
    fn close(&mut self) -> Result<(), String> {
        Ok(())
    }
}
