# ibcmd-rs (форк для BSLunpack / 1c-bsl-mcp-suite)

Форк [Untru/ibcmd-rs](https://github.com/Untru/ibcmd-rs) (база `v0.4.1`) с потоковым экспортом, расширенной поддержкой старых форматов `.cf` (до 8.3.27) и исправлениями для полной распаковки конфигураций 1С:ERP и расширений `.cfe`.

[![Rust](https://img.shields.io/badge/Rust-edition%202024-orange)](#как-собрать-самому)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue)](LICENSE)

Используется как встроенный кодек-движок в **[bsl-unpack](https://github.com/tetraren/bsl-unpack)** и комплекте **[1c-bsl-mcp-suite](https://github.com/tetraren/1c-bsl-mcp-suite)**.

---

## Ключевые особенности форка

- **Потоковый вывод `--stream-stdout`** - параллельное декодирование на `rayon`, выдача бинарных фреймов `(путь, байты)` и JSON-отчета прямо в `stdout` для in-memory обработки без лишней записи на диск.
- **Поддержка старых форматов CF (< 8.3.27, включая 8.3.10)** - `container revision 2`, старые ревизии `Configuration.xml` / `Form` / `MOXCEL` / `Role.Rights` / `CommandInterface`, `ExternalDataSource`, `StyleItem`, `Predefined`, `Interface.bin` и защита хвостов атрибутов форм.
- **Точная диагностика и работа с крупными конфигурациями** - проверено на полной 1С:ERP и legacy-выгрузках (`18 000+` объектов, корректная классификация поврежденных deflate-потоков).

---

## Основные команды CLI

```bash
# Версия
ibcmd-rs --version

# Работа с бинарными файлами CF / CFE
ibcmd-rs cf inspect <file.cf>
ibcmd-rs cf verify <file.cf>
ibcmd-rs cf export <file.cf> --out <dir>
ibcmd-rs cf export <file.cf> --stream-stdout
ibcmd-rs cf extract <file.cf> <paths...>

# Конвертация форматов (XML / EDT / CF)
ibcmd-rs convert <args...>

# Полная справка по подкомандам и ключам
ibcmd-rs --help
ibcmd-rs cf --help
```

Ключевые переменные окружения: `IBCMD_RS_LEGACY_EXPORT=1`, `IBCMD_RS_NATIVE_FORM_WRITER=never`, `IBCMD_DB_PSW`, `IBCMD_USER_PSW`.

---

## Как собрать самому

Требования: Rust toolchain (edition 2024, `cargo`).

```bash
# Релизная сборка бинарника
cargo build --release --bin ibcmd-rs

# Быстрая итерационная сборка
cargo build --profile iter --bin ibcmd-rs

# Тесты схемы
cargo test -p ibcmd-schema
```

---

## Благодарности и лицензия

- Огромная благодарность авторам оригинального **[Untru/ibcmd-rs](https://github.com/Untru/ibcmd-rs)** за базовую Rust-реализацию форматов 1С.
- **Saby / v8unpack** - за открытые наработки по бинарным контейнерам `.cf` / `.cfe`.
- Распространяется под лицензией **MIT** - см. [LICENSE](LICENSE).
