---
title: Decisions & Open Questions
tags:
  - decisions
  - adr
status: locked
---

# Decisions & Open Questions

Связано с: [[00 Index]], [[Architecture]], [[API Integrations]], [[Java Scanner]], [[Accounts & Security]]

## Принятые ответы (14/14)

- [x] **1. UI-стек на Rust:** `Tauri v2` + Rust-фронт (`Leptos` CSR → WASM)
- [x] **2. Языки:** Rust — ядро (`core`), Tauri-шелл, трей, API, downloader, Java scanner, installer backend, Leptos UI (WASM). JS — только тонкий DOM/WAAPI runtime (~180 строк) для specular pointer-beam, `IntersectionObserver` и копирования в буфер (нативный слой WebView2).
- [x] **3. Название и логотип:** `OpenLauncher`, монохромный знак сгенерирован через NanoBanana (`image-generator`).
- [x] **4. ОС:** Windows 10 / 11 (`x86_64-pc-windows-gnu` toolchain).
- [x] **5. Загрузчики:** Vanilla, Fabric, Forge, NeoForge.
- [x] **6. Инстансы (гибридная раскладка):** общие пулы `shared/{assets,libraries,versions,runtimes,cache}` для экономии места + изолированные `instances/<slug>/{instance.json,mods,resourcepacks,saves,config,logs,crash-reports}` с быстрым доступом к файлам и логам.
- [x] **7. Modrinth / CurseForge внутри лаунчера:** API-страницы в приоритете; для CurseForge проектов с `allowModDistribution: false` (или при отсутствии API-ключа) — встроенное вторичное окно WebView2 внутри самого лаунчера (без запуска внешнего браузера).
- [x] **8. Зависимости модов:** после установки мода отображается панель зависимостей; рядом с каждой — кнопка `Скачать`, внизу — `Скачать все`.
- [x] **9. Java:** автоскан Windows + ручной выбор папки / `javaw.exe` + глубокий скан выбранной папки/диска + автозагрузка недостающей Java (Eclipse Adoptium Temurin API) в `shared/runtimes/`.
- [x] **10. Матрица Java → MC:** динамически по `javaVersion.majorVersion` из `version_manifest_v2.json` Mojang + показ доступных версий и ручной override Java на инстанс.
- [x] **11. Offline-аккаунты:** до **5** offline-профилей (детерминированный UUID v3 `OfflinePlayer:<name>`), переключение/удаление.
- [x] **12. Поведение при запуске MC и трей:** лаунчер остаётся открытым (с live-логами и `Kill`); нажатие на крестик прячет окно в системный трей (`Show hidden icons`) — автовозврат при закрытии игры или по клику в трее.
- [x] **13. Вкладки:** `Home`, `Versions` (в строке сборки кнопки `Mods` → внутри `Modrinth` / `CurseForge`, и `Launch`), `Settings`.
- [x] **14. Первый запуск и установщик:** выбор папки установки и данных через отдельный `OpenLauncher-Setup.exe` в том же визуальном стиле (Tauri v2 + та же система стекла и токенов).

## Журнал ADR

| ID | Решение | Статус |
|---|---|---|
| ADR-001 | Offline-only (до 5 аккаунтов, UUID v3) | Принято |
| ADR-002 | Без косметики и IAP; слот под кнопку поддержки | Принято |
| ADR-003 | Токены `--ol-*`, нулевые упоминания исходного гайда | Принято |
| ADR-004 | Карта проекта ведётся в `docs/` (Obsidian) | Принято |
| ADR-005 | `Tauri v2` + `Leptos` CSR WASM + shared Rust `core` crate | Принято |
| ADR-006 | Гибридное хранилище (`shared/` + `instances/<slug>/`) | Принято |
| ADR-007 | Отдельный installer (`OpenLauncher-Setup`) в том же дизайне | Принято |
| ADR-008 | Встроенное WebView2-окно для Modrinth | Принято | |
| ADR-009 | CurseForge полностью удалён (требуется личный `x-api-key`) | Принято | Оставлен Modrinth API v2 |
| ADR-010 | Добавлена Java 25 (Temurin API v3) для веток MC `26.x+` | Принято | 5 карточек в матрице |
| ADR-011 | Установщик автоматически закрывается через 3 сек после завершения | Принято | С обратным отсчётом в UI |
| ADR-012 | Отслеживание установленных модов (`installed_projects.json` + fallback) | Принято | Тусклая кнопка «Установлено» |
| ADR-013 | Вкладка `Logs` вынесена в верхнюю навигацию | Принято | Появляется с анимацией только при запуске/работе MC |
| ADR-014 | `OpenOptimize` (форк `ZakoOpt`, `LGPL-3.0`) пересобран для 8 Fabric-версий и автоматически встраивается при запуске без галочек | Принято | Кнопки `OpenOptimize` + `⚙` прямо в `TitleScreen` Minecraft |
| ADR-015 | 2.5D/3D воксельный персонаж со скином (Mojang API → fallback Steve) | Принято | Облегчённая прогулка всех аккаунтов: ~30 FPS в фокусе, 15 FPS в фоне, пауза в трее |
| ADR-016 | Экспорт/импорт сборок (`.mrpack` + ZIP с `instance.json`) | Принято | `crates/core/src/modpack.rs`: batch SHA1 lookup на Modrinth + `overrides/` |
| ADR-017 | Переключатель языка `RU / EN` в шапке | Принято | `ctx.tr(ru, en)` + `config.lang` |
| ADR-018 | Автоперенос и ручной импорт настроек `OpenOptimize` (`config/zakoopt.json`) | Принято | Авто-снапшот в `shared/openoptimize_profile.json` + импорт в `Versions → ⚙` |
| ADR-019 | Поддержка загрузчика `NeoForge` + бандл `openoptimize-1.21.1-neoforge.jar` | Принято | `maven.neoforged.net`, на NeoForge ставится `ImmediatelyFast` без `Fabric API` |
| ADR-020 | Вкл/выкл модов и паков (`.disabled`) + пакетное обновление модов в 1 клик | Принято | `POST /v2/version_files/update`, сохраняет `.disabled`, пропускает `openoptimize-*` |
| ADR-021 | Drag-and-drop (`.jar` / `.mrpack` / `.zip`) в окно лаунчера | Принято | Tauri `WindowEvent::DragDrop`; `.zip` определяется по содержимому (сборка или ресурс-пак) |
| ADR-022 | Discord Rich Presence на чистом Rust (`\\.\pipe\discord-ipc-*`) с вращающейся GIF | Принято | Дефолтный App ID `1584484259438141562` вшит (работает из коробки); `openlauncher-spin.gif` через raw GitHub URL |
