---
title: API Integrations
tags:
  - api
  - modrinth
  - mojang
  - forge
  - fabric
status: built
---

# API Integrations

Связано с: [[00 Index]], [[Architecture]], [[Java Scanner]], [[Decisions & Open Questions]]

> [!note] CurseForge убран
> В связи с требованием личного API-ключа (`x-api-key`) CurseForge полностью вырезан из лаунчера. Основной встроенный каталог — Modrinth API v2.

## Modrinth API v2

- База: `https://api.modrinth.com/v2`
- Без ключа, уникальный `User-Agent: OpenLauncher/0.1.0`
- Поддержка типов проектов: `mod`, `resourcepack`, `modpack`
- Эндпоинты:
  - `GET /search?query=...&facets=...&index=...&limit=20&offset=...`
  - `GET /project/{id}`
  - `GET /project/{id}/version?loaders=[...]&game_versions=[...]`
- Отслеживание установленных модов/текстурпаков: `instances/<slug>/installed_projects.json` + fallback по имени файла (кнопка «Установить» заменяется на тусклую «Установлено»).
- Установка модпака `.mrpack`: разбор `modrinth.index.json`, скачивание файлов с проверкой хешей, безопасная распаковка `overrides/`.
- После установки мода: автоматический разбор `dependencies` с кнопкой `Скачать` у каждой и `Скачать все` внизу.

## Mojang, Fabric, Forge, Adoptium

- **Mojang Vanilla:** `https://piston-meta.mojang.com/mc/game/version_manifest_v2.json`
- **Fabric:** `https://meta.fabricmc.net/v2/versions/loader/{game_version}` → `/profile/json`
- **Forge:** `https://maven.minecraftforge.net/net/minecraftforge/forge/maven-metadata.xml` + `forge-{mc}-{forge}-installer.jar`
- **Eclipse Adoptium Temurin (автозагрузка Java):** `https://api.adoptium.net/v3/binary/latest/{major}/ga/windows/x64/jre/hotspot/normal/eclipse` (`major`: 8, 16, 17, 21, **25** для MC 26.x+)
