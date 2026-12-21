# Upstream Backports Registry (`Untru/ibcmd-rs` → `tetraren/ibcmd-bsl` `0.5.1+`)

Реестр выборочных переносов из `upstream/master` (`dff2d484`) на нашу кодовую базу `0.5.0` (`953a636c`).
Базовый принцип: наш `FormatResolver` v2 и доказанный на нативных оракулах разбор CF/CFE (8.3.10 / 8.3.27 / 8.5.1) являются эталоном; из upstream переносятся автономные модули, локальные правила с upstream unit-тестами и измеримые оптимизации памяти/скорости.

| Пакет | Upstream источник (`dff2d484`) | Локальные файлы | Тесты / верификация | Статус |
|---|---|---|---|---|
| **B1.1** Streaming reliability | `src/commands/cf.rs` / `output_writer.rs` | `src/commands/cf.rs`, `tests/fork_stream_stdout.rs` | `commands::cf::tests::frame_sink_*`, `fork_stream_stdout` (parity + broken pipe) | done |
| **B1.2** Localized `apply_check` (`#1175/#1340`) | `crates/ibcmd-apply-check/src/apply_check/{rules,trees_tests}.rs` + `tests/fixtures/localized/*` | `src/apply_check/{rules,trees_tests}.rs`, `tests/fixtures/localized/*` | 3 upstream unit-теста (`localized_*`) + `apply_check::` (132/0/6) | done |
| **B1.3** Bootstrap RAM optimization | `src/commands/cf.rs:858-890`, `crates/ibcmd-cf/src/bootstrap.rs:393-426,653-715` | `src/commands/cf.rs`, `src/mssql/{empty_stage,base_free_cf,partial_cf}.rs`, `crates/ibcmd-cf/src/{archive,bootstrap}.rs` | `ibcmd-cf --lib` (8/0/0), `cf_bootstrap` (4/0/0), `cf_bootstrap_partial` | done |
| **B1.4** Autonomous `ibcmd-filedb` (1CD 8.3.8) + read-only CLI | `crates/ibcmd-filedb/*` + `tests/fixtures/file-infobase/*` + `extensions-8327/*` | `crates/ibcmd-filedb/*`, `Cargo.toml`, `src/commands/filedb.rs`, `src/{cli,main}.rs`, `tests/fork_filedb_cli.rs` | `ibcmd-filedb --all-targets` (83/0/0) + `fork_filedb_cli` (2/0/0) | done |
| **B2.1** Single-pass descriptor cache (`#1360/#1363/#1369/#1375`) | `crates/ibcmd-dump/src/mssql_dump/{metadata,model_export}.rs` | reverted (`src/mssql_dump/model_export.rs`) | A/B benchmark: 100% byte-exact, wall −3.1%..−5.0%, **peak Private +10.2%..+28.2% (+0.6..1.1 GiB)** → rejected by RAM gate | rejected (RAM) |
| **B2.2.1** XDTO Base64 final full 64-char line | `crates/ibcmd-restructure-engine/src/restructure/caches/{xdto_types,tests_unit}.rs` | `src/restructure/caches/{xdto_types,tests_unit}.rs` | `xdto` (20/0/0) | done |
| **B2.2.2** `apply_check` unknown catalog revision guard | `crates/ibcmd-apply-check/src/apply_check/record_format_tests.rs` | `src/apply_check/record_format_tests.rs` | `apply_check::` (133/0/6) | done |
| **B2.2.3** Registry synonyms structural-edit guard | `crates/ibcmd-config-apply/src/mssql_config_apply/{synonyms,synonyms_tests,mod}.rs` | `src/mssql_config_apply/{synonyms,synonyms_tests,mod}.rs` | `mssql_config_apply::` (203/0/0) | done |
| **B2.2.4** Fail-closed `CommonAttribute` validation | `crates/ibcmd-restructure-engine/src/restructure/common.rs` | `src/restructure/common.rs` | `restructure::` (197/0/0) | done |
