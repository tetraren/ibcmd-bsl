# Changelog

Изменения относительно базового `Untru/ibcmd-rs` (`v0.4.1`), с синхронизацией истории поверх `upstream/master` (`dff2d484` / `1a17c6fce`).

## [0.5.2] - 2026-12-21
- **Переименование проекта и бинарника в `ibcmd-bsl` (`ibcmd-bsl.exe`, репозиторий `tetraren/ibcmd-bsl`):**
  - Обновлён `Cargo.toml` (`package.name = "ibcmd-bsl"`, `[[bin]] name = "ibcmd-bsl"` при сохранении имени библиотечного крейта `[lib] name = "ibcmd_rs"` для минимальной дельты с upstream).
  - Обновлено имя CLI (`#[command(name = "ibcmd-bsl")]`), интеграционные тесты (`CARGO_BIN_EXE_ibcmd-bsl`), CI/Release workflow (`dist/ibcmd-bsl.exe` + `ibcmd-bsl.exe.sha256` и прогон `cargo test -p ibcmd-filedb`), вспомогательные скрипты и документация.

## [0.5.1] - 2026-12-21
Синхронизация ветки с `upstream/master` (`0 commits behind upstream`) и выборочный перенос проверенных автономных компонентов, исправлений и оптимизаций при полном сохранении `FormatResolver v2` и 100% доказанного парсера CF/CFE (`8.3.10` / `8.3.27` / `8.5.1`). Полный реестр решений аудита зафиксирован в `docs/rebase/dff2d484/REBASE.md` и `docs/architecture/upstream-backports.md`.

### Новые возможности
- **1CD 8.3.8 (`crates/ibcmd-filedb` + read-only CLI):** перенесён автономный крейт чтения файловых баз `1Cv8.1CD` (83/83 upstream unit + integration тестов) и добавлена read-only команда `ibcmd-rs filedb inspect|verify <path>` (`src/commands/filedb.rs`, `tests/fork_filedb_cli.rs`).

### Оптимизации памяти и надёжность потокового экспорта
- **`cf export --stream-stdout`:** исправлено подавление ошибки `sink.flush()` в `src/commands/cf.rs`; добавлены unit-тест `frame_sink_writes_binary_frame_and_propagates_flush_errors` и интеграционный `tests/fork_stream_stdout.rs` (побайтовое равенство с диском и fail-closed на broken pipe).
- **`cf bootstrap` RAM:** добавлены ранний `drop(tree)` перед публикацией (`src/commands/cf.rs`), consuming `EmptyStage::into_rows` без клонирования блобов (`empty_stage.rs`, `base_free_cf.rs`, `partial_cf.rs`), borrowed Format15 запись через `write_format15_stream` без полной копии packed image и построчная reopen-валидация через `open_packed_reader` без материализации второго `StorageImage` (`crates/ibcmd-cf/src/{archive,bootstrap}.rs`).
- **A/B аудит `DescriptorCache` (`#1360/#1363/#1369/#1375`):** экспериментально проверен и отклонён по RAM-гейту (выигрыш 3–5% времени ценой +10–28% / +0.6–1.1 GiB peak Private Commit).

### Исправления `apply_check`, `mssql_config_apply` и `restructure` (с upstream unit-тестами)
- `apply_check`: классификация локализованных представлений (`ExtendedPresentation`, `Format`, `EditFormat`, `ToolTip`, `RecordPresentation`, `ExtendedRecordPresentation`, `Caption`, `ShortCaption`) и `StandardTabularSections` как неструктурных (`#1175/#1340`, +3 upstream-теста и 6 XML-фикстур), а также тест защиты от неизвестной ревизии каталога `999`.
- `mssql_config_apply`: защита от перезаписи неизменённых синонимов Registry при структурной правке без dynamic overlay (`synonyms.rs`, +1 upstream-тест).
- `restructure`: завершение полной финальной 64-символьной Base64-строки в `XdtoModel::render` (`xdto_types.rs`, +1 upstream-тест) и fail-closed валидация `CommonAttribute` (checked framing, запрет дубликатов owner UUID, закрытые коды `0|1` для `DataSeparation`/`AutoUse`/`SeparatedDataUse`, +4 upstream-теста `declared_separation_tests`).

## [0.5.0] - 2026-12-21
Масштабный рефакторинг маршрутизации форматов хранения 1С (`FormatResolver v2`) и полная сверка алгоритмов разборки/сборки `.cf` и `.cfe` со штатным `ibcmd` (8.3.27.2490 и 8.5.1.1343).

### Архитектура и маршрутизация форматов (`FormatResolver v2`)
- Внедрён единый декларативный маршрутизатор форматов (`src/format_resolver.rs`, `docs/architecture/format-router-v2.md`, `FormWireProfile`) для `.cf` и `.cfe` с полным разделением ревизии контейнера (`V66` / `V67` / `V68` / `V76`), режима совместимости и целевого диалекта XML (`2.20` / `2.21`).
- Поддержан формат манифеста расширений `CfeManifestV2` (`schema_version: 2`, `kind: "extension"`) при сохранении побайтной совместимости `CfManifestV1`; добавлена маршрутизация `cf resolve` / `cf export` / `cf bootstrap` для расширений без `--platform` и явный маршрут `V76ExtensionToXml2_20`.
- Введён архитектурный инвариант (unit-тест `architecture_invariants_forbid_version_mixing_flags_and_build_identity`), запрещающий смешивание версионных флагов и эвристик номеров сборок за пределами `format_resolver`.

### Формы, метаданные и СКД (`.cf`, платформы 8.3.10 — 8.5.1)
- Вынесена грамматическая лестница исторических ревизий управляемых форм (`src/module_blob/form_revision_ladder.rs`: `Table 50`, `TextDoc 3`, `InputField 26`, `UsualGroup 12` для 8.3.10) и исправлены схемы ревизий форм, `CommandSet`, `AdditionSource`, `RegisterRecordSet`, `DataCompositionSchema`, `Role.Rights`, `ConfigDumpInfo` и бинарных активов (PNG envelope-3).
- Устранены все расхождения на полном боевом корпусе **БИТ.Строительство (8.3.27)** — достигнуто **117 147 / 117 147 (100% побайтно exact, `0 diff`, `0 missing`, `ConfigDumpInfo=exact`)**:
  - восстановление единственного orphan `ReqMapFieldId` на прямую `TabularSection` в `<UseAlways>` автоматического `DynamicList`;
  - `<RowFilter xsi:nil="true"/>` для таблиц wrapper `55` с пустым counted bag, привязанных к прямой `TabularSection` владельца;
  - вывод отсутствующих ID проекций ручного запроса (`ManualQuery`) строго как последнего fallback для `DataPath` кнопок `Items.<Table>.CurrentData.<Field>` с сохранением явных `КАК`-алиасов;
  - нормализация маркера `Auto -> Rect` для точечного `rev 74 Donut` (`0 series`, `isPointsDesign=true`, `1 point`).
- Подтверждено побайтное совпадение **Enterprise20 (8.5.1)**: **116 302 / 116 302 (100% exact, `0 diff`, `0 errors`)** и **ERP_UH (8.3.27)**: **131 762** файлов (`0 failed`, `0 mxl.decoder.drawing`).

### Табличные документы и диаграммы (`MOXCEL`)
- Вынесена структурированная лестница ревизий диаграмм (`src/mssql_dump/moxel/chart_ladder.rs`) с fail-closed диагностикой `mxl.decoder.drawing`.
- Поддержаны разреженные привязки `dataSource` и позиционная `printArea` для диаграмм `Chart 73/74`, а также исторические ревизии `Chart 71 / 64 / 61 / 53 / 54-short` и `Gantt 17` (10/10 эталонов штатного `ibcmd 8.3.27` побайтно exact).
- Реализован двусторонний экспорт и импорт расширений табличных документов `<baseSheet>` + `<extensionMethod>Merge</extensionMethod>` (`moxel.rs`, `mxl_native.rs`, строгий валидатор `mxl.rs`), а также компиляция встроенных однострочных `ru/ru` `mxl:SpreadsheetDocument` в формах.

### Расширения конфигураций (`.cfe`)
- Открыто чтение исторических форматов контейнеров `configinfo` (`1`, `80316`, `80317`, `80318`, `80319`, `80322`) без ослабления SQL staging write-gate; поддержаны веб-цвета стилей `41`/`75`.
- Реализована полная поддержка расширений 8.3.10–8.5.1: расширенный хвост `root 59` с сервисными записями `{-2,-3,-4}` и bag kind `10`, финализация adopted `root 50`, `Action`/`Event` `callType` (`Before`/`After`/`Override`/`ChangeAndValidate`) на экспорте и в `offline_compile`, `RowPictureDataPath=10000000`, физические пути пустых таблиц, 14 встроенных DCS-типов до `TypeId`, подавление нерасширенных файлов, `<Column><Type><v8:TypeId>`, `#attribute-id` в `<BaseForm>`, неконтролируемые дефолты adopted-объектов (`CommandGroup`, `Form`, `InformationRegister`, `Catalog`, `Document`, `ChartOfCharacteristicTypes`, `ChartOfAccounts`, `Task`).
- Все **10 из 10** боевых `.cfe` (8.3.10, 8.3.17, 8.3.21, 8.3.24, 8.5.1 — **4 943 / 4 943 файлов**) выгружаются побайтно **100% exact** против штатного `ibcmd`, а все 9 расширений с write-gate проходят `cf bootstrap --base-free` и независимую обратную выгрузку штатным `ibcmd` без единого расхождения.

### Тесты
- Добавлены структурированные регрессионные наборы `format_8_3_10`, `format_8_3_27`, `format_8_5_1`, `chart_ladder`, тесты правил БИТ.Строительство, MOXCEL `<baseSheet>`/`SingleRuHeader` и `Action callType`.
- Полный прогон: **4 231 / 4 231** unit-тестов (`cargo test --lib`) и **50 / 50** интеграционных тестов CFE и `--partial` — зелёные.

## [0.4.7] - 2026-12-17
- Промежуточная точка сохранения V75 (архивирована в `archive/0.4.8-pre-reboot`, заменена чистой архитектурой `0.5.0`).

## [0.4.6] - 2026-12-07
- Расширена поддержка заимствованных объектов в расширениях `.cfe`: все универсальные блоки (`ManagerModule`, `ObjectModule`, `RecordSetModule`, `ValueManagerModule`, `CommandModule`, `Module`, `Predefined`, `Flowchart`, `Template`, `Help`, `Style`, `WsDefinitions`, `Package`, `Schedule`, `SettingsStorage.ManagerModule`) сопоставлены с полным перечнем видов метаданных 1С (`properties.rs`, `BLOCK_STATE_ORDER` в `project.rs`).
- Добавлен обобщённый каталог из 289 свойств метамодели 1С (`metamodel_properties.rs`, извлечён из EDT-метамодели `metamodel.jsonl`) как двусторонний fallback в `meaning` и `guid_for` для всех видов кроме `Configuration` (включая `Catalog.DefaultObjectForm`, `InformationRegister.DefaultRecordForm`, `CommandGroup.Category` и все остальные контролируемые свойства).

## [0.4.5] - 2026-12-07
- Добавлено общее аддитивное дозаполнение legacy-индексов (`object_refs`, `metadata_object_refs`, `form_object_refs`, `type_index`, `dcs_type_index`, пересборка `moxel_generated_types`/`form_object_ref_index`) из версионно-независимого `ModelExport::names()` (`backfill_legacy_indexes_from_model`), закрывающее все старые `object_code` и обёртки дочерних элементов для СКД, схем бизнес-процессов (`Flowchart.xml`), форм и макетов без влияния на новые форматы.
- Определение `Task.*.AddressingAttribute.*` в `standalone_child_reference` переведено на UUID коллекции `e97c0570-251c-4566-b0f1-10686820f143` (независимо от версии обёртки `{3,{27,…}}` vs `{4,{27,…}}`), а в `RAW_GENERATED_TYPE_SCHEMAS` добавлен `Task` `object_code = 31` для `--legacy-export` и `.cfe`.
- В декодировании и компиляции `Configuration.xml` (`refs.rs`, `configuration_properties_evidence.rs` и `metadata_model/root`) поддержаны поле `19` (`ObjectAutonumerationMode`: `0` <-> `AutoFree`, `1` <-> `NotAutoFree`), fail-closed валидация поля `21` (`DefaultRunMode`: `0`/`1`) и `<DefaultConstantsForm>` из второго UUID секции `9fcd25a0-…` (`CommonForm.*`).

## [0.4.4] - 2026-12-06
- Добавлен режим `--partial` для `ibcmd-rs cf bootstrap` (`--files`, `--list-file`, `--merge-settings`) для быстрой сборки дельта-контейнеров `.cf` и `.cfe` (Format15) с резолвом всех межобъектных UUID-ссылок по полному дереву XML без компиляции нетронутых объектов.
- Реализован точный скоупинг дочерних форм и макетов внутри затронутых объектов (нетронутые соседние формы/макеты исключаются из дельта-контейнера) и компиляция лёгких корневых модулей/интерфейсов с пропуском `Ext/ParentConfigurations` — патч безопасен даже при объединении без `MergeSettings.xml`.
- Добавлена генерация нативного `MergeSettings.xml` (`AllowMainConfigurationObjectDeletion=false`, `<Version>`/`<Vendor>`, `Configuration/Properties=DoNotMerge`, `DoNotMerge` для технически включённого `DefaultLanguage`, `Form=DoNotMerge` + `FormModule=GetFromSecondConfiguration` при правке только модуля формы).
- Добавлены юнит- и интеграционные тесты (`mssql::partial_cf`, `tests/cf_bootstrap_partial.rs`) и включены в CI-пайплайн `.github/workflows/ci-release.yml`.

## [0.4.3] - 2026-12-05
- Поддержан экспорт staged V68-корня `Configuration.xml` с разными полями совместимости (`compat_43 > compat_26`, например `80324`/`80327`) под платформой 8.5.1 (XML 2.21).
- Добавлен `<TitleFont>` в порядок дочерних элементов 2.21 для `<PictureField>`.
- Поддержано сохранение висячих ссылок `0:<uuid>` для `v8ui:Picture` в настройках СКД и терминальных макетах областей (`ibcmd-xml`) без ложного отказа как отсутствующего `StyleItem`.
- Поддержан парсинг и обратная упаковка доп. индексов (`AdditionalIndexes.xml`) с незаданной таблицей (`{0}` <-> `<Table/>`).
- Исправлены тестовые импорты/инициализаторы в `external_data_source.rs` и `source_assets.rs` для `cargo test --lib`.

## [0.4.2] - 2026-12-04
- Потоковый экспорт `--stream-stdout` (параллельное декодирование `rayon`, бинарные фреймы `(путь, байты)` и JSON-отчет в `stdout`).
- Поддержка старых форматов CF (< 8.3.27, включая 8.3.10 и `container revision 2`), legacy-ревизий `Configuration.xml`, форм (`Form Attributes`), `MOXCEL`, `Role.Rights`, `CommandInterface`, `ExternalDataSource`, `StyleItem`, `Predefined`, `Interface.bin`.
- Исправления для распаковки полной 1С:ERP и расширений `.cfe`, классификация поврежденных deflate-потоков.
- Обновлены `README.md` и `AUTHORS.md`.
