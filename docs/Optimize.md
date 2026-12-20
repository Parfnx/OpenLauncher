---
title: OpenOptimize (In-Game Bench Mod)
tags:
  - optimize
  - openoptimize
  - fabric
  - lgpl
status: built
---

# OpenOptimize (In-Game Bench Mod)

Связано с: [[00 Index]], [[API Integrations]], [[Java Scanner]], [[Decisions & Open Questions]]

## Архитектура

- Форк исходников `3ako/ZakoOpt` (`v2.1.12`, **`LGPL-3.0`**) в `mods/openoptimize/`
- Сохранены оригинальные `COPYING`, `COPYING.LESSER`, `NOTICE` (атрибуция **Zako**, `https://t.me/StarikZako`); перечень правок — `mods/openoptimize/CHANGES_OPENOPTIMIZE.md`
- Пересобраны **8 Fabric JAR** + **1 NeoForge JAR** через Temurin JDK 25 + Gradle 9.7.1 + Fabric Loom 1.18.4:
  - Fabric: `1.21.1`, `1.21.4`, `1.21.8`, `1.21.10`, `1.21.11`, `26.1.2`, `26.2`, `26.3`
  - NeoForge: `1.21.1` (`openoptimize-1.21.1-neoforge.jar`, с пропатченным `META-INF/neoforge.mods.toml` и иконкой OpenLauncher)
  - Лежат в `assets/openoptimize/` и **вшиты прямо внутрь `OpenLauncher.exe`**

## Что изменено в `OpenOptimize`

- Все видимые имена в UI, `ru_ru.json`, `en_us.json`, `DebugInfo`, `Guard`, `SodiumOptions`, `fabric.mod.json` переименованы в **`OpenOptimize`**
- Временный мир бенчмарка: `openoptimize-benchmark`
- Иконка заменена на монохромный куб OpenLauncher (`128×128`)
- Апстрим-проверка обновлений (`UpdateCheck`) отключена, чтобы не предлагало затереть `OpenOptimize`
- В левом верхнем углу `TitleScreen` добавлены кнопки **`OpenOptimize`** (запуск интерактивного бенчмарка/подбора настроек `Bench.confirm`) и **`⚙`** (экран всех функций + `Monitor` / `Compare`)
- При первом запуске автоматически всплывает мастер «OpenOptimize: подобрать настройки?»

## Автоматическое встраивание в лаунчере (`crates/core/src/openoptimize_bundle.rs`)

- При запуске **любой Fabric-сборки** (`1.21.1`…`26.3`) или **NeoForge `1.21.1`**, без каких-либо галочек:
  1. Удаляются конфликтующие `zakoopt-*.jar` / старые `openoptimize-*.jar` из `mods/`
  2. Записывается соответствующий `openoptimize-<mc>[-neoforge].jar`
  3. Докачиваются обязательные зависимости с Modrinth API v2 (если их ещё нет): для Fabric — `Fabric API` (`P7dR8mSH`) + `ImmediatelyFast` (`5ZwdcRci`), для NeoForge — только `ImmediatelyFast` (`5ZwdcRci`).
- Профиль `config/zakoopt.json` автоматически сохраняется в `shared/openoptimize_profile.json` при выходе из MC и подставляется в новые сборки (или импортируется вручную в `Versions → ⚙`).
