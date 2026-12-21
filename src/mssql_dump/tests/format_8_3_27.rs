//! Structured format regression suite for platform **8.3.27** (`V68` / XML `2.20`
//! and historical 8.3.x storage upgrades).
//!
//! Organized by subsystem so every problematic area uncovered on large production
//! 8.3.27 configurations runs automatically on every `cargo test` and can be
//! targeted directly via `cargo test --lib format_8_3_27::`.

use super::*;

/// Historical form revision ladder (`outer 2/3 -> 4`, `FormRoot -> 50`,
/// nested field bags, fail-closed unknown revisions).
mod form_revision_ladder {
    use crate::module_blob::form_revision_ladder::upgrade_historical_form_body;

    #[test]
    fn container_rev3_root50_normalizes_to_container_rev4_and_canonical_events() {
        let raw = r#"{3,{50,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,{0},{0},0,0,"","",0},"module",{0,0},{0,0},{0,0},{0,0},{0,0},0,0}"#;
        let upgraded = upgrade_historical_form_body(raw).unwrap().unwrap();
        assert!(upgraded.starts_with("{4,{50,"), "{upgraded}");
        assert!(upgraded.contains(",{0,1,0},{0},0,0,\"\",\"\",0}"), "{upgraded}");
    }

    #[test]
    fn canonical_container_rev4_root50_is_left_untouched() {
        let raw = r#"{4,{50,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,{0,1,0},{0},0,0,"","",0},"module",{0,0},{0,0},{0,0},{0,0},{0,0},0,0}"#;
        assert_eq!(upgrade_historical_form_body(raw).unwrap(), None);
    }

    #[test]
    fn unknown_historical_root_revision_fails_closed() {
        let raw = r#"{3,{41,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,{0},{0},0,0,"","",0},"module",{0,0},{0,0},{0,0},{0,0},{0,0},0,0}"#;
        assert!(upgrade_historical_form_body(raw).is_err());
    }
}

/// Metadata record upgrades, generated-type schemas, register flags, and
/// kind-code disambiguation for 8.3.27 storage.
mod metadata_upgrades_and_schemas {
    use super::*;

    #[test]
    fn object_code_14_and_28_disambiguate_constant_filter_bp_and_accum_register() {
        let u = "11111111-2222-4333-8444-555555555555";
        let hdr = |name: &str| {
            format!(
                r#"{{3,{{1,0,{u}}},"{name}",{{1,"en","{name}"}},"",0,0,00000000-0000-0000-0000-000000000000,0}}"#
            )
        };
        let filter_14 = format!(r#"{{1,{{14,{},0}},0}}"#, hdr("F"));
        let const_14 = format!(
            r#"{{1,{{14,{{25,{{2,{},{{"Pattern",{{"S"}}}}}},0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0}},0,0,0,0,0,0,0,0,0,0}},0}}"#,
            hdr("C")
        );
        assert_eq!(
            metadata::metadata_source_for_text(14, &filter_14, u).map(|(k, _)| k),
            Some("FilterCriterion")
        );
        assert_eq!(
            metadata::metadata_source_for_text(14, &const_14, u).map(|(k, _)| k),
            Some("Constant")
        );

        let accum_28 = format!(r#"{{1,{{28,{},0}},0}}"#, hdr("A"));
        let bp_28 = format!(r#"{{1,{{28,{{0,{},0}},0}},0}}"#, hdr("B"));
        assert_eq!(
            metadata::metadata_source_for_text(28, &accum_28, u).map(|(k, _)| k),
            Some("AccumulationRegister")
        );
        assert_eq!(
            metadata::metadata_source_for_text(28, &bp_28, u).map(|(k, _)| k),
            Some("BusinessProcess")
        );
    }

    #[test]
    fn document_posting_declaration_reads_table_entry_without_shadow_map() {
        let index = MetadataFieldDeclarationIndex::default()
            .with_document_posting("Document.NonPosting", false)
            .with_document_posting("Document.Posting", true);
        assert_eq!(index.document_posting_allowed("Document.NonPosting"), Some(false));
        assert_eq!(index.document_posting_allowed("Document.Posting"), Some(true));
        assert_eq!(index.document_posting_allowed("Document.Missing"), None);
    }

    #[test]
    fn register_use_standard_commands_reads_owner_slot_for_ir_and_accum() {
        let ir_uuid = "aaaaaaaa-1111-4111-8111-111111111111";
        // Construct minimal AccumulationRegister rev-28 row (26 owner slots, slot 13 wrapped header, slot 16 UseStandardCommands=0).
        let mut accum_slots = vec!["0".to_string(); 26];
        accum_slots[0] = "28".to_string();
        accum_slots[13] = format!(r#"{{0,{{3,{{1,0,{ir_uuid}}},"Reg",{{0}},"",0,0,00000000-0000-0000-0000-000000000000,0}}}}"#);
        accum_slots[16] = "0".to_string();
        let row_false = format!("{{1,{{{}}},0}}", accum_slots.join(","));
        let brace_false = crate::metadata_model::brace::parse_row(row_false.as_bytes()).unwrap();
        assert_eq!(
            crate::metadata_model::registers::export::use_standard_commands(
                "AccumulationRegister",
                &brace_false
            ),
            Some(false)
        );
        accum_slots[16] = "1".to_string();
        let row_true = format!("{{1,{{{}}},0}}", accum_slots.join(","));
        let brace_true = crate::metadata_model::brace::parse_row(row_true.as_bytes()).unwrap();
        assert_eq!(
            crate::metadata_model::registers::export::use_standard_commands(
                "AccumulationRegister",
                &brace_true
            ),
            Some(true)
        );
    }
}

/// MXL spreadsheet templates, legacy fonts, and Chart rev 47/54 + Gantt 17.
mod moxel_and_legacy_charts {
    use super::*;

    #[test]
    fn legacy_v6_auto_font_and_style_font_decode_cleanly() {
        let auto6 = moxel::parse_moxel_font("{6,3,0,1}", &BTreeMap::new()).unwrap();
        assert_eq!(auto6.kind, "AutoFont");
        assert_eq!(auto6.scale, None);

        let style6 = moxel::parse_moxel_font("{6,2,0,{-20},1}", &BTreeMap::new()).unwrap();
        assert_eq!(style6.kind, "StyleItem");
        assert_eq!(style6.ref_name.as_deref(), Some("style:TextFont"));
    }

    #[test]
    fn legacy_chart_rectangle_formatter_rounds_to_15_significant_digits() {
        for (raw, expected) in [
            ("0", "0"),
            ("1", "1"),
            ("8.318042813455651e-1", "0.831804281345565"),
            ("4.05982905982906e-2", "0.0405982905982906"),
            ("1.5e-4", "0.00015"),
        ] {
            assert_eq!(
                moxel::format_legacy_moxel_chart_rectangle_decimal(raw).as_deref(),
                Some(expected),
                "raw={raw}"
            );
        }
    }
}

/// Managed form commands, DynamicList query grammar, DataPath resolution,
/// and StandardBeginningDate / RegisterRecords rules.
mod form_commands_bindings_and_dl {
    use super::*;

    #[test]
    fn braced_query_extension_join_contributes_both_sources() {
        let query = "ВЫБРАТЬ Р.Ссылка КАК Ссылка ИЗ РегистрСведений.РегистрА КАК Р \
                     {ВНУТРЕННЕЕ СОЕДИНЕНИЕ Документ.ДокументБ КАК Д ПО Р.Документ = Д.Ссылка}";
        let selection = parse_form_dynamic_list_query_selection(query).unwrap();
        let refs: Vec<Option<&str>> = selection
            .sources
            .iter()
            .map(|(src, _)| src.as_deref())
            .collect();
        assert!(refs.contains(&Some("InformationRegister.РегистрА")), "{refs:?}");
        assert!(refs.contains(&Some("Document.ДокументБ")), "{refs:?}");
    }

    #[test]
    fn unbound_table_declines_row_editing_commands_while_bound_retains_them() {
        let unbound = FormTableCommandOwnership {
            excluded_commands: Vec::new(),
            row_set_unchangeable: false,
            list_without_main_table: false,
            single_row: false,
            main_table_family: None,
            main_table: None,
            choice_mode: None,
            unbound: true,
        };
        let bound = FormTableCommandOwnership {
            unbound: false,
            ..unbound.clone()
        };
        for (cmd, uuid) in [
            ("Add", "b0016a68-866a-43e8-8f8a-746809823c95"),
            ("Change", "b41f5bbc-d13b-4c69-8e97-04a9881c08d3"),
            ("Delete", "8d772f97-c0ef-47c0-9cb0-efea28c61341"),
            ("EndEdit", "9ef79140-4d03-411f-a316-5d97937df96b"),
        ] {
            assert!(!form_table_owns_button_standard_command(cmd, uuid, &unbound, None));
            assert!(form_table_owns_button_standard_command(cmd, uuid, &bound, None));
        }
    }

    #[test]
    fn tabular_section_item_root_minus_two_resolves_line_number() {
        let mut table_name_by_id = BTreeMap::new();
        table_name_by_id.insert("12".to_string(), "Товары".to_string());
        let mut owner_scoped = FormOwnerScopedBindingIndexes::default();
        owner_scoped.table_root.insert(
            "12".to_string(),
            FormTableChainRoot {
                attribute_id: "1".to_string(),
                attribute_path: "Объект.Товары".to_string(),
                metadata_reference: Some("Document.Заказ.TabularSection.Товары".to_string()),
            },
        );
        assert_eq!(
            resolve_form_item_rooted_tabular_section_standard_attribute_path(
                "{2,{12,02023637-7868-4a5f-8576-835a76e0c9ba},{-2}}",
                &table_name_by_id,
                &owner_scoped,
            )
            .as_deref(),
            Some("Items.Товары.CurrentData.LineNumber")
        );
    }

    #[test]
    fn register_records_aggregate_resource_respects_row_vs_total_scope() {
        let reg = "11111111-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
        let res = "22222222-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
        let mut refs = BTreeMap::new();
        refs.insert(reg.to_string(), "AccountingRegister.Ledger".to_string());
        refs.insert(res.to_string(), "AccountingRegister.Ledger.Resource.Sum".to_string());
        let mut owners = BTreeMap::new();
        owners.insert(
            "1".to_string(),
            FormAttributeMetadataOwner::for_single_type_test("Объект", "cfg:DocumentObject.Op"),
        );
        let field = format!("{{4,{{1}},{{-8}},{{0,{reg}}},{{101000000,{res}}}}}");
        assert_eq!(
            resolve_form_document_register_records_data_path(&field, true, &owners, &refs)
                .as_deref(),
            Some("Объект.RegisterRecords.Ledger.TotalSum")
        );
        assert_eq!(
            resolve_form_document_register_records_data_path(&field, false, &owners, &refs)
                .as_deref(),
            Some("Объект.RegisterRecords.Ledger.Sum")
        );
    }

    #[test]
    fn standard_beginning_date_members_are_variant_and_date_only() {
        assert_eq!(form_standard_beginning_date_member_name("0"), Some("Variant"));
        assert_eq!(form_standard_beginning_date_member_name("1"), Some("Date"));
        assert_eq!(form_standard_beginning_date_member_name("2"), None);
    }
}

/// Lossless HTML help/template serialization and DCS `ent:` scoping.
mod html_and_dcs {
    use super::*;

    #[test]
    fn html_rewriter_skips_comments_and_orders_contiguous_root_xmlns_prefixes() {
        let target = "12345678-1234-4123-8123-1234567890ab";
        let mut refs = BTreeMap::new();
        refs.insert(target.to_string(), "Catalog.Items".to_string());

        let input = format!(
            "<!DOCTYPE html><html xmlns:v=\"urn:v\" xmlns:o=\"urn:o\"><body>\
             <a href=\"../id{target}/00000000-0000-0000-0000-000000000001\">Live</a>\
             <!-- <A href=\"../id{target}/00000000-0000-0000-0000-000000000001\">Dead</A> -->\
             </body></html>"
        );
        let out = String::from_utf8(rewrite_help_links(input.as_bytes(), &refs)).unwrap();
        assert!(out.contains("<html xmlns:o=\"urn:o\" xmlns:v=\"urn:v\">"), "{out}");
        assert!(out.contains("href=\"Catalog.Items/Help\">Live</a>"), "{out}");
        assert!(
            out.contains(&format!(
                "<!-- <A href=\"../id{target}/00000000-0000-0000-0000-000000000001\">Dead</A> -->"
            )),
            "{out}"
        );
    }

    #[test]
    fn dcs_form_attributes_account_type_fails_closed_for_other_enterprise_qnames() {
        let base = concat!(
            "<Settings xmlns=\"http://v8.1c.ru/8.1/data-composition-system/settings\" ",
            "xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" ",
            "xmlns:native=\"http://v8.1c.ru/8.1/data/enterprise\">\r\n",
            "\t<conditionalAppearance>\r\n\t\t<item>\r\n\t\t\t<filter>\r\n",
            "\t\t\t\t<item xsi:type=\"FilterItemComparison\">\r\n",
            "\t\t\t\t\t<right xsi:type=\"native:AccountType\">Active</right>\r\n",
            "\t\t\t\t</item>\r\n\t\t\t</filter>\r\n\t\t</item>\r\n",
            "\t</conditionalAppearance>\r\n</Settings>"
        );
        let ok = dcs::transliterate_form_attributes_conditional_appearance_document(
            base.as_bytes(),
            &BTreeMap::new(),
            "\t\t",
        );
        assert!(ok.as_deref().is_some_and(|s| s.contains("xsi:type=\"ent:AccountType\"")));
        let bad = base.replace("native:AccountType", "native:UnmeasuredType");
        assert!(
            dcs::transliterate_form_attributes_conditional_appearance_document(
                bad.as_bytes(),
                &BTreeMap::new(),
                "\t\t",
            )
            .is_none()
        );
    }
}

/// Regression tests for the final 5 БИТ.Строительство live CF Form.xml structural rules.
mod bit_stroitelstvo_form_rules {
    use super::*;

    fn base_dl_settings(main_table: &str, manual_query: bool, query: Option<&str>) -> FormDynamicListSettings {
        FormDynamicListSettings {
            manual_query,
            manual_query_explicit: manual_query,
            auto_save_user_settings: None,
            dynamic_data_read: true,
            dynamic_data_read_explicit: false,
            query_text: query.map(str::to_string),
            main_table: Some(main_table.to_string()),
            opaque_main_table_xml: None,
            explicit_fields: Vec::new(),
            fields: Vec::new(),
            server_state_xml: None,
            server_state_envelope: None,
            auto_fill_available_fields: Some(true),
            get_invisible_field_presentations: None,
            key_type: None,
            key_fields: Vec::new(),
            list_settings: FormListSettings::default(),
            inferred_projection_columns: BTreeMap::new(),
        }
    }

    #[test]
    fn orphan_auto_dynamic_list_tabular_section_infers_only_when_unique_and_above_max() {
        let mut refs = BTreeMap::new();
        refs.insert("11111111-1111-4111-8111-111111111111".into(), "Catalog.Алгоритмы".into());
        refs.insert("22222222-2222-4222-8222-222222222222".into(), "Catalog.Алгоритмы.TabularSection.Параметры".into());

        let settings = base_dl_settings("Catalog.Алгоритмы", false, None);
        let raw = r#"{0,14,"FieldsMapItemId0",{"N",21},"FieldsMapItemName0",{"S","Ref"},"FieldsMapItemSecondaryName0",{"S","Ссылка"},"ReqMapFieldId0",{"N",21},"ReqMapFieldId1",{"N",32}}"#;
        let facts = FormDynamicListFieldFacts::read(raw, Some(&settings), &refs, None, None).unwrap();
        assert_eq!(
            facts.use_always("Список", Some(&settings)),
            vec!["Список.Ref".to_string(), "Список.Параметры".to_string()]
        );

        // Two unmapped tabular sections -> ambiguous, must NOT infer.
        let mut two_ts_refs = refs.clone();
        two_ts_refs.insert("33333333-3333-4333-8333-333333333333".into(), "Catalog.Алгоритмы.TabularSection.Вторая".into());
        let facts_two = FormDynamicListFieldFacts::read(raw, Some(&settings), &two_ts_refs, None, None).unwrap();
        assert_eq!(facts_two.use_always("Список", Some(&settings)), vec!["Список.Ref".to_string()]);

        // Orphan id inside hole (<= max 21) -> must NOT infer.
        let hole_raw = r#"{0,14,"FieldsMapItemId0",{"N",21},"FieldsMapItemName0",{"S","Ref"},"FieldsMapItemSecondaryName0",{"S","Ссылка"},"ReqMapFieldId0",{"N",21},"ReqMapFieldId1",{"N",15}}"#;
        let facts_hole = FormDynamicListFieldFacts::read(hole_raw, Some(&settings), &refs, None, None).unwrap();
        assert_eq!(facts_hole.use_always("Список", Some(&settings)), vec!["Список.Ref".to_string()]);

        // Special sentinel ids (>= 10000000): 10000000 resolves to built-in DefaultPicture
        // (never Параметры), and 10000001 must NOT infer Параметры.
        let sentinel_raw = r#"{0,14,"FieldsMapItemId0",{"N",21},"FieldsMapItemName0",{"S","Ref"},"FieldsMapItemSecondaryName0",{"S","Ссылка"},"ReqMapFieldId0",{"N",21},"ReqMapFieldId1",{"N",10000000}}"#;
        let facts_sentinel = FormDynamicListFieldFacts::read(sentinel_raw, Some(&settings), &refs, None, None).unwrap();
        assert_eq!(
            facts_sentinel.use_always("Список", Some(&settings)),
            vec!["Список.Ref".to_string(), "Список.DefaultPicture".to_string()]
        );
        let sentinel_other_raw = r#"{0,14,"FieldsMapItemId0",{"N",21},"FieldsMapItemName0",{"S","Ref"},"FieldsMapItemSecondaryName0",{"S","Ссылка"},"ReqMapFieldId0",{"N",21},"ReqMapFieldId1",{"N",10000001}}"#;
        let facts_sentinel_other = FormDynamicListFieldFacts::read(sentinel_other_raw, Some(&settings), &refs, None, None).unwrap();
        assert_eq!(facts_sentinel_other.use_always("Список", Some(&settings)), vec!["Список.Ref".to_string()]);

        // Unknown MainTable -> must NOT infer.
        let facts_unknown = FormDynamicListFieldFacts::read(raw, Some(&settings), &BTreeMap::new(), None, None).unwrap();
        assert_eq!(facts_unknown.use_always("Список", Some(&settings)), vec!["Список.Ref".to_string()]);
    }

    #[test]
    fn empty_bag_row_filter_matches_direct_tabular_section_only_and_rejects_attribute() {
        let ts_uuid = "54797ccc-b504-440c-93d6-c8e6f95914af";
        let attr_uuid = "aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee";
        let mut refs = BTreeMap::new();
        refs.insert(ts_uuid.into(), "DataProcessor.ВводНачальныхОстатков.TabularSection.ПлатежныеКарты".into());
        refs.insert(attr_uuid.into(), "DataProcessor.ВводНачальныхОстатков.Attribute.ДеревоМетаданных".into());
        let mut owners = BTreeMap::new();
        owners.insert(
            "1".into(),
            FormAttributeMetadataOwner::for_single_type_test("Объект", "cfg:DataProcessorObject.ВводНачальныхОстатков"),
        );

        let mut fields = vec!["0"; 60];
        fields[0] = "55";
        let ts_binding = format!("{{2,{{1}},{{0,{ts_uuid}}}}}");
        let attr_binding = format!("{{2,{{1}},{{0,{attr_uuid}}}}}");
        fields[11] = ts_binding.as_str();
        assert!(form_table_binding_is_direct_tabular_section(
            &fields,
            Some(crate::form_schema::FormTableSchema),
            &owners,
            &refs,
        ));
        // ERP_UH negative case: Attribute (not TabularSection) must return false.
        fields[11] = attr_binding.as_str();
        assert!(!form_table_binding_is_direct_tabular_section(
            &fields,
            Some(crate::form_schema::FormTableSchema),
            &owners,
            &refs,
        ));
        // Unknown UUID must return false.
        fields[11] = "{2,{1},{0,99999999-9999-4999-8999-999999999999}}";
        assert!(!form_table_binding_is_direct_tabular_section(
            &fields,
            Some(crate::form_schema::FormTableSchema),
            &owners,
            &refs,
        ));
    }

    #[test]
    fn manual_query_missing_projection_ids_follow_select_order_and_preserve_explicit_as() {
        // Case A: DocumentJournal unaliased ПометкаУдаления (35 -> DeletionMark) & Проведен (36 -> Posted).
        let journal_query = "ВЫБРАТЬ Ж.Ссылка, Ж.Дата, Ж.ПометкаУдаления, Ж.Проведен ИЗ ЖурналДокументов.РегламентныеОперацииНДС КАК Ж";
        let journal_settings = base_dl_settings("DocumentJournal.РегламентныеОперацииНДС", true, Some(journal_query));
        let journal_raw = r#"{0,12,"FieldsMapItemId0",{"N",10},"FieldsMapItemName0",{"S","Date"},"FieldsMapItemSecondaryName0",{"S","Дата"},"FieldsMapItemId1",{"N",34},"FieldsMapItemName1",{"S","Ref"},"FieldsMapItemSecondaryName1",{"S","Ссылка"}}"#;
        let journal_facts = FormDynamicListFieldFacts::read(
            journal_raw,
            Some(&journal_settings),
            &BTreeMap::new(),
            None,
            None,
        )
        .unwrap();
        let mut expected_journal = BTreeMap::new();
        expected_journal.insert("35".to_string(), "DeletionMark".to_string());
        expected_journal.insert("36".to_string(), "Posted".to_string());
        assert_eq!(journal_facts.inferred_projection_columns(), &expected_journal);

        // Case B: Document explicit `КАК МоментВремени` keeps literal Russian alias (23 -> МоментВремени).
        let doc_query = "ВЫБРАТЬ Д.Ссылка КАК Ссылка, Д.МоментВремени КАК МоментВремени ИЗ Документ.ПутевойЛист КАК Д";
        let doc_settings = base_dl_settings("Document.ПутевойЛист", true, Some(doc_query));
        let doc_raw = r#"{0,6,"FieldsMapItemId0",{"N",22},"FieldsMapItemName0",{"S","Ссылка"}}"#;
        let doc_facts = FormDynamicListFieldFacts::read(
            doc_raw,
            Some(&doc_settings),
            &BTreeMap::new(),
            None,
            None,
        )
        .unwrap();
        let mut expected_doc = BTreeMap::new();
        expected_doc.insert("23".to_string(), "МоментВремени".to_string());
        assert_eq!(doc_facts.inferred_projection_columns(), &expected_doc);

        // Negative: SELECT with `*` must refuse inference.
        let star_query = "ВЫБРАТЬ Д.* ИЗ Документ.ПутевойЛист КАК Д";
        let star_settings = base_dl_settings("Document.ПутевойЛист", true, Some(star_query));
        let star_facts = FormDynamicListFieldFacts::read(
            doc_raw,
            Some(&star_settings),
            &BTreeMap::new(),
            None,
            None,
        )
        .unwrap();
        assert!(star_facts.inferred_projection_columns().is_empty());

        // Negative: uncovered non-standard column must refuse inference.
        let custom_query = "ВЫБРАТЬ Д.Ссылка КАК Ссылка, Д.НестандартноеПоле КАК НестандартноеПоле ИЗ Документ.ПутевойЛист КАК Д";
        let custom_settings = base_dl_settings("Document.ПутевойЛист", true, Some(custom_query));
        let custom_facts = FormDynamicListFieldFacts::read(
            doc_raw,
            Some(&custom_settings),
            &BTreeMap::new(),
            None,
            None,
        )
        .unwrap();
        assert!(custom_facts.inferred_projection_columns().is_empty());
    }

    #[test]
    fn rev74_donut_single_point_auto_marker_maps_to_rect_only_when_enabled() {
        // 11-member point record with marker code 4 (Auto).
        let point_auto = [
            "{1,0}",
            "0",
            "2",
            "{3,0,{16762956}}",
            "{4,0,{0},1,2,0,e5cabe59-d992-4d31-8086-3116931aff81,0}",
            "4",
            "0",
            "0",
            "{\"U\"}",
            "{\"U\"}",
            "0",
        ];
        let xml_rect = form_chart_point_xml(&point_auto, "auto", &BTreeMap::new(), 1, true).unwrap();
        assert!(xml_rect.contains("<d4p1:marker>Rect</d4p1:marker>"), "{xml_rect}");
        let xml_auto = form_chart_point_xml(&point_auto, "auto", &BTreeMap::new(), 1, false).unwrap();
        assert!(xml_auto.contains("<d4p1:marker>Auto</d4p1:marker>"), "{xml_auto}");

        // Explicit marker (e.g. 2 = Circle) stays untouched even when resolve_auto_marker_as_rect=true.
        let mut point_circle = point_auto;
        point_circle[5] = "2";
        let xml_circle = form_chart_point_xml(&point_circle, "auto", &BTreeMap::new(), 1, true).unwrap();
        assert!(xml_circle.contains("<d4p1:marker>Circle</d4p1:marker>"), "{xml_circle}");
    }
}
