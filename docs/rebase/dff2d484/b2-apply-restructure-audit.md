# Ready-to-Do B2.2 — выборочный перенос apply / restructure

## 1. Вывод

Рекомендую **5 автономных пакетов**, первые четыре — в 0.5.1, пятый — после отдельного regression gate. Не требуется переносить новые workspace-крейты, `portable`, `first`, `bootstrap`, IR или изменять `src/restructure/s1.rs`.

Проверено относительно `HEAD=ebe548e69`. После B1.2 базовая статическая численность тестов уже **202 + 187 + 138 = 527**, а не 524. `rules.rs` и `trees_tests.rs` синхронизированы.

Обозначения путей upstream `dff2d484`:
- `A/` = `crates/ibcmd-apply-check/src/apply_check/`
- `C/` = `crates/ibcmd-config-apply/src/mssql_config_apply/`
- `R/` = `crates/ibcmd-restructure-engine/src/restructure/`
- `E/` = `crates/ibcmd-restructure-engine/src/`

Все целевые пути — относительно корня нашего `ibcmd-rs`.

---

## 2. Очередь реализации

### B2.2.1 — TAKE: исправление последней строки Base64 XDTO

**Цена:** одна строка production-кода, два upstream-теста. Риск минимальный.

- Источник: `R/caches/xdto_types.rs:424–429`, `R/xdto.rs:72–74`.
- Цель: `src/restructure/caches/xdto_types.rs:94–115`, метод `XdtoModel::render`.
- Сейчас `:104` вставляет `\r\r\n` только между строками. Платформа завершает разделителем также последнюю полную строку в 64 символа.
- Заменить условие на `if lines.peek().is_some() || line.len() == LINE`.
- В `src/restructure/xdto.rs:68–82` правильная реализация уже существует. Можно вынести общий helper `render_xml_row(xml: &[u8], bom: bool)`, но для минимальной дельты достаточно исправления условия.
- **Не брать:** `ibcmd-1c-text`, initial enumeration builders, `LineNumberLength`, изменения API tabular sections.

Upstream-тесты:
- `R/caches/tests_unit.rs:315` → `src/restructure/caches/tests_unit.rs:311` — `xdto_cache_terminates_a_full_final_base64_line`.
- `R/caches/xdto_types.rs:112` — `exact_native_base64_full_line_has_terminal_break`.

Гейт:
```powershell
cargo test -p ibcmd-rs --lib xdto
```

### B2.2.2 — TAKE: защита apply_check от неизвестных ревизий

**Цена:** один regression test, без замены рабочего decoder.

- Источник: `A/record_format_tests.rs:289–311`.
- Цель: `src/apply_check/record_format_tests.rs` перед `:290`.
- Перенести `an_unknown_catalog_revision_is_not_accepted_by_a_fallback_mode`.
- Использовать существующие `twin()` и `Decoder::for_comparison`; заменить `{57,` на `{999,`, проверить отказ `decode`, `decode_stored`, `decode_staged`.
- **Адаптация обязательна:** upstream проверяет текст `unsupported owner revision 999`; наш decoder `src/metadata_model/objects_export.rs:847–849` сообщает `record version 999, the compatibility mode stores ...`. Проверять отказ с указанием ревизии 999, а не upstream-specific wording.
- **Не брать:** изменение U-теста `a_stored_row_in_the_newer_format_is_read_like_a_staged_one`: оно рассчитано на ClassSchema. Наш `src/apply_check/plan.rs:433–465` сохраняет явный fallback между compatibility modes.

Гейт:
```powershell
cargo test -p ibcmd-rs --lib apply_check::
```

### B2.2.3 — TAKE: корректное обновление синонимов Registry

**Цена:** три файла, около 35 строк production-дельты. Риск низкий/средний.

| Источник U | Цель |
|---|---|
| `C/synonyms.rs:92–155` | `src/mssql_config_apply/synonyms.rs:91–141` |
| `C/synonyms_tests.rs:417,445,451–471` | `src/mssql_config_apply/synonyms_tests.rs` |
| `C/mod.rs:1679–1685` | `src/mssql_config_apply/mod.rs:1471–1472` |

Изменения:
1. Расширить `read_changes(client: &dyn SqlClient, database: &str, names: &[String], has_dynamic_overlay: bool) -> Result<Vec<SynonymChange>>`.
2. Вынести чтение multipart descriptors в `read_headers(client, db, table, names) -> Result<BTreeMap<String, Pairs>>`; сохранить chunks по 400 и `ORDER BY FileName, PartNo`.
3. Без overlay сравнивать `ConfigSave` с `Config`, оставлять только изменившиеся существующие UUID. Структурная правка не должна перезаписывать неизменённые синонимы Registry.
4. При overlay сохранить прежнюю семантику сравнения staged с опубликованным Registry.
5. Вызов передаёт `!history.generations.is_empty()` — `history` уже доступна в нашем `mod.rs:1200–1203,1269–1276`.

Upstream-тесты:
- Новый `a_structural_edit_leaves_unmodified_descriptor_synonyms_in_the_registry`.
- Обновить вызовы с `true` в `a_stage_equal_to_the_physical_base_reverts_the_effective_alias_synonym`, `an_unchanged_stage_keeps_the_registry_and_its_version_untouched`.

**Не брать** остальные изменения `C/mod.rs`, `dynamic.rs`, новую SQL-инфраструктуру.

Гейт:
```powershell
cargo test -p ibcmd-rs --lib mssql_config_apply::
```

### B2.2.4 — TAKE: fail-closed validation CommonAttribute

**Цена:** один production-файл + четыре синтетических теста. Риск средний: более строгий admission.

- Источник: `R/common.rs:95–175,199–206,240–261,282–381`; определения формата — `crates/ibcmd-schema/src/common_attribute.rs:26–36,69–145`.
- Цель: `src/restructure/common.rs:56–150,171–179`.
- Сохранить существующий `CommonAttribute`, `ContentUse`, `type_entries(pattern)`.
- Проверять `content={3,count,...}`: `2 + 2*count == len` через checked arithmetic; отдельный mode record `{2,use,condition_uuid}`.
- Запретить дубликаты owner UUID до вставки в `BTreeMap`; проверить canonical UUID, соответствие descriptor UUID объявленному владельцу.
- Поля `[5] DataSeparation`, `[6] AutoUse`, `[12] SeparatedDataUse` принимать только `0|1`; сейчас любое значение кроме 0 ошибочно трактуется как false.
- **Не брать:** `pattern` в публичный DTO, `parse_descriptor`, `descriptors_from_rows`, `with_reference_tables`, `entry::pattern_types`, initial allocator и новый schema-крейт.

Перенести `declared_separation_tests`:
- `declared_separation_enum_is_closed`
- `declared_separation_mode_is_closed`
- `declared_auto_use_is_closed`
- `declared_content_count_cannot_hide_duplicate_entries`

Гейт:
```powershell
cargo test -p ibcmd-rs --lib restructure::
```
Обязательно проверить существующий `tests_entry.rs:61` — `CommonAttributes::from_rows` читает реальные descriptor fixtures.

### B2.2.5 — PARTIAL: первый реквизит Catalog/Document при отсутствии класса в Registry

**Цена:** три файла, порядка 180–220 строк production + семь тестов. Риск средний/повышенный. Отдельный коммит.

| Источник U | Цель |
|---|---|
| `R/registry.rs:37–108,251–376` | `src/restructure/registry.rs:37–92` + tests |
| `E/si.rs:33–35,54–55,204–218,238–268,313–316` | `src/mssql_config_apply/si.rs:48–58,188–295` |
| `E/si/classes.rs:1–105,119–251` | новый `src/mssql_config_apply/si/classes.rs` |

- Сейчас `registry.rs:41–49` отказывает, если класс первого реквизита отсутствует.
- Добавить `SiMain.class_span`, `kind_spans`, checked counts в parser; `append_classes` → существующий `insert_records` → `canonical_classes` только при расширении списка.
- Переиндексация строго по первому использованию, перепроверка результата; UUID, parent, имена, синонимы и хвосты записей неизменны.
- Адаптировать `crate::si` → `crate::mssql_config_apply::si`; `ibcmd_restructure::brace` → `crate::metadata_model::brace`.
- **Не брать:** `transition_single_owned_leaf`, `classes_after_leaf_removal`, `validate_cache_versions`, `renew_cache_versions`, `CACHE_ORDER`. Это отдельные маршруты публикации/удаления.

Upstream-тесты Registry:
- `the_first_attribute_class_remaps_later_families_without_changing_records`
- `the_first_document_attribute_is_registered_without_changing_existing_classes`
- `a_new_class_does_not_guess_its_order_relative_to_other_child_groups`

Upstream-тесты SI:
- `a_remap_across_decimal_widths_preserves_every_record_tail`
- `known_classes_leave_the_complete_source_spelling_untouched`
- `invalid_or_unproved_class_bindings_refuse_before_reindexing`
- `oversized_declared_counts_refuse_without_panicking`

Гейт:
```powershell
cargo test -p ibcmd-rs --lib mssql_config_apply::
cargo test -p ibcmd-rs --lib restructure::
```

## 3. Что оставить за скобками 0.5.1

| Кандидат scout | Проверенный диагноз / решение |
|---|---|
| `A/{check,model,descriptor,trees,dbtree,plan}.rs` | `NoteEvidence` нужен для `existing_catalog::admit`; `validate_copy_body` по умолчанию no-op, реализация U `config-apply/src/portable/check.rs:479`. **SKIP** без потребителя. |
| `A/sql.rs:367` | `staged_row_count` автономен, но нового потребителя в F нет. **SKIP**. |
| `C/existing_catalog.rs` | 344 строки; сам не импортирует first/portable, но вызывается из `C/mod.rs:1109–1114,1507–1521,1561–1564,1925` вместе с их inventory/preimage guards и `Platform85_1529`. **SKIP**. |
| `C/removals.rs` | Не прямой first dependency, но `isolated_parent_marker:206–305` требует guarded blob reads, `configuration_service`, отдельного dispatch `mod.rs:1200–1219`; subsystem removal требует согласованных правок `analyze:652+` → `plan_search_info:1266+`. **SKIP** без отдельного deletion gate. |
| `C/objects.rs` | Не прямой first dependency. Новый `DerivedCacheDelta`, синхронное обновление HelpProps, FO, Subsystem, Synonyms, TypeIndex, siVersions; зависимости `service_cache`, `owned_groups`, `root_collection_groups`. **SKIP**. |
| `C/dynamic.rs`, `dynamic_metadata.rs` | Не прямой first dependency. Новые dynamic-generation preconditions, `ibcmd_dynamic_generation`, compiler template/body validation, ownership и protocol SQL. **SKIP** целиком. |
| `R/caches/xdto_types.rs` | Кроме B2.2.1 содержит initial objects/enumerations, schema layouts, service_cache, новые reference types. **SKIP** остальное. |
| `R/caches/{synonyms,help_props,owner_map,registry,plan,members,type_sets}.rs` | Initial builders и расширенная модель descriptor/cache layouts. Не все прямо импортируют bootstrap, но автономного дешёвого набора изменений не образуют. **SKIP**. |
| `R/plan.rs` | `isolated_catalog_section:1039`, adoption exception `:1205–1213` требуют `local_version`, adoption image, rowversion guard и нового execution contract. Сохранить строгий отказ F `plan.rs:1117`. |
| `R/entry.rs` | Полезные cycle detection и typed composite references, но меняют физический layout SQL и согласование XDTO. **Отдельный проект**, не B2.2. |
| `ibcmd-restructure/src/names.rs` | `parse_strict` требует нового brace parser, allocation ledger используется новым exact allocator. Не менять общий F `metadata_model/brace.rs` ради неиспользуемого API. |
| `first/enum_order/recovery.rs` | Прямая зависимость от новой публикации. **SKIP**. |

## 4. Итоговый gate

```powershell
cargo test -p ibcmd-rs --lib
cargo test --workspace
```

Пакеты 1–4: **+8 upstream regression tests**; с пакетом 5 — **+15**, ожидаемая статическая численность трёх модулей 542. Не заменять существующие assertions ради зелёных тестов.

**Рекомендация:** реализовать B2.2.1–4 сейчас. B2.2.5 — только отдельным коммитом после успешной проверки существующих S1/Registry fixtures. `src/restructure/s1.rs`, CF/CFE и FormatResolver не трогать.
