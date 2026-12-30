<div align="center">
  <img src="assets/icons/logo.png" alt="OpenLauncher" width="96" />
  <h1>OPENLAUNCHER</h1>
  <p><strong>Open-Source лаунчер для Minecraft: что хочешь — то и добавляй!</strong></p>
  <p>Windows 10/11 · Tauri v2 · Rust + Leptos (WASM) · Modrinth API v2</p>
  <p>
    <a href="https://github.com/Parfnx/OpenLauncher/releases/latest/download/OpenLauncher-Setup.exe">
      <img src="https://img.shields.io/badge/Скачать_OpenLauncher--Setup.exe-Windows_10%2F11-080808?style=for-the-badge&logo=windows&logoColor=F3F3F1" alt="Скачать OpenLauncher-Setup.exe" />
    </a>
  </p>
  <p><a href="https://github.com/Parfnx/OpenLauncher/releases/latest">Последний релиз</a> · <a href="https://github.com/Parfnx/OpenLauncher/releases">Все релизы</a></p>
</div>

---

## О проекте

**OpenLauncher** — минималистичный open-source лаунчер для Minecraft без косметики, встроенных магазинов и лишнего шума. Идея простая: бери исходники, меняй интерфейс, дописывай любые модули и настраивай всё полностью под себя.

> **Про обновления:** проект развивается спокойно, **обновления могут выходить редко**. Когда у Minecraft выходят капитальные изменения (новые ветки, требования к Java, изменения загрузчиков) — лаунчер тоже обновляется. Всё остальное время ты свободно можешь форкать и дорабатывать его под свои задачи.

## Что умеет

- **Загрузчики:** `Vanilla`, `Fabric`, `Forge`, `NeoForge`.
- **Гибридное хранилище:** общие пулы `shared/{assets,libraries,versions,runtimes}` для экономии места + изолированные сборки `instances/<slug>/` (`mods`, `resourcepacks`, `config`, `saves`, `logs`, `crash-reports`).
- **Modrinth прямо внутри:** поиск модов, ресурс-паков и модпаков через API v2, отметка уже установленных проектов, панель зависимостей с кнопками `Скачать` / `Скачать все` и встроенное окно WebView2.
- **Управление модами:** включение/выключение (`.jar` ↔ `.jar.disabled`, то же для ресурс-паков) и пакетное обновление всех модов в 1 клик через `POST /v2/version_files/update` (с сохранением `.disabled` и пропуском встроенного `OpenOptimize`).
- **Экспорт/импорт и Drag-and-Drop:** стандартный `.mrpack` и `.zip` с `instance.json`; перетаскивание `.jar`, `.mrpack` и `.zip` прямо в окно (ZIP автоматически распознаётся как сборка или ресурс-пак).
- **Java-сканер:** автопоиск установленных Java в Windows, ручной выбор папки / `javaw.exe`, матрица совместимости под Java `8 / 16 / 17 / 21 / 25` (`26.x+`) и автозагрузка Temurin (Eclipse Adoptium).
- **Встроенный `OpenOptimize` (форк `ZakoOpt`, `LGPL-3.0`):** автоматически подкладывается в поддерживаемые сборки `Fabric` (`1.21.1`, `1.21.4`, `1.21.8`, `1.21.10`, `1.21.11`, `26.1.2`, `26.2`, `26.3`) и `NeoForge` (`1.21.1`) с автопереносом и ручным импортом настроек (`config/zakoopt.json`).
- **Offline-аккаунты:** до 5 профилей (UUID v3), отображение скинов через официальный API Mojang (фолбэк — Steve).
- **Удобства:** переключение языка `RU / EN`, сворачивание в системный трей с автовозвратом при закрытии игры, анимированная вкладка `Logs`, автозакрывающиеся тосты, отдельный установщик `OpenLauncher-Setup.exe`.

## Структура проекта

```text
OpenLauncher/
├── crates/
│   ├── core/          # Ядро: конфиг, инстансы, загрузчики, Modrinth, Java, Launch, Modpack, OpenOptimize
│   ├── app/           # Tauri v2 shell, IPC-команды, трей, Drag-and-Drop
│   ├── ui/            # Фронтенд лаунчера (Leptos CSR → WASM)
│   ├── bootstrap/     # Нативный Win32-загрузчик OpenLauncher-Setup.exe (ставит WebView2 Runtime при необходимости)
│   ├── installer/     # Tauri v2 установщик (OpenLauncher-Setup-UI.exe)
│   └── installer-ui/  # Фронтенд установщика (Leptos CSR → WASM)
├── shared-web/        # Общие CSS-токены, шрифты, анимации и визуальные стили
├── assets/
│   ├── fonts/         # Локальные variable-шрифты .woff2
│   ├── icons/         # Иконки и логотип
│   └── openoptimize/  # Встроенные JAR-файлы OpenOptimize + COPYING / NOTICE (LGPL-3.0)
├── mods/openoptimize/ # Исходники форка OpenOptimize (LGPL-3.0)
├── docs/              # Архитектурная карта проекта (Obsidian + Canvas)
└── build-all.ps1      # Сборка UI, лаунчера и установщика в dist/
```

## Сборка из исходников (Windows)

Требования:
- Rust (toolchain `x86_64-pc-windows-gnu` или `msvc`) + target `wasm32-unknown-unknown`
- [`trunk`](https://trunk-rs.github.io/trunk/)
- WebView2 Runtime (предустановлен в Windows 10/11)

```powershell
rustup target add wasm32-unknown-unknown
powershell -ExecutionPolicy Bypass -File .\build-all.ps1
```

Готовые артефакты появятся в `dist/`:
- `OpenLauncher-Setup.exe` — полностью автономный установщик: сам проверяет/ставит Microsoft Edge WebView2 Runtime (встроенный Evergreen Bootstrapper) и распаковывает `WebView2Loader.dll` вместе с лаунчером
- `OpenLauncher.exe` (и `WebView2Loader.dll` при сборке под `gnu`)

## English Summary

**OpenLauncher** is a lightweight, open-source Windows Minecraft launcher built with **Tauri v2**, **Rust**, and **Leptos (WASM)**. No cosmetics, no bloat — fork it, add whatever you want, and customize everything your way. Updates are intentionally infrequent and mainly arrive alongside major Minecraft releases.

Supports `Vanilla`, `Fabric`, `Forge`, and `NeoForge`, Modrinth API v2 catalog & 1-click mod updates, `.mrpack`/`.zip` import-export, drag-and-drop, Java auto-detection & Temurin downloads (8/16/17/21/25), offline profiles (up to 5), `RU / EN` toggle, system tray, and bundled **OpenOptimize** (`Fabric` 1.21.1–26.3 & `NeoForge` 1.21.1).

## Участники

- **Parfnx** — автор проекта и владелец репозитория
- **Gemini** ([`@gemini-code-assist`](https://github.com/gemini-code-assist) / Google Antigravity) — соавтор реализации

## Лицензии

- Код **OpenLauncher** (`crates/`, `shared-web/`, `docs/`, `build-all.ps1`) — **MIT License** (см. [LICENSE](LICENSE)).
- **OpenOptimize** (`mods/openoptimize/`, `assets/openoptimize/*.jar`) — **GNU LGPL-3.0-only**, форк **ZakoOpt** от **Zako** (https://t.me/StarikZako). Оригинальные `COPYING`, `COPYING.LESSER`, `NOTICE` и список изменений [`CHANGES_OPENOPTIMIZE.md`](assets/openoptimize/CHANGES_OPENOPTIMIZE.md) сохранены.
