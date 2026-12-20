use crate::ipc;
use crate::state::AppCtx;
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

#[component]
pub fn LogsView() -> impl IntoView {
    let ctx = expect_context::<AppCtx>();

    let on_kill = move |_| {
        spawn_local(async move {
            if let Err(e) = ipc::invoke_empty::<()>("kill_game").await {
                ctx.show_err(e);
            }
        });
    };

    view! {
        <div class="stack-lg" style="height:100%;min-height:0">
            <div class="section-head">
                <div class="section-title">
                    <span class="glass num-badge">"LOG"</span>
                    <div>
                        <div class="label">
                            {move || {
                                let st = ctx.game_status.get();
                                if ctx.launching.get() {
                                    ctx.tr("ПОДГОТОВКА И ЗАПУСК", "PREPARING & LAUNCHING").to_string()
                                } else if st.running {
                                    format!("{} · PID {}", ctx.tr("АКТИВНАЯ СЕССИЯ", "ACTIVE SESSION"), st.pid.unwrap_or(0))
                                } else {
                                    ctx.tr("ЗАВЕРШЕНИЕ СЕССИИ", "SESSION ENDED").to_string()
                                }
                            }}
                        </div>
                        <h2>"Logs"</h2>
                    </div>
                </div>
                <div class="row">
                    {move || ctx.game_status.get().instance_id.map(|id| view! {
                        <button
                            class="glass btn sm"
                            type="button"
                            on:click=move |_| ctx.open_instance_dir(id.clone(), Some("logs"))
                        >
                            {move || ctx.tr("Открыть папку logs", "Open logs folder")}
                        </button>
                    })}
                    <button
                        class="glass btn sm"
                        type="button"
                        on:click=move |_| ctx.logs.set(Vec::new())
                    >
                        {move || ctx.tr("Очистить", "Clear")}
                    </button>
                    {move || ctx.game_status.get().running.then(|| view! {
                        <button class="glass btn sm danger" type="button" on:click=on_kill>
                            "Kill"
                        </button>
                    })}
                </div>
            </div>

            <section class="glass panel stack" style="flex:1 1 auto;min-height:0">
                <div class="row-between">
                    <span class="muted">
                        {move || ctx.tr(
                            "Нажми крестик окна, чтобы спрятать лаунчер в трей — он вернётся сам после выхода из Minecraft.",
                            "Close the window to hide to tray — it restores automatically when Minecraft exits."
                        )}
                    </span>
                    <span class="chip ok">
                        {move || format!("{}: {}", ctx.tr("Строк", "Lines"), ctx.logs.get().len())}
                    </span>
                </div>
                <pre class="log-box-full">{move || ctx.logs.get().join("\n")}</pre>
            </section>
        </div>
    }
}
