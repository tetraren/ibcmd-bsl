# Rebase & Backport Decision Ledger: `upstream/master` @ `dff2d484` → `v0.5.1`

> **Upstream commit:** `dff2d484849ebe6ee76d94773d0a126ea850f8af` (`Untru/ibcmd-rs`, `0.0.11-alpha`, +3 752 коммита после `v0.4.1`)
> **База форка:** `archive/0.5.0` (`953a636c`)
> **Итоговый релиз:** `v0.5.1` (заякорен поверх `upstream/master` для сброса `behind upstream`, с выборочным переносом автономных фич и измеренных оптимизаций)
> **Дата аудита:** 2026-12-21

## 1. Стратегическое решение (Go / No-Go)

По результатам живого дифференциального аудита (`Phase 0`) принято решение **Путь B**:
- **Эталон истины по CF/CFE (8.3.10 / 8.3.27 / 8.5.1):** наш `FormatResolver` v2 и доказанный на нативных оракулах кодек `0.5.0`.
- **Upstream (`dff2d484`):** рекомендательный источник; чистый `dff2d484` уступил `0.5.0` на всех проверенных реальных корпусах (включая `8.5.1`!), а по скорости и пиковой RAM на `cf export` также не показал преимущества.
- **Сброс `behind upstream`:** ветка `0.5.1` заякорена поверх `upstream/master`, а из `dff2d484` выборочно перенесены только автономные модули, локальные исправления с upstream unit-тестами и подтверждённые оптимизации.

### Сводка живого дифференциального прогона (`dff2d484` vs эталон / `0.5.0`)

| Корпус | `dff2d484` (disk) | `0.5.0` (`--stream-stdout`) | Совпадение `dff2d484` vs эталон | Главные дефекты `dff2d484` |
|---|---|---|---|---|
| `TestBSL` / `TestBSL v2` (8.5.1) | `rc=2` · 0.27s | `rc=0` · 100% | 18/19, 35/36 | Нет `ConfigDumpInfo.xml` (stale generations в `versions`) |
| `Enterprise20` (8.5.1, 116 302) | `rc=2` · 82.8s · 4 943 MiB | `rc=0` · **100%** | 116 043 / 116 302 | 5 форм (`Form.ChildItemsWidth` конфликт кодов), 236 Metadata diff, 12 Template diff |
| `ERP_UH` (8.3.27, 131 762) | `rc=2` · 110.2s · 5 591 MiB | `rc=0` · 73.3s · 3 936 MiB | 131 429 / 131 762 | Нет `Configuration.xml` (split V67), 327 diff, 6 miss |
| БИТ.Строительство (8.3.27, 117 148) | `rc=2` · 82.2s · 5 998 MiB | `rc=0` · 75.8s · 5 832 MiB | 113 518 / 117 148 | 64 failed + 1 516 opaque + 2 647 diff, нет `Configuration.xml` и `ConfigDumpInfo.xml` |
| УАТ (8.3.10, 22 255) | `rc=2` · 13.9s · 1 723 MiB | `rc=2` · 8.7s · 1 508 MiB | 20 029 / 22 255 | 25 failed + 485 opaque + 1 797 diff, нет `Configuration.xml` |
| 10 расширений CFE | 1/10 exact (6× `rc=2`) | **10/10 exact** | 1/10 exact | 3× `files=0` (legacy `1`/`80316`), 263 diff, 8 miss |

---

## 2. Матрица решений (`APPLY` / `MERGE` / `SKIP` / `REJECTED`)

| Компонент / идея в `dff2d484` | Решение | Обоснование и артефакты | Условие пересмотра при следующем rebase |
|---|---|---|---|
| **Streaming reliability (`sink.flush()` + broken pipe)** | **APPLY (B1.1)** | `src/commands/cf.rs` (пропагация ошибки `flush`), `tests/fork_stream_stdout.rs` (2/2) | Не требуется, зафиксировано тестами |
| **`apply_check`: localized presentations (`#1175/#1340`)** | **MERGE (B1.2)** | `src/apply_check/{rules,trees_tests}.rs` + 6 XML `tests/fixtures/localized/*` (132/0/6) | Проверять только новые diff в `crates/ibcmd-apply-check/src/apply_check/rules.rs` |
| **Bootstrap RAM: early `drop(tree)`, `into_rows()`, borrowed Format15, row-wise reopen** | **APPLY (B1.3)** | `src/commands/cf.rs`, `src/mssql/{empty_stage,base_free_cf,partial_cf}.rs`, `crates/ibcmd-cf/src/{archive,bootstrap}.rs` | Проверять `crates/ibcmd-cf/src/bootstrap/streamed.rs` только при профиле пика на гигантских `Template.bin` |
| **`crates/ibcmd-filedb` (1CD 8.3.8) + read-only CLI** | **APPLY (B1.4)** | Автономный крейт (0 workspace deps), **83/83** upstream тестов + `filedb inspect/verify` (`tests/fork_filedb_cli.rs` 2/2) | При изменении `crates/ibcmd-filedb/` обновлять целиком; mutation CLI пока не открывать |
| **Single-pass descriptor cache (`#1360/#1363/#1369/#1375`)** | **REJECTED (B2.1)** | A/B на `ERP_UH` и БИТ.Строительство: 100% byte-exact, wall −3.1..−5.0%, но **peak Private +10.2%..+28.2% (+0.6..1.1 GiB)** из-за удержания AST `Brace` | Повторно оценивать только если upstream перейдёт на streaming/evicting кэш без роста RAM |
| **XDTO Base64 final 64-char line** | **MERGE (B2.2.1)** | `src/restructure/caches/{xdto_types,tests_unit}.rs` (+1 upstream тест) | Закрыто тестом |
| **`apply_check` unknown catalog rev 999 guard** | **MERGE (B2.2.2)** | `src/apply_check/record_format_tests.rs` (+1 upstream тест) | Закрыто тестом |
| **Registry synonyms structural-edit guard** | **MERGE (B2.2.3)** | `src/mssql_config_apply/{synonyms,synonyms_tests,mod}.rs` (+1 upstream тест) | Проверять только изменения `mssql_config_apply/synonyms.rs` |
| **Fail-closed `CommonAttribute` validation** | **MERGE (B2.2.4)** | `src/restructure/common.rs` (+4 upstream теста `declared_separation_tests`) | Закрыто тестами |
| **First attribute class remap (`registry.rs` + `si/classes.rs`)** | **SKIP (defer B2.2.5)** | Средний/повышенный риск (~220 LOC + 7 тестов); делать отдельным коммитом при реальном SQL-кейсе | Пересмотреть при появлении S1-сценария добавления первого реквизита в пустой класс |
| **41-крейтовый рефакторинг + `ClassSchema`/`ibcmd-ir` + CF/CFE парсеры upstream** | **SKIP** | Уступает `0.5.0` по точности на 8.3.10/8.3.27/8.5.1/CFE и по скорости/RAM на экспорте | Пересматривать только если upstream закроет системные кластеры (см. `phase0-go-nogo-report.md`) и появится потребность в `ibcmd-ir` |
| **8.5.4 / XML 2.22 (`V79`)** | **SKIP (low priority)** | `M/root.rs` upstream ещё не знает `80504` в `version_storage_format`; доработаем отдельно при наличии штатного `ibcmd` 8.5.4 | Пересмотреть после стабилизации `V79` + нативного oracle 8.5.4 |
| **Первая публикация в пустую ИБ (`restructure-engine/bootstrap/*`, `first.rs`)** | **SKIP** | ~17.5k LOC, жёсткая привязка к `ibcmd-ir` + `ibcmd-format-schema` + `portable` | Только вместе с переходом на `ibcmd-ir` |
| **`portable`/`snapshot` планировщик, `file_apply`, `postgres_apply`, `config_reset/repair`** | **SKIP** | Замена работающего MSSQL-пути (`portable`) или запись в 1CD/PG бэкенды | Пересматривать при появлении требования записи в 1CD/PG |
| **`ibcmd-postgres` (transport)** | **SKIP (defer)** | Автономный (0 workspace deps, 3 файла), но без consumer не даёт пользовательской функции | Брать сразу при появлении задачи PG read-only |
| **`ibcmd-translation` / новый `ibcmd-edt`** | **SKIP** | Транзитивно 13 крейтов (8 нет в `0.5.0`), завязан на новый EDT pipeline | Пересмотреть при требовании EDT 2026.x / автономного перевода |
| **`mcp` / `agent --stdio`** | **SKIP** | Завязан на `rmcp`, Tokio, settings, pinned snapshots, policy; в `0.5.0` уже есть `serve --stdio` | Пересмотреть при задаче MCP-сервера |
| **`ibcmd-native-deflate`** | **SKIP** | Encoder для packed byte parity (zlib 1.3.1), не ускоритель inflate; меняет packed hashes | Не включать по умолчанию; только feature-gated при нужде |
| **`ibcmd-cancel`, `ibcmd-parallel`** | **SKIP** | Уже эквивалентно реализованы в `src/{cancel,parallel}.rs` | Пропускать, если не изменится алгоритм |
| **Остальные `apply_check`/`mssql_config_apply`/`restructure` (`existing_catalog`, `removals`, `objects`, `dynamic*`, `plan` adoption, `entry`, `names`)** | **SKIP** | Завязаны на `Platform85_1529`, `DerivedCacheDelta`, `ibcmd_dynamic_generation` или требуют отдельного SQL deletion/layout gate | Проверить в `b2-apply-restructure-audit.md` перед следующим rebase |

---

## 3. Протокол для следующего rebase (`dff2d484` → новый `upstream/master`)

1. Снять diff `git diff --stat dff2d484..<new_upstream>` только по зонам из таблицы выше:
   - Если `crates/ibcmd-filedb/` изменился → обновить целиком и прогнать `cargo test -p ibcmd-filedb --all-targets`.
   - Если изменились `apply_check/rules.rs`, `mssql_config_apply/synonyms.rs`, `restructure/common.rs`, `restructure/caches/xdto_types.rs` → проверить точечный diff и добрать новые unit-тесты.
   - Если в upstream не закрыты корневые кластеры из `phase0-go-nogo-report.md` (split V67, `DefaultDynamicListSettingsForm`, `DefaultConstantsForm`, `Form.ChildItemsWidth`, `remove_stale_cf_generations`, legacy CFE `1`/`80316`, historical MOXCEL/Form ladders) → **не тратить время на повторную оценку полного перехода на upstream-кодеки**.
2. Любую идею оптимизации скорости/RAM принимать **только после A/B замера** (`ab_051_vs_050.py` на `ERP_UH` и БИТ.Строительство): 100% SHA-256 parity и отсутствие регрессии RAM > +5%.

## 4. Приложенные документы аудита

- [phase0-133-files-audit.md](./phase0-133-files-audit.md) — полная матрица 133 файлов форка (`DROP 23 + ISOLATE 23 + HOOK 15 + DIFF-GATE 72`) и анализ DAG 41 крейта.
- [phase0-go-nogo-report.md](./phase0-go-nogo-report.md) — разбор живых дифференциальных прогонов (`small`, 10 CFE, 4 больших CF) и кластеризация 20–35 семейств дефектов `dff2d484`.
- [b0-feature-inventory.md](./b0-feature-inventory.md) — инвентарь новых/обновлённых компонентов upstream (`TAKE / PARTIAL / SKIP`) и очередь пакетов B1/B2.
- [b2-apply-restructure-audit.md](./b2-apply-restructure-audit.md) — детальный аудит `apply_check`, `mssql_config_apply` и `restructure` (разделение автономных пакетов B2.2.1–B2.2.5 и отклонённых кусков).
