# Ready-to-Do — Phase 0: реконструкция `ibcmd-rs` 0.5.1

> Подготовлено `@analyst` на базе `4a982bdf..953a636c` vs `upstream/master` (`dff2d484`).

## 1. Вывод

- Подтверждена дельта `4a982bdf..953a636c`: **133 файла, +33 641 / −5 065**. Целевая база `dff2d484`, 41 workspace-крейт.
- Классификация: **DROP 23 + ISOLATE 23 + HOOK 15 + DIFF-GATE 72 = 133**.
- `ibcmd-cf` и `ibcmd-v8` допускают **нулевую дельту** для streamed publication. Выявлены противоречия согласованного плана с upstream-контрактами Format15/16, V79, CLI и CFE streaming — решения ниже.
- Выполнен статический аудит через `git diff/show/ls-tree`. Сборка, тесты, корпусные и perf-гейты проверяются на следующем шаге Phase 0.

## 2. Нормативная база

- `rebase_plan_0_5_1.md:13–52,70–85` — реконструкция, закрытые маршруты, изоляция профилей, C1/C2.
- `docs/architecture/cf-format-resolution.md:65–80,152–186` — явная цель → проверенный manifest → именованное предположение; повреждённый manifest ≠ отсутствующий.
- `docs/architecture/format-router-v2.md:9–39,43–73` — единственный resolver, отсутствие build identity и версионных bool в кодеках, прямой writer и грамматическая лестница.
- `docs/architecture/standalone-core.md:8–47,48–109` — независимые оси, standalone runtime, opaque preservation, самостоятельные способности `Overlay`, `Bootstrap`, `Convert`, preflight до публикации.
- Все номера строк ниже относятся к `dff2d484`, если не обозначено **F** (`953a636c`).

## 3. Полная матрица 133 файлов

Обозначения: `K(name)` = `crates/ibcmd-name/src/`; `D` = `K(dump)mssql_dump/`; `M` = `K(metadata-model)metadata_model/`; `B` = `src/compiler/bodies/`; `S` = `src/mssql_dump/`. Фигурные скобки перечисляют отдельные файлы. Номера — порядковые в `git diff --name-only 4a982bdf 953a636c`.

### 3.1. DROP / ABSORBED — 23

| № | Исходные файлы | Решение |
|---|---|---|
| 2–4 | `.github/workflows/{ci,offline-e2e,release}.yml` | Не воспроизводить удаления. Сохранить upstream CI; `release.yml:4–6` слушает `v*`, форковый workflow — числовые теги. |
| 5–7 | `.gitignore`, `AGENTS.md`, `AUTHORS.md` | Не переносить старый ignore-ханк и отдельный AUTHORS; атрибуцию сохранить в fork docs. Upstream содержит `AGENTS.md`: исключить из публичной ветки отдельным удалением C2 согласно плану, не путать с поглощением. |
| 11 | `README.md` | Не заменять актуальный upstream README старой редакцией; fork-инструкции отдельно. |
| 12–14 | `crates/ibcmd-cf/{Cargo.toml,src/bootstrap.rs,src/bootstrap_file.rs}` | Удалить форковую реализацию и её SHA-256 dependency. Upstream `bootstrap.rs:50–51`, `bootstrap/streamed.rs:28–117` уже предоставляет generic publication. |
| 15 | `crates/ibcmd-schema/src/configuration_root.rs` | `Interface` уже имеется в `:4,18,267,288`, также `K(format-schema)configuration_root.rs:82,252`. |
| 18–19 | `crates/ibcmd-v8/src/{reader,writer}.rs` | Форковые copy/stream API обслуживали `bootstrap_file.rs` F:162,213. Upstream `writer.rs:115` — `write_format15_streamed`; validation принадлежит `ibcmd-cf`. |
| 24–26 | `crates/ibcmd-xml/src/source_tree/{inventory,mod,reader}.rs` | Не переносить `SourceInventory` и расширение видимости helpers. Использовать `reader.rs:87–106` `read_bootstrap_inventory`. **Не полная эквивалентность:** большие parents требуют отдельного intake P5. |
| 47 | `B/mod.rs` | Старое объявление `mod form_wire_profile` не нужно; профиль принадлежит `ibcmd-format-schema`. |
| 54 | `src/compiler/families/business_object/register_native.rs` | `OnRegistrationPeriod` уже `K(format-schema)chart_of_calculation_types.rs:45–60`, `K(schema)lib.rs:19259`; старый alias `OnBasePeriod` не восстанавливать без fixture. |
| 86–87 | `src/module_blob/{form_root_42,form_root_42_rules}.rs` | Не повторять удаления. Оставить upstream `K(form-body)form_root_42*.rs` и `form_root_42/retained.rs`; bypass в `blob.rs`. |
| 120 | `S/output_writer.rs` | Форковый `single_thread_to_sink` не нужен: `D/output_writer.rs:372–377` уже есть `from_env_to_sink`. |
| 128 | `S/tests/onecdec.rs` | Старые адаптации внутренних тестовых структур не переносить поверх актуальных тестов. |
| 131 | `tests/cf_bootstrap_package_intent.rs` | Не менять ожидаемую диагностику на `format_resolution_failed`; сохранить upstream package-intent errors `:105–163,1000–1043`. |

### 3.2. ISOLATE — 23

| № | Исходные файлы | Назначение |
|---|---|---|
| 1 | `.github/workflows/ci-release.yml` | C1, отдельный форковый workflow; актуализировать команды под workspace. |
| 8 | `CHANGELOG.md` | C1 → `CHANGELOG.fork.md`. |
| 27–28 | `docs/architecture/{cf-format-resolution,format-router-v2}.md` | C1; добавить новый `fork-boundary.md`. `standalone-core.md` уже upstream. |
| 29–36 | `scripts/cf-lab/{audit,check_wrapper,corpus,coverage_lab,replay,summarize_coverage,test_corpus,test_coverage_lab}.py` | C1, отдельная лаборатория, без изменений runtime. |
| 58 | `src/format_resolver.rs` | C1 → `crates/ibcmd-format-resolver/src/{lib,manifest,profile,route,resolve}.rs`; технические адаптеры C2. |
| 85 | `src/module_blob/form_revision_ladder.rs` | C1 → `K(legacy-833)form_revision_ladder.rs`; F:2212 `upgrade_historical_form_body(&str) -> Result<Option<String>>`. |
| 93–94 | `src/mssql/{parent_configuration_spool,partial_cf}.rs` | C1 → `K(partial){vendor_parent,selection,merge_settings}.rs`; orchestration стадий C2. |
| 118 | `S/moxel/chart_ladder.rs` | C1 → `K(legacy-833)chart_ladder.rs`; убрать зависимости от private helpers `super::*`. |
| 124–127 | `S/tests.rs`, `S/tests/{format_8_3_10,format_8_3_27,format_8_5_1}.rs` | Перенести только fork-assertions → `tests/fork_{format_8_3_10,format_8_3_27,format_8_5_1}.rs`, внутренние проверки — в unit-тесты своих крейтов. |
| 132–133 | `tests/{cf_bootstrap_partial,record_upgrade}.rs` | → `tests/fork_{cf_bootstrap_partial,record_upgrade}.rs`; не заменять upstream expectations. |

**Граница коммитов:** изолированные integration-тесты входят в **C2**, как требует план. C1 включает только автономно исполнимые unit-тесты; новый `tests/fork_architecture_invariants.rs` извлечь из F `src/format_resolver.rs:1485–1524`.

### 3.3. HOOK / WIRING — 15

| № | Исходный файл | Точная точка подключения C2 |
|---|---|---|
| 9 | `Cargo.lock` | Пересоздать под 3 path packages в C1; root dependencies и version bump — C2. Не переносить старый lock. |
| 10 | `Cargo.toml` | `:7–54` members C1; `:65+` root dependencies, `[[test]]`, `version="0.5.1"` C2. `autotests=false`! |
| 37 | `src/cli.rs` | `:474` `CfCommands::Resolve`; `:560–582` export flags; `:723–768` bootstrap flags; `:439–440` convert revision provenance. |
| 38 | `src/commands/cf.rs` | `run:395`, `run_bootstrap:416`, `bootstrap:685`, `export:1450`, `bootstrap_revision:1412` → единый resolver/executor. |
| 45 | `B/form_wire_profile.rs` | Старый файл не копировать. Новый `K(format-schema)form_wire_profile.rs`, export через `lib.rs:41–74`; передача в `K(form-writer)lib.rs:7105` `format_native_form_body`. |
| 55 | `src/conversion.rs` | `convert_xml_to_cf:924`, до `direct_plan:952`, `base_free_patch:979`, выбора revision `:989–996`. |
| 56 | `src/extension/build.rs` | `patch_with_context:81`, `patch_with_context_in:100` → plan-aware entry перед `patch_with_source_origin`; сохранить base/reference CFE и EDT context. Остальные parity-ханки только по fixture. |
| 59 | `src/lib.rs` | `:9,19,50–77` зарегистрировать fork adapters/re-export resolver; не возвращать монолитную реализацию. |
| 60 | `src/main.rs` | `:190–198` сохранить `ArgMatches` provenance; `:232–244` не печатать JSON в stdout при frames, ошибки оставить stderr. |
| 84 | `src/module_blob.rs` | Фасад `:26–27,82,92`; реальный `K(metadata-blob)lib.rs:352,358` `MetadataSourceContext`, `K(form-body)blob.rs:66,125`, `K(form-writer)lib.rs:510,710`. Передавать профиль, не `FormatPlan` вниз. |
| 89 | `src/mssql.rs` | `:104,110` CF adapters; `:6654,6680,6736,6784` deferred parents, parser списка. Не менять обычный SQL stage. |
| 90 | `src/mssql/base_free_cf.rs` | `base_free_patch:70`, `bootstrap_patch:78–107`, `build_patch:110` → plan-aware adapter, объединение deferred bodies через `Entry::Vacant`. |
| 91 | `src/mssql/empty_stage.rs` | `EmptyStageContext::new:122`, `service_rows:754`, `prepare_cf_bootstrap:881`, `prepare_stage:897`, `:914–927,956–984` — полный индекс → выбор объектов → compile → service rows. |
| 115 | `S/mod.rs` | `D/mod.rs:2588,2730,2749,2797,2828,3277,3835,4188` протянуть export context/sink; отдельные parity-ханки только по diff. |
| 130 | `src/mssql_extension_stage.rs` | Фасад `:14–22`; реальные политики `K(mssql-extensions)mssql_extension_stage.rs:24–36,436,536–539,940–957`. P3 — только standalone readable formats. |

### 3.4. DIFF-GATE — 72

Каждая строка — **только при воспроизводимом semantic/byte diff чистого upstream**. Указана точка владельца поведения, не разрешение переносить модуль целиком.

| № | Исходные файлы | Целевые пути |
|---|---|---|
| 16–17 | `crates/ibcmd-schema/src/{lib,metadata_record_upgrades}.rs` | Те же пути; исторические records, `history_owner_upgrade:31`, `ConfigurationRecordLayout:121`. |
| 20–21 | `crates/ibcmd-xml/src/{dcs,dcs_schema}.rs` | Те же пути + `K(core){dcs,dcs_schema}.rs` для общей модели. |
| 22–23 | `crates/ibcmd-xml/src/metadata/{external_data_source,mod}.rs` | Те же пути; graph admission `external_data_source.rs:246,315`. |
| 39 | `B/command_interface.rs` | `K(compiler-families)compiler/bodies/command_interface.rs` + `K(format-schema)command_interface.rs`. |
| 40–42 | `B/{dynamic_list,form_chart,form_flowchart_value}.rs` | `K(form-writer){dynamic_list,form_chart}.rs`; embedded item encoder у `form_chart.rs:127–177`. |
| 43–44 | `B/{form_native,form_planner}.rs` | `K(form-native)lib.rs`, `K(form-writer){lib,form_planner}.rs`. Space уже `form-native/lib.rs:6653`; TableFooterTextColor уже `form-writer/lib.rs:19408`. |
| 46 | `B/interface_assets.rs` | `K(compiler-families)compiler/bodies/interface_assets.rs`. |
| 48–49 | `B/{mxl,mxl_native}.rs` | `K(compiler-families)compiler/bodies/mxl.rs:88,124`; `K(compiler)compiler/bodies/{mxl,mxl_native}.rs`; первый `mxl.rs:6` — re-export. |
| 50–51 | `B/{rights,role_rights_writer}.rs` | `K(compiler-families)compiler/bodies/rights.rs`, `K(metadata-blob)role_rights_writer.rs`. |
| 52 | `src/compiler/families/assets.rs` | `K(compiler-families)compiler/families/assets.rs`. |
| 53 | `src/compiler/families/business_object.rs` | `K(format-schema){business_process,task}.rs`, `K(ir){brace_codec,db_object_codec}.rs`, `M/objects.rs:75`. |
| 57 | `src/form_schema.rs` | `K(form-schema)lib.rs:299`, `K(format-schema){form,builtin_types}.rs`. |
| 61–63 | `src/metadata_model/{attribute_export,bodies_flowchart,bodies_predefined}.rs` | Одноимённые `M/*`; для flowchart также `M/bodies_flowchart/{picture,route,stored}.rs`. |
| 64 | `src/metadata_model/brace.rs` | `M/brace.rs:3` — re-export; реальный parser `K(restructure)brace.rs:180–210`. Проверить bounded nesting. |
| 65–69 | `src/metadata_model/{common,common_export,export,export_names,export_values}.rs` | Одноимённые `M/*`. |
| 70–71 | `src/metadata_model/{external_data_source,external_data_source_table_writer}.rs` | `M/external_data_source.rs`, `M/external_data_source_children_compile.rs:186`, `M/mod.rs:1012–1032`; не создавать второй Table compiler. |
| 72–74 | `src/metadata_model/{forms_export,mod,objects}.rs` | Одноимённые `M/*`. |
| 75 | `src/metadata_model/objects_export.rs` | `M/{export,objects_parts}.rs`, `K(ir){db_object_codec,brace_codec}.rs`, `K(format-schema){task,business_process}.rs`; старого файла нет. |
| 76–81 | `src/metadata_model/{objects_parts,registers_export,root,root_export,simple_export,slot_evidence_tests}.rs` | Одноимённые `M/*`; тестовые assertions изолировать. |
| 82 | `src/metadata_model/standard_pictures.rs` | `K(format-schema)pictures.rs`; `AppearanceCheckIcon` уже `:171`, сверять оставшиеся UUID поштучно. |
| 83 | `src/metadata_model/types.rs` | `M/types.rs` + `K(1c-vocab)types.rs`. |
| 88 | `src/module_blob/interface_assets.rs` | `K(metadata-blob)interface_assets.rs`. |
| 92 | `src/mssql/offline_compile.rs` | Тот же путь `compile_source_rows_offline_with_base:47`, adopted handling `:102–199`. |
| 95 | `src/mssql_config_apply/dynamic_metadata.rs` | `K(config-apply)mssql_config_apply/dynamic_metadata.rs`. |
| 96,99 | `S/{additional_indexes,configuration_properties_evidence}.rs` | `K(dump-readers){additional_indexes,configuration_properties_evidence}.rs`. |
| 97–98,100 | `S/{command_interface,config_dump_info,dcs}.rs` | Одноимённые `D/*`; `config_dump_info.rs:506` versions parsing. |
| 101–105 | `S/extension/{form,metamodel_properties,mod,project,properties}.rs` | `D/extension/{form,mod,project,properties}.rs`, `K(format-schema)extension_properties.rs:448,503,508,601,606`. |
| 106 | `S/external_data_source_tests.rs` | `D/external_data_source_tests.rs` — сверка; новые assertions → fork tests. |
| 107 | `S/form/layout_8_5_1.rs` | `K(form-body)layout_8_5_1.rs`. |
| 108–109 | `S/form/{xml_2_21_order,xml_2_21_writer}.rs` | `K(form-writer)form/{xml_2_21_order,xml_2_21_writer}.rs`. |
| 110–112 | `S/{form_body,form_extension,form_flowchart_value}.rs` | `K(form-body){form_body,form_extension}.rs`, `D/{form_body_entry,form_extension}.rs`; `D/form_body.rs:5` переэкспорт, не основной parser. |
| 113–114,116 | `S/{forms,metadata,model_export}.rs` | Одноимённые `D/*`. |
| 117,119 | `S/{moxel,mxl_ir}.rs` | `K(moxel){lib,mxl_ir}.rs`, также `chart_v85.rs`, `root_helpers/mod.rs`. |
| 121–123,129 | `S/{refs,role_rights,source_assets,upgrade}.rs` | Одноимённые `D/*`; права также `K(format-schema)role_rights.rs`, `K(1c-vocab)role_rights.rs`. |

**Проверка спорных аналогов:** `M/bodies_flowchart.rs:1–31` обслуживает BusinessProcess `.7` и GraphicalSchema `.0`, а не embedded form value. `K(form-body)form_body.rs:39834–39839` принимает только `{5,…,0,0}`; writer `form_chart.rs:127–177` не реализует форковые decoration/connection items. Обе копии №42/112 — **DIFF-GATE**, не DROP.

## 4. DAG и автономная сборка C1

| Крейт | Прямые workspace-зависимости |
|---|---|
| `format-schema` | **∅** (листовой) |
| `1c-text` | **∅** |
| `core` | **∅** |
| `v8` | core |
| `cf` | core, v8 |
| `platform-spec` | core, mssql-live, platform (НЕ листовой!) |
| `form-body` | 1c-text, 1c-vocab, core, form-native, form-schema, format-schema, moxel, schema, xml |
| `moxel` | 1c-text, 1c-vocab, schema |
| `metadata-model` | 1c-text, 1c-vocab, compiler-families, core, form-native, format-schema, ir, metadata-blob, module-blob, parallel, platform, restructure, schema, xml |
| `dump` | все 30+ крейтов |

**Рекомендуемый C1 DAG:**
1. `ibcmd-format-resolver → format-schema, core` (+ `anyhow,serde,serde_json,uuid`). Техническое чтение/SHA-1/XML/PlatformSpec → C2 root adapter.
2. `ibcmd-legacy-833 → 1c-text, format-schema` (+ `anyhow`). Chart ladder отделить от 12 private helpers `moxel`.
3. `ibcmd-partial → core, metadata-blob` (+ `quick-xml,anyhow,uuid,sha2,flate2`). Orchestration `empty_stage` → C2.
4. В C1 — автономные функции; в C2 — traits в нижнем слое и local adapter/newtype.
5. `Cargo.toml:7` имеет `autotests=false` → для `tests/fork_*.rs` в C2 нужен явный `[[test]]` (`tests/fork_integration.rs`).

## 5. Ключевые контракты Phase 1 и Streaming/Partial

- `FormatResolver` обязателен в `cf.rs` (`run_bootstrap`, `bootstrap`, `export` до `--update`), `translate.rs:623–642` и `conversion.rs:924–1073`.
- Передавать `PlatformSpec::writes_default_button_importance()` явно в контекст экспорта (не читать глобал `note_export_platform`).
- `StorageProfile::V79` (`SLOTS_V79[81]`, `v79_tail()`). Блокер: `M/root.rs:192–203` `version_storage_format` пока не знает `80504` — не угадывать до нативного oracle 8.5.4.
- `K(mssql-extensions)mssql_extension_stage.rs:34` уже допускает `80317,80318,80319,80322` — не хватает только `1,80316`.
- `tests/cf_platform_8_5.rs:573–622` требует `ordinary bootstrap --platform 8.5.4` без `--revision` → `Format15` (capability `NativeConfiguration854`, не по `XmlDialect`).
- `publish_bootstrap_with_streams<T>` уже generic → `T = DeferredBody::{Template, VendorParent}`, callback делает **ровно один внутренний DEFLATE** (**0 изменений `ibcmd-cf`/`ibcmd-v8`**).
- `--stream-stdout`: `D/mod.rs:3835` сейчас использует `OutputWriter::inline()` → подставить `from_env_to_sink`; для CFE (`D/extension/mod.rs`) финализировать projection до `accept`.
- `CfManifestV1`/`CfeManifestV2` используют `deny_unknown_fields` и не содержат container revision — добавить optional поле с `serde(default, skip_serializing_if)`.
