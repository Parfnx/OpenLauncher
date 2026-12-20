---
title: Accounts & Security
tags:
  - accounts
  - security
  - scope
status: locked
---

# Accounts & Security

Связано с: [[00 Index]], [[Architecture]], [[Decisions & Open Questions]]

## Offline-аккаунты (v1)

- Лицензионные аккаунты (Microsoft / OAuth) в v1 **не реализуются**.
- Лимит: **до 5** offline-профилей в `config.json`.
- Валидация никнейма: `3..=16` символов (`[A-Za-z0-9_]`), уникальность без учёта регистра.
- UUID: детерминированный UUID v3 из байтов `"OfflinePlayer:<name>"` (MD5 с выставленными битами version=3 и variant=RFC4122).
- Переключение активного аккаунта доступно прямо на `Home` и в `Settings`.

## Минимализм

- Никакой косметики, плащей, магазина или внутриигровых покупок.
- Один незаметный зарезервированный слот под будущую кнопку поддержки разработчика (сейчас без платёжных ссылок/заглушек, или скрыт/нейтральная подпись внизу `Settings`).
- Никакой телеметрии.

## Безопасность

- `CurseForge API key` хранится только локально в `config.json` (или задаётся через env `CURSEFORGE_API_KEY` при сборке).
- Проверка `SHA1` / `SHA512` для скачиваемых артефактов, библиотек, ассетов и модов.
- Защита от `zip-slip` при распаковке `.zip` / `.mrpack` / `natives` / архива Temurin JRE.
- Встроенное WebView2-окно для CurseForge/Modrinth ограничено доверенными доменами (`curseforge.com`, `modrinth.com`).
- `javaw.exe` запускается без `cmd /c` (прямой `Command::new(java_path).args(...)`).
