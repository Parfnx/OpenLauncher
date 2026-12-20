---
title: OpenLauncher — Project Map
tags:
  - project
  - moc
  - minecraft-launcher
status: built
---

# OpenLauncher — Project Map

> [!success] Сборка завершена
> `dist/OpenLauncher.exe`, `dist/OpenLauncher-Setup.exe` и `dist/WebView2Loader.dll` скомпилированы под Windows 10/11 (`x86_64-pc-windows-gnu`).

## Визуальная карта

![[OpenLauncher Map.canvas]]

## Разделы

- [[Architecture]] — workspace, `Tauri v2` + `Leptos` CSR WASM, `ol-core`, `ol-installer`
- [[Design System]] — токены `--ol-*`, локальные шрифты с кириллицей, стекло и ambient-фон
- [[API Integrations]] — Modrinth v2 (+ встроенное WebView2-окно), Mojang, Fabric, Forge, Adoptium (Java 8/16/17/21/25)
- [[Java Scanner]] — автоскан Windows, выбор папки, глубокий скан, загрузка Temurin, матрица совместимости
- [[Optimize]] — разбор `ZakoOpt` (`LGPL-3.0`), кнопка `Optimize` и оптимизации для слабых ПК
- [[Accounts & Security]] — до 5 offline-аккаунтов (UUID v3), безопасность распаковки и ключей
- [[Decisions & Open Questions]] — закрытые 14 вопросов и ADR-001…ADR-008

## Прогресс сборки

- [x] Среда проверена (`rustc 1.100.1`, `x86_64-pc-windows-gnu`, `wasm32-unknown-unknown`, WebView2 OK)
- [x] Логотип NanoBanana (`assets/icons/logo.png`, `icon.png`, `icon.ico`)
- [x] Локальные шрифты (`Oswald`, `Manrope`, `Golos Text`) и `shared-web/`
- [x] `crates/core` (`ol-core`)
- [x] `crates/ui` (`ol-ui`, Leptos WASM) + `crates/app` (`ol-app`, Tauri v2 + трей)
- [x] `crates/installer-ui` + `crates/installer` (`OpenLauncher-Setup`)
- [x] Сборка релизных бинарников (`dist/`) и проверка чистоты токенов/зависимостей
