use serde::de::DeserializeOwned;
use serde::Serialize;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = ["window", "__TAURI__", "core"], js_name = invoke, catch)]
    async fn tauri_invoke(cmd: &str, args: JsValue) -> Result<JsValue, JsValue>;

    #[wasm_bindgen(js_namespace = ["window", "__TAURI__", "event"], js_name = listen, catch)]
    async fn tauri_listen(
        event: &str,
        handler: &Closure<dyn FnMut(JsValue)>,
    ) -> Result<JsValue, JsValue>;

    #[wasm_bindgen(js_namespace = window, js_name = __olSetAmbientPaused)]
    pub fn set_ambient_paused(paused: bool);

    #[wasm_bindgen(js_namespace = ["window", "__olMascot"], js_name = spawnWithSkin)]
    pub fn mascot_spawn(name: &str, data_url: Option<&str>, is_slim: bool, delay_ms: u32);

    #[wasm_bindgen(js_namespace = ["window", "__olMascot"], js_name = setActive)]
    pub fn mascot_set_active(name: &str);

    #[wasm_bindgen(js_namespace = ["window", "__olMascot"], js_name = removeAccount)]
    pub fn mascot_remove(name: &str);

    #[wasm_bindgen(js_namespace = ["window", "__olMascot"], js_name = setEnabled)]
    pub fn mascot_set_enabled(flag: bool);
}

pub async fn invoke<A: Serialize, R: DeserializeOwned>(cmd: &str, args: &A) -> Result<R, String> {
    let js_args = serde_wasm_bindgen::to_value(args).map_err(|e| e.to_string())?;
    let res = tauri_invoke(cmd, js_args).await.map_err(js_err_to_string)?;
    serde_wasm_bindgen::from_value(res).map_err(|e| e.to_string())
}

pub async fn invoke_empty<R: DeserializeOwned>(cmd: &str) -> Result<R, String> {
    let empty = js_sys::Object::new();
    let res = tauri_invoke(cmd, empty.into())
        .await
        .map_err(js_err_to_string)?;
    serde_wasm_bindgen::from_value(res).map_err(|e| e.to_string())
}

pub fn listen_event<F>(event_name: &'static str, mut cb: F)
where
    F: FnMut(JsValue) + 'static,
{
    wasm_bindgen_futures::spawn_local(async move {
        let closure = Closure::wrap(Box::new(move |ev: JsValue| {
            let payload = js_sys::Reflect::get(&ev, &JsValue::from_str("payload"))
                .unwrap_or(JsValue::NULL);
            cb(payload);
        }) as Box<dyn FnMut(JsValue)>);
        let _ = tauri_listen(event_name, &closure).await;
        closure.forget();
    });
}

fn js_err_to_string(err: JsValue) -> String {
    if let Some(s) = err.as_string() {
        return s;
    }
    if let Ok(msg) = js_sys::Reflect::get(&err, &JsValue::from_str("message")) {
        if let Some(s) = msg.as_string() {
            return s;
        }
    }
    err.dyn_into::<js_sys::Error>()
        .map(|e| e.to_string().into())
        .unwrap_or_else(|_| "Неизвестная ошибка IPC".to_string())
}
