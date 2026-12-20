---
title: Java Scanner
tags:
  - java
  - settings
  - compatibility
status: built
---

# Java Scanner

Связано с: [[00 Index]], [[API Integrations]], [[Architecture]], [[Decisions & Open Questions]]

## Реализация (`crates/core/src/java.rs`)

- **Автоскан Windows:**
  - `shared/runtimes/` (скачанные через OpenLauncher)
  - Пользовательские пути (`custom_java_paths`)
  - `JAVA_HOME` и `PATH`
  - Реестр Windows (`JavaSoft`, `Eclipse Adoptium`, `Eclipse Foundation`, `Azul Systems`, `BellSoft`, `Microsoft`, `Amazon`) — 64-bit и 32-bit ветки
  - Стандартные каталоги: `Program Files`, `Program Files (x86)`, `LocalAppData`, `.minecraft/runtime`, `PrismLauncher`, `ATLauncher`, `ModrinthApp`, `scoop`, `.jdks`
- **Ручной выбор:** кнопка `Выбрать папку…` (глубокий рекурсивный скан) и `Выбрать javaw.exe…` в `Settings`.
- **Пробник версии:** быстрый разбор `<JAVA_HOME>/release` с fallback на `java -XshowSettings:properties -version` (`CREATE_NO_WINDOW`).
- **Дедупликация:** канонический путь (`std::fs::canonicalize`).
- **Автозагрузка недостающей Java:** `Eclipse Adoptium Temurin` API v3 (`jre/hotspot/normal/eclipse`) → безопасная распаковка в `shared/runtimes/temurin-{major}/`.

## Матрица совместимости Java → Minecraft

| Java major | Диапазон MC | Логика |
|---|---|---|
| `8` | `1.0 – 1.16.5` | Строго Java 8 (для старых Forge/модов) |
| `16` | `1.17 – 1.17.1` | Совместима Java 16 или 17 |
| `17` | `1.18 – 1.20.4` | Java 17 (или 21 для большинства 1.20) |
| `21` | `1.20.5 – 1.21.x` | Java 21 |
| `25` | `26.x+` | Java 25 (Eclipse Temurin API v3) |

При запуске `crates/core/src/launch.rs` читает `javaVersion.majorVersion` напрямую из JSON конкретной версии Mojang. Ручной `java_override` задаётся на уровне каждой сборки в `Versions` (`⚙`).
