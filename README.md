# ibcmd-bsl (движок 1С для BSLunpack / 1c-bsl-mcp-suite)

Развитие [Untru/ibcmd-rs](https://github.com/Untru/ibcmd-rs) с маршрутизацией форматов `FormatResolver v2`, потоковым экспортом `--stream-stdout`, поддержкой частичной сборки `--partial`, чтением файловых баз `1Cv8.1CD` и 100% побайтной распаковкой/сборкой `.cf` и `.cfe` (платформы `8.3.10` – `8.5.1`).

[![Rust](https://img.shields.io/badge/Rust-edition%202024-orange)](#как-собрать-самому)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue)](LICENSE)

Используется как встроенный кодек-движок в **[bsl-unpack](https://github.com/tetraren/bsl-unpack)** и комплекте **[1c-bsl-mcp-suite](https://github.com/tetraren/1c-bsl-mcp-suite)**.

---

## Ключевые особенности

- **`FormatResolver v2` и `.ibcmd-format.json`** - декларативное определение и фиксация профиля формата хранения (ревизия контейнера, режим совместимости, диалект XML) для `.cf` и `.cfe`.
- **Потоковый вывод `--stream-stdout`** - параллельное декодирование на `rayon`, выдача бинарных фреймов `(путь, байты)` и JSON-отчёта прямо в `stdout` для in-memory обработки без лишней записи на диск.
- **Поддержка старых и современных форматов CF/CFE (`8.3.10` – `8.5.1`)** - `container revision 2`, исторические ревизии `Configuration.xml` / `Form` / `MOXCEL` / `Role.Rights` / `CommandInterface`, расширения `.cfe`, частичная сборка патчей `--partial` + `MergeSettings.xml`.
- **Read-only инспекция `1Cv8.1CD`** - подкоманды `filedb inspect` и `filedb verify` для файловых баз 1С 8.3.8.

---

## Основные команды CLI

```bash
# Версия
ibcmd-bsl --version

# Работа с бинарными файлами CF / CFE
ibcmd-bsl cf inspect <file.cf>
ibcmd-bsl cf verify <file.cf>
ibcmd-bsl cf resolve <file.cf>
ibcmd-bsl cf export <file.cf> --out <dir>
ibcmd-bsl cf export <file.cf> --stream-stdout
ibcmd-bsl cf bootstrap <xml-dir> <out.cf> --base-free
ibcmd-bsl cf extract <file.cf> <paths...>

# Read-only инспекция файловой базы 1Cv8.1CD
ibcmd-bsl filedb inspect <path-to-1Cv8.1CD>
ibcmd-bsl filedb verify <path-to-1Cv8.1CD>

# Конвертация форматов (XML / EDT / CF)
ibcmd-bsl convert <args...>

# Полная справка по подкомандам и ключам
ibcmd-bsl --help
ibcmd-bsl cf --help
```

Ключевые переменные окружения: `IBCMD_RS_LEGACY_EXPORT=1`, `IBCMD_RS_NATIVE_FORM_WRITER=never`, `IBCMD_DB_PSW`, `IBCMD_USER_PSW`.

---

## Как собрать самому

Требования: Rust toolchain (edition 2024, `cargo`).

```bash
# Релизная сборка бинарника
cargo build --release --bin ibcmd-bsl

# Быстрая итерационная сборка
cargo build --profile iter --bin ibcmd-bsl

# Тесты схемы и filedb
cargo test -p ibcmd-schema
cargo test -p ibcmd-filedb
```

---

## Благодарности и лицензия

- Огромная благодарность авторам оригинального **[Untru/ibcmd-rs](https://github.com/Untru/ibcmd-rs)** за базовую Rust-реализацию форматов 1С.
- **Saby / v8unpack** - за открытые наработки по бинарным контейнерам `.cf` / `.cfe`.
- Распространяется под лицензией **MIT** - см. [LICENSE](LICENSE).
