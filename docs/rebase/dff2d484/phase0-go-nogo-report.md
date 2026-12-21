# Ready-to-Do — Phase 0 (Stage 2): стратегическое Go/No-Go решение по `ibcmd-rs 0.5.1`

> Подготовлено `@analyst` по результатам живого дифференциального прогона `upstream/master` (`dff2d484`) vs `0.5.0` (`953a636c`) и нативных эталонов (`ledger-{small,cfe,large}.json` + `logs/*`).

## 1. Вывод

**Рекомендация `@analyst`: Путь B для релиза `0.5.1` — сохранить `953a636c` как основную кодовую базу и выборочно перенести оптимизации/автономные модули upstream.** Полную реконструкцию поверх `dff2d484` (Путь A) отложить до появления подтверждённой потребности в новой инфраструктуре (`config apply` / `EDT` / `PG` / `1CD`).

Причины:
- `upstream/master` (`dff2d484`) **не является функциональным надмножеством** нашего CF/CFE-кодека — обнаружены системные расхождения даже на `8.5.1` (`Enterprise20`, `TestBSL`, `TestBSLext`).
- На рабочем сценарии `cf export` преимущество upstream по скорости и пиковой RAM **не подтверждено** (наш `0.5.0` быстрее на 8–60% и легче по Private Commit на всех 3 больших сопоставимых CF).
- За ~6 700 расхождениями стоят **~20–35 семейств причин**, но их закрытие поверх `dff2d484` потребует правок в **30–45 (export) / 45–60 (roundtrip)** из 72 DIFF-GATE направлений across 10+ крейтов с конфликтами вокруг `ClassSchema` / `ibcmd-ir`.

## 2. Корневые причины главных провалов `dff2d484`

### Потеря `Configuration.xml` (3 разных дефекта `root_export.rs`)
- **ERP_UH:** V67, split compatibility `[26]=80324`, `[43]=80314` (`root_export.rs:984–991` отвергает split V67).
- **БИТ.Строительство:** V68, `[35]=9a0b6816-7cfe-4011-8d6c-12d794b3e9f8` (`DefaultDynamicListSettingsForm`), а upstream `root_export.rs:944` требует `NIL_UUID`.
- **УАТ 8.3.10:** V67, второй UUID в directory section (`DefaultConstantsForm`), отвергается в `root_export.rs:139–147`.

### Потеря `ConfigDumpInfo.xml` (1 общий дефект)
- **TestBSL, TestBSL v2, БИТ.Строительство:** stale standalone UUID в `versions` без физического владельца/ссылок; upstream `config_dump_info.rs:169–178,771–793` падает вместо проверяемого исключения `remove_stale_cf_generations`.

### Кластеры по корпусам
- **Enterprise20 (8.5.1, 4–8 семейств):** все 10 miss — один баг (`Form.ChildItemsWidth`: внутреннее противоречие кодов между `ibcmd-form-schema/src/lib.rs:456–477` и `ibcmd-format-schema/src/form.rs:1904–1925`); + 236 Metadata diff (в т.ч. BusinessProcesses), 12 Template diff, 1 Form diff, 1 extra `value.png`.
- **ERP_UH (8.3.27, 6–10 семейств):** split V67 + 3 Chart/Gantt rev 71/73 + trailing-dot help assets + 299 Metadata / 20 Form / 8 Template diff.
- **БИТ.Строительство (8.3.27, 16–25 семейств):** 64 failed (41 MOXCEL language descriptor, 12 GraphicalSchema style font, 6 Chart/Gantt rev 54/74/47, 1 inline flowchart rev 3, 1 Form root 28, 1 PeriodField, 1 ClientApplicationInterface, 1 ConfigDumpInfo) + **1 516 opaque** (551 Constant rev 14, 149 Role `legacy_option_none`, 56 AccumulationRegister Dimension wrapper rev 6, 16 StyleItem, 15 ExchangePlan, 8 Sequence, 7 FunctionalOption, 6 AccountingRegister, 689 без family decoder) + 2 647 diff.
- **УАТ (8.3.10, 13–21 семейство):** 25 failed (12 MOXCEL lang, 6 Chart/Gantt 53/54/61/64, 3 Form root 28, 2 DCS, 1 CoA, 1 QrLib) + 485 opaque + 1 797 diff. *(Собственный долг `0.5.0`: `QrLib/Ext/Template.bin` corrupt deflate + 2 withheld choice-list формы).*
- **10 CFE (6–10 семейств, upstream = 1/10 exact):** CFE_01 (8.5.1 item 37/rev22/kind10 + Role), CFE_02–03 (3 missing GUID-связки `AccountingRegister.ChartOfAccounts`, `ChartOfAccounts.ExtDimensionTypes`, `DocumentJournal.RegisteredDocuments` + Role), CFE_04 (`extra ClientApplicationInterface.xml`), CFE_05–06 (161 Form diff на проекции V76→2.20), CFE_07–09 (один admission-кластер: `storage format 1` и `80316` блокируют 1 159 файлов).

## 3. Производительность и RAM (`dff2d484` vs `0.5.0`)

| Корпус | Upstream / 0.5.0, с | Δ времени upstream | Δ peak Private |
|---|---:|---:|---:|
| ERP_UH | 110.20 / 73.31 | +50.3% | +42.1% |
| БИТ.Строительство | 82.20 / 75.75 | +8.5% | +2.8% |
| УАТ 8.3.10 | 13.91 / 8.67 | +60.4% | +14.3% |
| CFE_04 / 05 / 06 | 0.53–2.86 / 0.38–1.92 | +39.5%..+49.1% | −16.5% / −14.3% / +0.9% |

*(Оговорка: `0.5.0` измерялся в режиме `--stream-stdout`, upstream — на диск; для чистой оценки decoder нужен disk/disk A/B, а для bootstrap RAM — профилирование по стадиям).*

## 4. Сравнение путей

- **Путь A (поверх `dff2d484`):** высокая цена (30–60 DIFF-GATE направлений + 15 HOOK + 3 крейта + постоянная поддержка двух систем профилей рядом с `ClassSchema`/`ibcmd-ir`). Оправдан **только** если 1CD + PG + новый `config apply` + новый `EDT` + `MCP` критически нужны в ближайших релизах.
- **Путь B (сохранить `953a636c` + выборочный перенос из `dff2d484`):**
  - **Низкая–средняя сложность:** профилирование и оптимизация RAM `cf bootstrap` (ранний `drop(tree)`, адаптация `bootstrap/streamed.rs` только если пик в publication/templates), фикс `sink.flush()` + broken-pipe test (`cf.rs:1561`), автономные крейты с 0 workspace-зависимостей (`ibcmd-filedb` — 25 файлов, `ibcmd-postgres` — 3 файла), тонкий MCP-адаптер поверх наших команд.
  - **Высокая/очень высокая сложность (не делать в 0.5.1):** новый `ibcmd-edt` (13 крейтов, 8 нет в 0.5.0) и полный `config apply` (транзитивно 35 крейтов, 30 нет в 0.5.0 — по цене близко к Пути A).
