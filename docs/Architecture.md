---
title: Architecture
tags:
  - architecture
  - rust
  - tauri
  - leptos
status: locked
---

# Architecture

Связано с: [[00 Index]], [[Design System]], [[API Integrations]], [[Java Scanner]], [[Decisions & Open Questions]]

## Среда сборки

- `rustc 1.100.1` / `cargo 1.100.1` (`x86_64-pc-windows-gnu`, WinLibs mingw64 `gcc`/`g++`)
- Target `wasm32-unknown-unknown` — установлен
- WebView2 Runtime — установлен (`C:\Program Files (x86)\Microsoft\EdgeWebView\Application`)
- `trunk` — в scratch-каталоге сборки

## Утверждённый стек

- **UI лаунчера и установщика:** `Tauri v2` + `Leptos` CSR (Rust → WASM)
- **Тонкий слой WebView-анимации:** `shared-web/ol-motion.js` (~180 строк: damped pointer-beam, `IntersectionObserver` WAAPI reveals, буфер обмена)
- **Ядро (`ol-core`):** Rust (`tokio`, `reqwest`, `serde`/`serde_json`, `sha1`/`sha2`, `zip`, `md-5`/`uuid`, `winreg`, `walkdir`)
- **Шелл (`ol-app`):** Tauri v2 — IPC-команды, системный трей, автоскрытие в трей на крестик, вторичное встроенное WebView2-окно для CurseForge/Modrinth fallback, нативные диалоги выбора папок
- **Установщик (`ol-installer`):** отдельное Tauri v2 приложение в том же визуальном стиле (`OpenLauncher-Setup`)

## Раскладка проекта

```text
OpenLauncher/
├── Cargo.toml
├── assets/
│   ├── fonts/                 # Oswald, Manrope, Golos Text (woff2, локально)
│   └── icons/                 # logo.png (NanoBanana), icon.ico, icon.png
├── shared-web/
│   ├── ol-tokens.css
│   ├── ol-glass-ambient.css
│   └── ol-motion.js
├── crates/
│   ├── core/                  # ol-core: config, accounts, java, meta, loaders, downloader, instances, api
│   ├── ui/                    # ol-ui: Leptos CSR (Home / Versions / Mods / Settings)
│   ├── app/                   # ol-app: Tauri v2 desktop binary
│   ├── installer-ui/          # ol-installer-ui: Leptos CSR setup wizard
│   └── installer/             # ol-installer: Tauri v2 setup binary
└── docs/                      # Obsidian-карта проекта
```

## Гибридное хранение данных (экономия места + удобство поиска файлов)

```text
<data_root>/
├── config.json                # активный аккаунт, до 5 offline-аккаунтов, JVM, CurseForge key, пути
├── shared/
│   ├── assets/                # общие объекты и индексы Minecraft (не дублируются!)
│   ├── libraries/             # общие Java-библиотеки (Maven layout)
│   ├── versions/              # vanilla / fabric / forge version JSON и JAR
│   ├── runtimes/              # скачанные Eclipse Adoptium Temurin JRE
│   └── cache/                 # кеш манифестов и ответов API
└── instances/
    └── <slug>/
        ├── instance.json      # имя, версия MC, loader, java override, RAM override
        ├── mods/              # изолированные моды сборки
        ├── resourcepacks/     # изолированные текстурпаки
        ├── saves/             # миры
        ├── config/            # конфиги модов
        ├── logs/              # latest.log (кнопка «Открыть логи» прямо в строке сборки)
        └── crash-reports/
```

## Поток данных

```mermaid
flowchart LR
    UI["ol-ui (Leptos WASM)"] -->|invoke| App["ol-app (Tauri v2 + Tray)"]
    App --> Core["ol-core (Rust)"]
    App --> Web["Embedded WebView2 (CF/MR fallback)"]
    Core --> Java["java_scan + Adoptium"]
    Core --> Meta["Mojang + Fabric + Forge"]
    Core --> MR["Modrinth API v2"]
    Core --> CF["CurseForge API v1"]
    Core --> DL["Downloader + SHA1/SHA512"]
    DL --> Disk["shared/ + instances/<slug>/"]
    Core --> MC["Minecraft Child Process + live logs"]
```
