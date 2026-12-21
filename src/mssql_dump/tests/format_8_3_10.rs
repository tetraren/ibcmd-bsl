//! Structured format regression suite for **8.3.10** historical storage (`V67` /
//! `Version8_3_10` compatibility, historical form revision ladder steps, and
//! fail-closed boundaries observed on production 8.3.10 configurations).
//!
//! Organized by subsystem so every 8.3.10 contract runs automatically on every
//! `cargo test` and can be targeted directly via `cargo test --lib format_8_3_10::`.

use super::*;

/// `FormatResolver` routing and strict non-mixing between 8.3.10 storage
/// (`V67` / `Historical`), 8.3.27 XML `2.20`, and 8.5.1 XML `2.21`.
mod format_resolver_and_isolation {
    use crate::format_resolver::{
        BuildCodecRoute, CfManifestV1, ExportCodecRoute, FormatManifest, FormatResolver,
        StorageProfile,
    };
    use crate::mssql_dump::InfobaseConfigSourceVersion as Xml;
    use crate::platform::FormLayout;

    #[test]
    fn v67_8_3_10_storage_routes_to_xml_2_20_without_mixing_8_5_1() {
        assert_eq!(StorageProfile::from_revision(67), Some(StorageProfile::V67));
        assert_eq!(StorageProfile::V67.native_xml(), Xml::V2_20);
        assert_eq!(StorageProfile::V67.form_layout(), FormLayout::V8_3);
        assert_eq!(
            ExportCodecRoute::resolve(StorageProfile::V67, Xml::V2_20).unwrap(),
            ExportCodecRoute::V83StorageToXml2_20
        );

        let manifest_8_3_10 = FormatManifest::Configuration(CfManifestV1 {
            schema_version: 1,
            configuration_uuid: "09bc6f7e-870c-448a-b7be-81a85a4f50e4".into(),
            xml: "2.20".into(),
            compatibility: 80310,
            configuration_revision: 67,
            version_code: 216,
            stored_extension_compatibility: None,
            version_compatibility: None,
        });
        assert_eq!(
            FormatResolver::validate_manifest_storage(&manifest_8_3_10).unwrap(),
            StorageProfile::V67
        );
    }

    #[test]
    fn historical_storage_revisions_are_read_only_for_export_and_blocked_for_build() {
        let hist = StorageProfile::from_revision(52).expect("rev 52 is historical");
        assert_eq!(hist, StorageProfile::Historical(52));
        assert!(!hist.is_writable());
        assert_eq!(hist.native_xml(), Xml::V2_20);
        assert_eq!(hist.form_layout(), FormLayout::V8_3);
        assert_eq!(
            ExportCodecRoute::resolve(hist, Xml::V2_20).unwrap(),
            ExportCodecRoute::V83StorageToXml2_20
        );
        assert!(
            BuildCodecRoute::resolve(Xml::V2_20, hist).is_err(),
            "historical 8.3.x storage must never be written back directly"
        );
    }

    #[test]
    fn platform_release_8_3_10_fails_closed_instead_of_silently_aliasing_8_3_27() {
        let err = crate::platform::parse("8.3.10").unwrap_err();
        let msg = err.to_string();
        assert!(
            msg.contains("unknown platform release 8.3.10"),
            "8.3.10 must not silently alias 8.3.27: {msg}"
        );
    }
}

/// End-to-end historical form revision ladder tests (`upgrade_historical_form_body`)
/// for the four 8.3.10 item revisions proven on `ERP/УАТ (8.3.10)`:
/// `UsualGroup 12 -> 17 -> 29`, `InputField 26 -> 30 -> 36`,
/// `TextDocumentField 3 -> 4 -> 5`, and `Table 49 -> 50 -> 51 -> 55`.
mod historical_form_revision_ladder {
    use crate::module_blob::form_revision_ladder::upgrade_historical_form_body;

    const GROUP_UUID: &str = "cd5394d0-7dda-4b56-8927-93ccbe967a01";
    const FIELD_UUID: &str = "77ffcc29-7f2d-4223-b22f-19666e7250ba";
    const TABLE_UUID: &str = "143c00f7-a42d-4cd7-9189-88e4467dc768";
    const MANAGED_ITEM_UUID: &str = "02023637-7868-4a5f-8576-835a76e0c9ba";
    const AUTO_FONT_V7: &str = "{7,3,0,1,100}";

    fn wrap_outer2_root28(children: &[(&str, String)]) -> String {
        let mut root: Vec<String> = Vec::with_capacity(28 + children.len() * 2);
        root.push("28".into());
        for _ in 0..18 {
            root.push("0".into()); // [1..=17] + [18] bag_cnt=0
        }
        root.push("{0}".into()); // [19] events
        root.push("{0}".into()); // [20] command set
        root.push("0".into()); // [21] no AutoCommandBar
        root.push(children.len().to_string()); // [22] child count
        for (uuid, item) in children {
            root.push((*uuid).to_string());
            root.push(item.clone());
        }
        root.push("\"\"".into());
        root.push("\"\"".into());
        root.push("0".into()); // no navigator
        format!(
            "{{2,{{{}}},\"module\",{{0,0}},{{0,0}},{{0,0}},{{0,0}},{{0,0}}}}",
            root.join(",")
        )
    }

    fn build_field_rev30(id: i64, kind: &str, name: &str, bag: &str) -> String {
        let mut f = vec!["0".to_string(); 49];
        f[0] = "30".into();
        f[1] = format!("{{{id},{MANAGED_ITEM_UUID}}}");
        f[5] = kind.into();
        f[6] = format!("\"{name}\"");
        f[32] = AUTO_FONT_V7.into();
        f[36] = AUTO_FONT_V7.into();
        f[39] = bag.into();
        f[40] = "{0}".into(); // events
        f[41] = "0".into(); // no ContextMenu
        // 7 fixed slots after ContextMenu: [42..=48]
        f[42] = "1".into();
        f[43] = "{\"Pattern\"}".into();
        f[44] = "{\"Pattern\"}".into();
        f[45] = "\"\"".into();
        f[46] = "\"\"".into();
        f[47] = "{0}".into();
        f[48] = "0".into();
        format!("{{{}}}", f.join(","))
    }

    fn build_usual_group_rev17(
        id: i64,
        name: &str,
        bag: &str,
        children: &[(&str, String)],
    ) -> String {
        let mut g = vec!["0".to_string(); 22];
        g[0] = "17".into();
        g[1] = format!("{{{id},{MANAGED_ITEM_UUID}}}");
        g[5] = "5".into(); // UsualGroup
        g[6] = format!("\"{name}\"");
        g[17] = AUTO_FONT_V7.into();
        g[20] = bag.into();
        g[21] = children.len().to_string();
        for (uuid, item) in children {
            g.push((*uuid).to_string());
            g.push(item.clone());
        }
        g.push("1".into()); // rev-17 single closing tail slot
        format!("{{{}}}", g.join(","))
    }

    fn build_table_rev50(id: i64, name: &str, tail: &str) -> String {
        let mut t = vec!["0".to_string(); 60];
        t[0] = "50".into();
        t[1] = format!("{{{id},{MANAGED_ITEM_UUID}}}");
        t[5] = format!("\"{name}\"");
        t[48] = AUTO_FONT_V7.into();
        t[50] = AUTO_FONT_V7.into();
        t[54] = "0".into(); // bag_cnt
        t[55] = "{0}".into(); // events
        t[56] = "{0}".into(); // command set
        t[57] = "0".into(); // no ContextMenu
        t[58] = "0".into(); // no AutoCommandBar
        t[59] = "0".into(); // col_cnt
        for _ in 0..10 {
            t.push("0".into());
        }
        t.push("0".into()); // has_tip = 0
        // 3 location flags + 3 absent additions
        t.extend(["1", "1", "1", "0", "0", "0"].into_iter().map(String::from));
        format!("{{{},{tail}}}", t.join(","))
    }

    #[test]
    fn outer2_root28_usual_group_bag_rev_12_upgrades_to_canonical_root50_rev29() {
        let bag = r#"{12,1,0,0,0,{0},{1,0},{"Pattern"},""}"#;
        let raw = wrap_outer2_root28(&[(
            GROUP_UUID,
            build_usual_group_rev17(1, "ГруппаНаименованиеКод", bag, &[]),
        )]);
        let upgraded = upgrade_historical_form_body(&raw).unwrap().unwrap();
        assert!(upgraded.starts_with("{4,{50,"), "{upgraded}");
        // Bag upgraded 12 -> 17 -> 23 -> 28 -> 29 with Usual behavior and orientation=1.
        assert!(
            upgraded.contains(r#"{29,1,0,0,0,{0,1,0},{1,0},{"Pattern"},"",{3,4,{0}},0,0,0,1,{1,0},0,0,3,3,2,0,1,1,{3,4,{0}},0,2,0,1,0}"#),
            "expected canonical UsualGroup rev 29 bag: {upgraded}"
        );
    }

    #[test]
    fn outer2_root28_input_field_bag_rev_26_upgrades_font_and_rejects_rev27_or_nonempty_choice_list()
    {
        let bag26 = r#"{26,{1,0},0,0,2,2,1,2,2,2,2,2,2,2,2,2,{"U"},{"U"},"",0,{3,0,{0},"",-1,-1,1,0},0,0,2,3,00000000-0000-0000-0000-000000000000,{5004,0},{0,0},2,{1,0},{1,0},2,1,0,{"Pattern"},1,{0},{3,4,{0}},{3,4,{0}},{3,4,{0}},{6,3,0,1},1,{3,0,0},0}"#;
        let raw = wrap_outer2_root28(&[(FIELD_UUID, build_field_rev30(2, "2", "Родитель", bag26))]);
        let upgraded = upgrade_historical_form_body(&raw).unwrap().unwrap();
        assert!(upgraded.starts_with("{4,{50,"), "{upgraded}");
        assert!(upgraded.contains("{36,{3,0},"), "{upgraded}");
        assert!(upgraded.contains(AUTO_FONT_V7), "{upgraded}");
        assert!(upgraded.contains("{5006,0}"), "{upgraded}");
        assert!(upgraded.contains("{5007,0}"), "{upgraded}");
        assert!(upgraded.contains("РодительРасширеннаяПодсказка"), "{upgraded}");

        // Unproven intermediate revision 27 must fail closed with path coordinates.
        let bag27 = bag26.replacen("{26,", "{27,", 1);
        let raw27 =
            wrap_outer2_root28(&[(FIELD_UUID, build_field_rev30(2, "2", "Родитель", &bag27))]);
        let err = upgrade_historical_form_body(&raw27).unwrap_err().to_string();
        assert!(err.contains("InputField bag rev 27"), "{err}");

        // Non-empty legacy ChoiceList rev 1 must fail closed.
        let bag_nonempty_cl = bag26.replacen("{1,0},", "{1,1,\"v\"},", 1);
        let raw_cl = wrap_outer2_root28(&[(
            FIELD_UUID,
            build_field_rev30(2, "2", "Родитель", &bag_nonempty_cl),
        )]);
        let err = upgrade_historical_form_body(&raw_cl).unwrap_err().to_string();
        assert!(err.contains("ChoiceList rev 1"), "{err}");
    }

    #[test]
    fn outer2_root28_text_document_field_bag_rev_3_upgrades_preserving_custom_font() {
        let bag3 = r#"{3,50,10,1,1,0,{3,4,{0}},{3,4,{0}},{3,4,{0}},{7,1,2,{2},140,1,100}}"#;
        let raw = wrap_outer2_root28(&[(
            FIELD_UUID,
            build_field_rev30(3, "7", "ТекстЗапроса", bag3),
        )]);
        let upgraded = upgrade_historical_form_body(&raw).unwrap().unwrap();
        assert!(upgraded.starts_with("{4,{50,"), "{upgraded}");
        assert!(
            upgraded.contains(r#"{5,50,10,1,1,0,{3,4,{0}},{3,4,{0}},{3,4,{0}},{7,1,2,{2},140,1,100},1,0,0,1,0,{0,1,0}}"#),
            "expected canonical TextDocumentField rev 5 preserving custom font: {upgraded}"
        );
    }

    #[test]
    fn outer2_root28_table_rev_50_upgrades_preserving_height_control_variant_and_rejects_bad_tail()
    {
        // rev 50 with 9 tail slots where slot[8] HeightControlVariant = 3.
        let raw = wrap_outer2_root28(&[(
            TABLE_UUID,
            build_table_rev50(4, "Список", "0,1,0,0,1,0,3,3,3"),
        )]);
        let upgraded = upgrade_historical_form_body(&raw).unwrap().unwrap();
        assert!(upgraded.starts_with("{4,{50,"), "{upgraded}");
        assert!(
            upgraded.contains(",0,1,0,0,1,0,3,3,3,1,0,0,0,0,0,0}"),
            "Table rev 50 must preserve HeightControlVariant=3 through 50->51->55: {upgraded}"
        );

        // Wrong tail length (8 instead of 9) for rev 50 must fail closed.
        let bad = wrap_outer2_root28(&[(
            TABLE_UUID,
            build_table_rev50(4, "Список", "0,1,0,0,1,0,3,3"),
        )]);
        let err = upgrade_historical_form_body(&bad).unwrap_err().to_string();
        assert!(err.contains("Table rev 50 expected 9 tail slots"), "{err}");
    }

    #[test]
    fn nested_group_containing_rev26_input_field_and_rev3_text_document_upgrades_cleanly() {
        let bag26 = r#"{26,{1,0},0,0,2,2,1,2,2,2,2,2,2,2,2,2,{"U"},{"U"},"",0,{3,0,{0},"",-1,-1,1,0},0,0,2,3,00000000-0000-0000-0000-000000000000,{5004,0},{0,0},2,{1,0},{1,0},2,1,0,{"Pattern"},1,{0},{3,4,{0}},{3,4,{0}},{3,4,{0}},{6,3,0,1},1,{3,0,0},0}"#;
        let bag3 = r#"{3,50,10,1,1,0,{3,4,{0}},{3,4,{0}},{3,4,{0}},{6,3,0,1}}"#;
        let bag12 = r#"{12,0,0,0,1,{2,1,"Заголовок"},{1,0},{"Pattern"},""}"#;
        let child_input = build_field_rev30(11, "2", "Код", bag26);
        let child_text = build_field_rev30(12, "7", "ТекстЗапроса", bag3);
        let group = build_usual_group_rev17(
            10,
            "ГруппаНаименованиеКод",
            bag12,
            &[(FIELD_UUID, child_input), (FIELD_UUID, child_text)],
        );
        let raw = wrap_outer2_root28(&[(GROUP_UUID, group)]);
        let upgraded = upgrade_historical_form_body(&raw).unwrap().unwrap();
        assert!(upgraded.starts_with("{4,{50,"), "{upgraded}");
        // Non-empty TitleDataPath on slot 5 of UsualGroup must remain untouched.
        assert!(upgraded.contains(r#"{2,1,"Заголовок"}"#), "{upgraded}");
        // Both nested child fields upgraded to rev 37 with upgraded rev-7 fonts.
        assert!(upgraded.contains("{36,{3,0},"), "{upgraded}");
        assert!(upgraded.contains(r#"{5,50,10,1,1,0,{3,4,{0}},{3,4,{0}},{3,4,{0}},{7,3,0,1,100},1,0,0,1,0,{0,1,0}}"#), "{upgraded}");
    }
}

/// Fail-closed boundaries observed on `ERP/УАТ (8.3.10)`:
/// physically corrupted raw DEFLATE streams (e.g. `QrLib/Template.bin`) and
/// unsupported historical MXL Chart / GanttChart revisions (`53`, `61`, `64`).
mod fail_closed_8_3_10_boundaries {
    use super::*;

    #[test]
    fn corrupt_raw_deflate_blob_like_qrlib_fails_closed() {
        // First 32 bytes of `67181ebd-cdc6-46ce-9616-db1920de98db.0` (`QrLib/Ext/Template.bin`)
        // from `ERP/УАТ (8.3.10)`: fails raw DEFLATE at byte 6 (`invalid code lengths set`).
        let corrupt_qrlib_prefix: [u8; 32] = [
            0xcd, 0x9b, 0x66, 0xe4, 0xd3, 0x17, 0xcd, 0x9e, 0xd0, 0x8c, 0x0a, 0x7d, 0x42, 0x4d,
            0xa1, 0x5a, 0xf9, 0xc0, 0x30, 0x69, 0x11, 0xea, 0x65, 0x83, 0x1d, 0xb9, 0x49, 0xf3,
            0xd9, 0xd0, 0x72, 0x14,
        ];
        let err = inflate_raw_deflate(&corrupt_qrlib_prefix).unwrap_err();
        let chain = format!("{err:#}");
        assert!(
            chain.contains("corrupt deflate stream"),
            "physically corrupt DEFLATE entry must fail closed: {chain}"
        );

        // Sanity control: valid raw DEFLATE inflates cleanly.
        let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
        enc.write_all(b"{1,ok}").unwrap();
        let valid = enc.finish().unwrap();
        assert_eq!(inflate_raw_deflate(&valid).unwrap(), b"{1,ok}");
    }

    #[test]
    fn historical_mxl_charts_rev_61_64_and_gantt17_inner_53_61_64_fail_closed_with_coordinates() {
        let chart_type = "a8b97779-1a4b-4059-b09c-807f86d2a461";
        let gantt_type = "e5fdc112-5c84-4a16-9728-72b85692b6e2";
        fn expect_err<T>(res: Result<T, MxlDiagnostic>) -> MxlDiagnostic {
            match res {
                Err(err) => err,
                Ok(_) => panic!("expected fail-closed MxlDiagnostic"),
            }
        }

        for rev in [61usize, 64] {
            let raw = format!(
                "{{{{0,51}},10,1,1,0,0,5,5,0,0,21,{chart_type},{{{{11}},{{{rev},0}}}},0}}"
            );
            let err = expect_err(parse_moxel_drawing(348, &raw, &BTreeMap::new()));
            assert_eq!(err.stage(), MxlDiagnosticStage::Decoder);
            assert_eq!(err.code(), "mxl.decoder.drawing");
            let msg = err.to_string();
            assert!(msg.contains("root[348]"), "{msg}");
            assert!(msg.contains("type=Chart"), "{msg}");
            assert!(msg.contains(&format!("rev={rev}")), "{msg}");
        }

        for inner_rev in [53usize, 61, 64] {
            let raw = format!(
                "{{{{0,28}},10,1,1,0,0,5,5,0,0,3,{gantt_type},{{{{17,{{0,{{11}},{{{inner_rev},0}}}}}}}},0}}"
            );
            let err = expect_err(parse_moxel_drawing(199, &raw, &BTreeMap::new()));
            assert_eq!(err.stage(), MxlDiagnosticStage::Decoder);
            assert_eq!(err.code(), "mxl.decoder.drawing");
            let msg = err.to_string();
            assert!(msg.contains("root[199]"), "{msg}");
            assert!(msg.contains("type=GanttChart"), "{msg}");
            assert!(msg.contains("rev=17"), "{msg}");
            assert!(msg.contains(&format!("inner_rev={inner_rev}")), "{msg}");
        }
    }

    #[test]
    fn valid_non_chart_drawings_alongside_unsupported_8_3_10_chart_fail_closed_without_partial_output()
    {
        let chart_type = "a8b97779-1a4b-4059-b09c-807f86d2a461";
        let unsupported_chart64 =
            format!("{{{{0,68}},10,1,1,0,0,5,5,0,0,1,{chart_type},{{{{11}},{{64,0}}}},0}}");
        let invoice_raw =
            include_str!("../../../tests/fixtures/moxel_invoice_1096_raw.txt").trim_end();
        let sheet = format!(
            "{},{unsupported_chart64}}}",
            invoice_raw.strip_suffix('}').expect("closing brace")
        );
        let err = match decode_moxel_spreadsheet_ir(
            &sheet,
            &BTreeMap::new(),
            &BTreeMap::new(),
            None,
        ) {
            Err(err) => err,
            Ok(_) => panic!("sheet with unsupported Chart rev 64 must fail closed"),
        };
        assert_eq!(err.stage(), MxlDiagnosticStage::Decoder);
        assert_eq!(err.code(), "mxl.decoder.drawing");
        let msg = err.to_string();
        assert!(msg.contains("type=Chart"), "{msg}");
        assert!(msg.contains("rev=64"), "{msg}");
    }
}
