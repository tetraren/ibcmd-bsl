# Ready-to-Do B0 — выборочный перенос upstream (`dff2d484`) в `ibcmd-rs 0.5.1`

> Подготовлено `@analyst`. Полная очередь пакетов Пути B поверх дерева `953a636c` (`archive/0.5.0`), заякоренного на `upstream/master`.

## 1. Классификация компонентов `upstream/master` (`dff2d484`)

| Компонент | Rust-файлы (src/tests/ex) | Тесты (unit/integ) | Workspace deps | Решение |
|---|---:|---:|---:|---|
| `ibcmd-filedb` (1CD 8.3.8) | 20 / 4 / 1 | 59 / 37 | 0 | **TAKE** автономный crate + read-only CLI (`filedb inspect/verify`) |
| `ibcmd-apply-check` (localized presentations) | 24 / 0 / 0 | 139 / 0 | 5 | **TAKE** правила `rules.rs` + 3 upstream теста + 6 XML fixtures |
| `ibcmd-postgres` | 2 / 1 / 0 | 20 / 1 ign | 0 | **PARTIAL / отложить** (transport без consumer) |
| `ibcmd-restructure` (deferred TS indexes) | 25 / 1 / 1 | 88 / 9 | 2 | **PARTIAL (B2.2)** при подтверждённом SQL-кейсе |
| `ibcmd-translation` | 16 / 7 / 0 | 23 / 141 | 3 | **PARTIAL / отложить** (полный `translate` связан с новым EDT) |
| `ibcmd-native-deflate` | 2 / 0 / 0 | 0 / 0 | 0 | **PARTIAL / отложить** (encoder для packed byte parity, не ускоритель inflate) |
| `ibcmd-restructure-engine` | 91 / 34 / 0 | 214 / 208 | 9 + 3 dev | **SKIP** целиком |
| `ibcmd-config-apply` | 86 / 14 / 0 | 316 / 131 | 16 (35 trans) | **SKIP** целиком (S1 + `--recovery-backup` уже есть в `0.5.0`) |
| `mcp` / `agent --stdio` | 2+7 | 14+13 / 13+7 | `rmcp`/Tokio/policy | **SKIP** (`serve --stdio` уже есть в `0.5.0`) |
| `ibcmd-cancel`, `ibcmd-parallel` | 1 / 1 | 1 / 2 | 0 | **SKIP** (уже эквивалентно реализовано в `0.5.0`) |

## 2. Очередь пакетов реализации B1 / B2

1. **B1.1 — Streaming reliability (`--stream-stdout`):** `src/commands/cf.rs:1554–1573` — обязательная обработка `sink.flush()`, порядок `finish → flush → report frame`, не отправлять success report при broken pipe + тест `tests/fork_stream_stdout.rs`.
2. **B1.2 — Localized `apply_check` (`#1175/#1340`):** `src/apply_check/rules.rs` (whitelist `ExtendedPresentation`, `Format`, `EditFormat`, `ToolTip`, `RecordPresentation`, `ExtendedRecordPresentation`, `Caption`, `ShortCaption` + строгое распознавание `StandardTabularSections/StandardTabularSection/*`) + 3 upstream теста (`rules.rs:815`, `trees_tests.rs:368,375`) + 6 XML fixtures `tests/fixtures/localized/`.
3. **B1.3 — Bootstrap RAM оптимизации (4 последовательных измеряемых шага):**
   - early `drop(tree)` после `compile_bootstrap_source_tree` перед publication (`src/commands/cf.rs:955–994`);
   - consuming `into_rows(self)` в `src/mssql/empty_stage.rs:712–736` → move вместо clone в `base_free_cf.rs`, `partial_cf.rs`;
   - borrowed Format15 payloads в `crates/ibcmd-cf/src/bootstrap.rs:275–292` (через `ibcmd-v8::write_format15_stream`, без полной копии packed image);
   - построчная reopen validation в `crates/ibcmd-cf/src/bootstrap.rs:344–400` (по аналогии с upstream `:653–715`, через `decode_packed_archive`).
4. **B1.4 — Автономный `crates/ibcmd-filedb` + read-only CLI (`filedb inspect` / `filedb verify`):**
   - `U:crates/ibcmd-filedb/` + `tests/fixtures/file-infobase/*.1CD.gz` + `extensions-8327/*.1CD.gz`, без mutation API в CLI, все 59 unit + 37 integration upstream тестов + `tests/fork_filedb_cli.rs`.
5. **B2.1 — Single-pass descriptor cache (`#1360/#1363/#1369/#1375`):**
   - `DescriptorInput { stored: Arc<[u8]>, raw: String, tree: OnceLock<...> }` в `src/mssql_dump/{mod,metadata,model_export,refs}.rs` (без `ibcmd-ir`!) + 6 адаптированных upstream reuse-тестов + A/B замер CPU и peak Private Commit vs `0.5.0`.
6. **B2.2 (опционально) — Deferred TS indexes (`#1176/#1339`):** `src/restructure/{schema,reader,plan}.rs` + `ibcmd-schema/src/lib.rs` + 9 upstream тестов `v011_issue_1176.rs`.
