use crate::ipc;
use crate::types::*;
use leptos::prelude::*;
use serde::Serialize;
use wasm_bindgen_futures::spawn_local;

#[derive(Debug, Clone, PartialEq)]
pub enum MainTab {
    Home,
    Versions,
    Settings,
    Logs,
}

#[derive(Clone, Copy)]
pub struct AppCtx {
    pub tab: RwSignal<MainTab>,
    pub loaded: RwSignal<bool>,
    pub setup_completed: RwSignal<bool>,
    pub config: RwSignal<LauncherConfig>,
    pub instances: RwSignal<Vec<InstanceConfig>>,
    pub mc_versions: RwSignal<Vec<String>>,
    pub java_report: RwSignal<JavaScanReport>,
    pub game_status: RwSignal<GameStatus>,
    pub launching: RwSignal<bool>,
    pub logs_visible: RwSignal<bool>,
    pub logs_closing: RwSignal<bool>,
    pub logs: RwSignal<Vec<String>>,
    pub progress: RwSignal<Option<ProgressEvent>>,
    pub toast: RwSignal<Option<(String, bool)>>, // (text, is_error)
    pub toast_seq: RwSignal<u64>,
    pub max_accounts: RwSignal<usize>,
    pub active_mods_instance: RwSignal<Option<String>>,
    pub lang: RwSignal<String>,
    pub drag_over: RwSignal<bool>,
    pub mods_refresh_tick: RwSignal<u32>,
}

impl AppCtx {
    pub fn is_en(&self) -> bool {
        self.lang.get() == "en"
    }

    pub fn tr(&self, ru: &'static str, en: &'static str) -> &'static str {
        if self.lang.get() == "en" { en } else { ru }
    }

    pub fn toggle_lang(&self) {
        let ctx = *self;
        let next = if ctx.lang.get_untracked() == "en" { "ru" } else { "en" }.to_string();
        ctx.lang.set(next.clone());
        ctx.config.update(|c| c.lang = next.clone());
        #[derive(Serialize)]
        struct Args {
            lang: String,
        }
        spawn_local(async move {
            let _ = ipc::invoke::<_, String>("set_lang", &Args { lang: next }).await;
        });
    }

    fn set_toast(&self, msg: String, is_err: bool) {
        let ctx = *self;
        let next_seq = ctx.toast_seq.get_untracked().wrapping_add(1);
        ctx.toast_seq.set(next_seq);
        ctx.toast.set(Some((msg, is_err)));
        spawn_local(async move {
            let promise = js_sys::Promise::new(&mut |resolve, _| {
                if let Some(w) = web_sys::window() {
                    let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, 4000);
                }
            });
            let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
            if ctx.toast_seq.get_untracked() == next_seq {
                ctx.toast.set(None);
            }
        });
    }

    pub fn show_ok(&self, msg: impl Into<String>) {
        self.set_toast(msg.into(), false);
    }

    pub fn show_err(&self, msg: impl Into<String>) {
        self.set_toast(msg.into(), true);
    }

    pub fn show_logs_tab(&self) {
        self.logs_closing.set(false);
        self.logs_visible.set(true);
    }

    pub fn hide_logs_tab(&self) {
        let ctx = *self;
        if !ctx.logs_visible.get_untracked() {
            return;
        }
        ctx.logs_closing.set(true);
        if ctx.tab.get_untracked() == MainTab::Logs {
            ctx.tab.set(MainTab::Home);
        }
        spawn_local(async move {
            let promise = js_sys::Promise::new(&mut |resolve, _| {
                if let Some(w) = web_sys::window() {
                    let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, 320);
                }
            });
            let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
            if !ctx.launching.get_untracked() && !ctx.game_status.get_untracked().running {
                ctx.logs_visible.set(false);
                ctx.logs_closing.set(false);
            }
        });
    }

    pub fn refresh_instances(&self) {
        let instances = self.instances;
        spawn_local(async move {
            if let Ok(list) = ipc::invoke_empty::<Vec<InstanceConfig>>("get_instances").await {
                instances.set(list);
            }
        });
    }

    pub fn trigger_launch(&self, instance_id: String) {
        let ctx = *self;
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Args {
            instance_id: String,
        }
        ctx.launching.set(true);
        ctx.show_logs_tab();
        ctx.tab.set(MainTab::Logs);
        ctx.logs.set(vec!["[OpenLauncher] Подготовка к запуску Minecraft...".to_string()]);
        ctx.show_ok("Подготовка и запуск Minecraft...");
        spawn_local(async move {
            match ipc::invoke::<_, LaunchOutcome>(
                "launch_instance",
                &Args {
                    instance_id: instance_id.clone(),
                },
            )
            .await
            {
                Ok(outcome) => {
                    ctx.launching.set(false);
                    ctx.game_status.set(GameStatus {
                        running: true,
                        instance_id: Some(instance_id),
                        pid: Some(outcome.pid),
                        recent_logs: Vec::new(),
                    });
                    ctx.logs.update(|v| {
                        v.push(format!(
                            "[OpenLauncher] Запущен {} (PID {}, Java {})",
                            outcome.version_id, outcome.pid, outcome.java_version
                        ));
                    });
                    ctx.show_ok(format!("Запущен {} (PID {})", outcome.version_id, outcome.pid));
                    ctx.refresh_instances();
                }
                Err(e) => {
                    ctx.launching.set(false);
                    ctx.progress.set(None);
                    ctx.show_err(e.clone());
                    ctx.logs.update(|v| v.push(format!("[OpenLauncher] Ошибка: {e}")));
                    ctx.hide_logs_tab();
                }
            }
        });
    }

    pub fn open_inapp(&self, url: String, title: String) {
        let ctx = *self;
        #[derive(Serialize)]
        struct Args {
            url: String,
            title: String,
        }
        spawn_local(async move {
            if let Err(e) = ipc::invoke::<_, ()>("open_inapp_browser", &Args { url, title }).await {
                ctx.show_err(e);
            }
        });
    }

    pub fn open_instance_dir(&self, instance_id: String, sub: Option<&'static str>) {
        let ctx = *self;
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Args {
            target: String,
            instance_id: Option<String>,
            sub: Option<String>,
        }
        spawn_local(async move {
            if let Err(e) = ipc::invoke::<_, ()>(
                "open_path",
                &Args {
                    target: String::new(),
                    instance_id: Some(instance_id),
                    sub: sub.map(str::to_string),
                },
            )
            .await
            {
                ctx.show_err(e);
            }
        });
    }

    pub fn run_java_scan(&self) {
        let ctx = *self;
        spawn_local(async move {
            match ipc::invoke_empty::<JavaScanReport>("scan_java").await {
                Ok(rep) => {
                    let count = rep.runtimes.len();
                    ctx.java_report.set(rep);
                    ctx.show_ok(format!("Найдено Java-установок: {count}"));
                }
                Err(e) => ctx.show_err(e),
            }
        });
    }

    pub fn summon_mascot(&self, name: String, delay_ms: u32) {
        let ctx = *self;
        spawn_local(async move {
            if !ctx.config.get_untracked().show_mascot {
                return;
            }
            #[derive(Serialize)]
            struct Args {
                name: String,
            }
            match ipc::invoke::<_, SkinLookupResult>("get_player_skin", &Args { name: name.clone() }).await {
                Ok(res) => {
                    ipc::mascot_spawn(&res.name, res.data_url.as_deref(), res.is_slim, delay_ms);
                }
                Err(_) => {
                    ipc::mascot_spawn(&name, None, false, delay_ms);
                }
            }
        });
    }
}
