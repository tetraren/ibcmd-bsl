//! Structured format regression suite for platform **8.5.1** (`V76` / XML `2.21`
//! and strict isolation from 8.3.x storage ladders).
//!
//! Organized by subsystem so every 8.5.1 contract runs automatically on every
//! `cargo test` and can be targeted directly via `cargo test --lib format_8_5_1::`.

use super::*;

/// Native 8.5.1 `FormRoot >= 59` must never be downgraded or mutated by the
/// historical 8.3.x form revision ladder.
mod root_and_form_isolation {
    use crate::module_blob::form_revision_ladder::upgrade_historical_form_body;

    #[test]
    fn form_root_59_and_higher_are_never_downgraded() {
        for rev in [59usize, 60, 62] {
            let raw = format!(
                "{{{outer},{{{rev},0,0,0}},\"module\",{{0,0}},{{0,0}},{{0,0}},{{0,0}},{{0,0}},0,0}}",
                outer = 4
            );
            assert_eq!(
                upgrade_historical_form_body(&raw).unwrap(),
                None,
                "8.5.1 FormRoot rev {rev} must bypass historical ladder"
            );
        }
    }
}

/// Platform 8.5.1 primitives: automatic font rev 8 masks and chart rev 75
/// 8-color trailing tail validation.
mod chart_75_and_primitives {
    use super::*;

    #[test]
    fn auto_font_rev8_decodes_explicit_height_and_weight_masks() {
        let bold = moxel::parse_moxel_font("{8,3,4,700,1,100}", &BTreeMap::new()).unwrap();
        assert_eq!(bold.kind, "AutoFont");
        assert_eq!(bold.bold, Some(true));
        assert_eq!(bold.height, None);

        let sized = moxel::parse_moxel_font("{8,3,6,110,400,1,100}", &BTreeMap::new()).unwrap();
        assert_eq!(sized.kind, "AutoFont");
        assert_eq!(sized.height.as_deref(), Some("11"));
        assert_eq!(sized.bold, Some(false));

        // Unknown mask bit must still fail closed.
        assert!(moxel::parse_moxel_font("{8,3,8,1,1,100}", &BTreeMap::new()).is_none());
    }

    #[test]
    fn form_chart_75_color_tail_layout_strips_only_eight_color_tail() {
        let mut fields = vec!["75"; 20];
        for slot in &mut fields[12..20] {
            *slot = "{3,4,{0}}";
        }
        let end = crate::form_schema::FormChartColorTailLayout::payload_end(&fields, |s| {
            s.chars().filter(|c| !c.is_whitespace()).collect()
        });
        assert_eq!(end, Some(12));
    }
}

/// XML 2.21 dialect rules vs XML 2.20 (`ConstantsSet` `ValueStorage` policy,
/// `FormatResolver` route isolation, V76 downgrade prohibition).
mod format_resolver_and_2_21_policy {
    use super::*;
    use crate::format_resolver::{
        BuildCodecRoute, ExportCodecRoute, FormatManifest, FormatResolver, StorageProfile,
    };
    use crate::mssql_dump::InfobaseConfigSourceVersion as Xml;

    #[test]
    fn format_resolver_isolates_v76_8_5_1_from_v68_8_3_27_and_blocks_v76_downgrade() {
        assert_eq!(
            ExportCodecRoute::resolve(StorageProfile::V76, Xml::V2_21).unwrap(),
            ExportCodecRoute::V76StorageToXml2_21
        );
        assert!(
            ExportCodecRoute::resolve(StorageProfile::V76, Xml::V2_20).is_err(),
            "V76 storage must never silently downgrade to XML 2.20"
        );
        assert_eq!(
            BuildCodecRoute::resolve(Xml::V2_21, StorageProfile::V76).unwrap(),
            BuildCodecRoute::Xml2_21ToV76
        );
        assert_eq!(
            BuildCodecRoute::resolve(Xml::V2_20, StorageProfile::V68).unwrap(),
            BuildCodecRoute::Xml2_20ToV68
        );
    }

    #[test]
    fn manifest_storage_validation_recognizes_v76_and_v68_profiles() {
        let v76_inner = crate::format_resolver::CfManifestV1 {
            schema_version: 1,
            configuration_uuid: "22222222-2222-4222-8222-222222222222".into(),
            xml: "2.21".into(),
            compatibility: 80501,
            configuration_revision: 76,
            version_code: 216,
            stored_extension_compatibility: None,
            version_compatibility: None,
        };
        let v76 = FormatManifest::Configuration(v76_inner.clone());
        assert_eq!(
            FormatResolver::validate_manifest_storage(&v76).unwrap(),
            StorageProfile::V76
        );

        let v68 = FormatManifest::Configuration(crate::format_resolver::CfManifestV1 {
            xml: "2.20".into(),
            compatibility: 80327,
            configuration_revision: 68,
            ..v76_inner
        });
        assert_eq!(
            FormatResolver::validate_manifest_storage(&v68).unwrap(),
            StorageProfile::V68
        );
    }

    #[test]
    fn dynamic_list_preserves_explicit_server_state_russian_std_field_and_numbered_rename_collision()
    {
        // Case 1: ManualQuery references ПометкаУдаления in WHERE, AND ServerState
        // explicitly declares <dcssch:dataPath>ПометкаУдаления</dcssch:dataPath>.
        // Must NOT rewrite ПометкаУдаления -> DeletionMark.
        let mut settings = FormDynamicListSettings {
            manual_query: true,
            manual_query_explicit: true,
            auto_save_user_settings: None,
            dynamic_data_read: true,
            dynamic_data_read_explicit: false,
            query_text: Some(
                "ВЫБРАТЬ Т.Ссылка КАК Ссылка ИЗ Справочник.Items КАК Т ГДЕ НЕ Т.ПометкаУдаления"
                    .to_string(),
            ),
            main_table: Some("Catalog.Items".to_string()),
            opaque_main_table_xml: None,
            explicit_fields: Vec::new(),
            fields: Vec::new(),
            server_state_xml: Some(
                r#"<Field xsi:type="dcssch:DataSetFieldField"><dcssch:dataPath>ПометкаУдаления</dcssch:dataPath><dcssch:field>ПометкаУдаления</dcssch:field></Field>"#
                    .to_string(),
            ),
            server_state_envelope: None,
            auto_fill_available_fields: Some(true),
            get_invisible_field_presentations: None,
            key_type: None,
            key_fields: Vec::new(),
            list_settings: FormListSettings::default(),
            inferred_projection_columns: BTreeMap::new(),
        };
        let raw_settings = r#"{0,10,"FieldsMapItemId0",{"N",1},"FieldsMapItemName0",{"S","ПометкаУдаления"},"FiledsMapItemId0",{"N",1},"FiledsMapItemName0",{"S","ПометкаУдаления"},"ReqMapFieldId0",{"N",1}}"#;
        let facts = FormDynamicListFieldFacts::read(
            raw_settings,
            Some(&settings),
            &BTreeMap::new(),
            None,
            None,
        )
        .unwrap();
        assert_eq!(
            facts.use_always("Список", Some(&settings)),
            vec!["Список.ПометкаУдаления".to_string()]
        );

        // Case 2: MainTable + ManualQuery duplicate column `Контрагент` / `Контрагент1`
        // renamed via ServerState preserves `Контрагент` in the field universe.
        settings.main_table = Some("InformationRegister.Reg".to_string());
        settings.query_text = Some(
            "ВЫБРАТЬ Р.Контрагент КАК Контрагент ИЗ РегистрСведений.Reg КАК Р".to_string(),
        );
        settings.server_state_xml = Some(
            concat!(
                r#"<Field xsi:type="dcssch:DataSetFieldField"><dcssch:dataPath>Ключ</dcssch:dataPath><dcssch:field>Контрагент</dcssch:field></Field>"#,
                r#"<Field xsi:type="dcssch:DataSetFieldField"><dcssch:dataPath>Контрагент</dcssch:dataPath><dcssch:field>Контрагент1</dcssch:field></Field>"#,
            )
            .to_string(),
        );
        let raw_settings_2 = r#"{0,10,"FieldsMapItemId0",{"N",2},"FieldsMapItemName0",{"S","Контрагент"},"FiledsMapItemId0",{"N",2},"FiledsMapItemName0",{"S","Контрагент"},"ReqMapFieldId0",{"N",2}}"#;
        let facts2 = FormDynamicListFieldFacts::read(
            raw_settings_2,
            Some(&settings),
            &BTreeMap::new(),
            None,
            None,
        )
        .unwrap();
        assert_eq!(
            facts2.use_always("Список", Some(&settings)),
            vec!["Список.Контрагент".to_string()]
        );
    }
}
