//! Native record 11 for the ordinary field-based ExternalDataSource tables.
//! Advanced collections are deliberately rejected until their layouts are known.
use std::collections::BTreeSet;

use anyhow::{Result, anyhow, bail};

use super::{
    EDS_TABLE_COMMANDS_COLL, EDS_TABLE_FIELDS_COLL, EDS_TABLE_FORMS_COLL,
    EDS_TABLE_INPUT_FIELD_REF, EDS_TABLE_TEMPLATES_COLL, Header, decode_table, uuid,
};
use crate::brace_list;
use crate::metadata_model::{
    DescriptorContext, ObjectXml,
    attribute::{attribute_body, bool_prop, localized_prop, string_prop},
    brace::Brace,
    common::crlf_strings,
    export::{ExportContext, NameIndex, write_document},
    objects::parts::compatibility,
    types::{form_uuid, metadata_ref, typed_value},
    xml::{Element, MetadataXml},
};

const EARLY_GENERATED: [&str; 7] = [
    "Manager", "RecordSet", "Record", "RecordKey", "Object", "Ref", "List",
];

pub(crate) fn compile_table(
    object: &ObjectXml<'_>,
    root: &Element,
    context: &DescriptorContext,
) -> Result<Brace> {
    let identity = uuid(&object.uuid)?;
    let owner = context.index.objects_by_uuid.get(&identity)
        .and_then(|name| name.strip_prefix("ExternalDataSource."))
        .and_then(|name| name.split_once(".Table."))
        .filter(|(_, table)| table == &object.name)
        .map(|(owner, _)| owner)
        .ok_or_else(|| anyhow!("Table {} is not in an ExternalDataSource", object.name))?;
    let parent = context.index.objects.get(&format!("ExternalDataSource.{owner}"))
        .ok_or_else(|| anyhow!("Table owner {owner} is missing"))?;
    let parent_xml = MetadataXml::parse(&std::fs::read(&parent.path)?)?;
    let references = required(parent_xml.object()?, "ChildObjects")?;
    if references.children_named("Table").filter(|child| child.text == object.name).count() != 1 {
        bail!("ExternalDataSource {owner} must list Table {} exactly once", object.name);
    }
    let head = Header::of(object)?;
    let props = object.properties()?;
    let internal = required(object.element, "InternalInfo")?;
    let mut ids = BTreeSet::from([identity]);
    let generated = |category: &str, ids: &mut BTreeSet<String>| -> Result<[Brace; 2]> {
        let expected = format!("ExternalDataSourceTable{category}.{owner}.{}", object.name);
        let mut matches = internal.children_named("GeneratedType")
            .filter(|node| node.attr("category") == Some(category));
        let entry = matches.next().ok_or_else(|| anyhow!("Table needs generated {category}"))?;
        if entry.attr("name") != Some(&expected) || matches.next().is_some() {
            bail!("Table generated {category} is not unique or does not match {expected}");
        }
        let ty = uuid(&required(entry, "TypeId")?.text)?;
        let value = uuid(&required(entry, "ValueId")?.text)?;
        if !ids.insert(ty.clone()) || !ids.insert(value.clone()) {
            bail!("Table repeats a generated identity");
        }
        Ok([Brace::uuid(&ty), Brace::uuid(&value)])
    };
    let flag = |name| bool_prop(props, name);
    let code = |name, codes: &[(&str, i64)]| -> Result<Brace> {
        let value = object.prop_text(name)?;
        codes.iter().find(|(candidate, _)| *candidate == value)
            .map(|(_, code)| Brace::num(*code))
            .ok_or_else(|| anyhow!("unsupported ExternalDataSource Table {name}={value}"))
    };
    let field_reference = |value: &str| -> Result<Brace> {
        if !value.starts_with(&format!("ExternalDataSource.{owner}.Table.{}.Field.", object.name)) {
            bail!("Table {} does not own field {value}", object.name);
        }
        metadata_ref(value, context)
    };
    let field_uuid = |name| -> Result<Brace> {
        let value = object.prop_text(name)?;
        if !value.is_empty() {
            field_reference(value)?;
        }
        Ok(Brace::uuid(&form_uuid(value, context)?))
    };
    let form = |name| -> Result<Brace> {
        Ok(Brace::uuid(&form_uuid(object.prop_text(name)?, context)?))
    };
    let localized = |name| localized_prop(props, name);
    let refs = |property, encode: &dyn Fn(&str) -> Result<Brace>| -> Result<Brace> {
        let container = required(props, property)?;
        let mut items = vec![Brace::num(0), Brace::num(container.children.len() as i64)];
        for child in &container.children {
            items.push(encode(&child.text)?);
        }
        Ok(Brace::List(items))
    };
    let zero = || Brace::num(0);
    let empty_lock_list = || brace_list![Brace::num(1), brace_list![zero(), zero()]];
    let table_kind = object.prop_text("TableType")?;
    if table_kind != "Table" {
        bail!("unsupported ExternalDataSource Table TableType={table_kind}");
    }
    let input = required(props, "InputByString")?;
    let mut input_fields = vec![zero(), Brace::num(i64::try_from(input.children.len())?)];
    for field in &input.children {
        if field.name != "Field" || !field.children.is_empty() {
            bail!("unsupported ExternalDataSource Table InputByString child {}", field.name);
        }
        field_reference(&field.text)?;
        let id = form_uuid(&field.text, context)?;
        input_fields.push(brace_list![
            Brace::str("#"),
            Brace::uuid(EDS_TABLE_INPUT_FIELD_REF),
            brace_list![zero(), Brace::uuid(&id)],
        ]);
    }
    let input_by_string = brace_list![Brace::num(1), Brace::List(input_fields)];
    let mut record = vec![
        Brace::num(11),
        brace_list![zero(), head.to_brace()],
    ];
    for category in EARLY_GENERATED {
        record.extend(generated(category, &mut ids)?);
    }
    record.extend([
        code("TableDataType", &[("ObjectData", 0), ("NonobjectData", 1)])?,
        string_prop(props, "NameInDataSource"),
        refs("KeyFields", &field_reference)?,
        field_uuid("PresentationField")?,
        zero(), // Slot 20 is zero in the native field-table layout.
        flag("UseStandardCommands")?,
        flag("QuickChoice")?,
        form("DefaultObjectForm")?,
        form("DefaultRecordForm")?,
        form("DefaultListForm")?,
        form("DefaultChoiceForm")?,
        localized("ObjectPresentation"),
        localized("ExtendedObjectPresentation"),
        localized("ListPresentation"),
        localized("ExtendedListPresentation"),
        localized("Explanation"),
        brace_list![zero(), brace_list![zero()]], // Older empty characteristics metadata
        input_by_string,
        localized("RecordPresentation"),
        localized("ExtendedRecordPresentation"),
    ]);
    record.extend(generated("RecordManager", &mut ids)?);
    record.extend([
        field_uuid("ParentField")?,
        typed_value(props.child("UnfilledParentValue"), context)?,
        code("CreateOnInput", &[("Auto", 0), ("DontUse", 1), ("Use", 2)])?,
        brace_list![
            code("SearchStringModeOnInputByString", &[("Begin", 1), ("AnyPart", 2)])?,
            Brace::num(2),
            code("ChoiceDataGetModeOnInputByString", &[("Directly", 0), ("Background", 1)])?,
        ],
        code("ChoiceHistoryOnInput", &[("Auto", 0), ("DontUse", 1)])?,
        flag("IncludeHelpInContents")?,
        brace_list![zero(), Brace::str(""), Brace::str(""), brace_list![zero(), zero(), zero()]],
        flag("ReadOnly")?,
        code("TransactionsIsolationLevel", &[
            ("Auto", 0), ("ReadUncommitted", 1), ("ReadCommitted", 2),
            ("RepeatableRead", 3), ("Serializable", 4),
        ])?,
        field_uuid("DataVersionField")?,
        code("EditType", &[("InList", 0), ("InDialog", 1), ("BothWays", 2)])?,
        refs("BasedOn", &|value| metadata_ref(value, context))?,
        empty_lock_list(), // DataLockFields: empty
        code("DataLockControlMode", &[("Automatic", 0), ("Managed", 1)])?,
    ]);
    debug_assert_eq!(record.len(), 52);
    let mut fields = vec![Brace::uuid(EDS_TABLE_FIELDS_COLL), zero()];
    for field in &required(object.element, "ChildObjects")?.children {
        if field.name != "Field" {
            bail!("unsupported ExternalDataSource Table child {}", field.name);
        }
        let head = Header::of_child(field)?;
        let field_id = uuid(&head.uuid)?;
        if !ids.insert(field_id.clone()) {
            bail!("Table Field {} repeats a descriptor identity", head.name);
        }
        let props = required(field, "Properties")?;
        fields.push(brace_list![brace_list![
            Brace::num(1),
            attribute_body(&field_id, props, context)?,
            string_prop(props, "NameInDataSource"),
            bool_prop(props, "ReadOnly")?,
            bool_prop(props, "AllowNull")?,
        ], zero()]);
    }
    fields[1] = Brace::num((fields.len() - 2) as i64);
    let mut result = brace_list![
        Brace::num(1), Brace::List(record), Brace::num(4),
        brace_list![Brace::uuid(EDS_TABLE_COMMANDS_COLL), zero()],
        brace_list![Brace::uuid(EDS_TABLE_TEMPLATES_COLL), zero()],
        brace_list![Brace::uuid(EDS_TABLE_FORMS_COLL), zero()],
        Brace::List(fields),
    ];
    crlf_strings(&mut result);

    // Refuse rather than ignore source not representable by this measured layout.
    // In particular expressions, Characteristics, lock lists and unfamiliar
    // Field options must not be silently replaced by empty values.
    let parsed = decode_table(&result, &ExportContext {
        names: NameIndex::from_index_without_predefined(&context.index),
        version: context.version.clone(),
        compat: compatibility(context),
    })?;
    let serialized = write_document(&parsed, &context.version);
    let document = MetadataXml::parse(serialized.as_bytes())?;
    check_source(object.element, &root.namespaces, document.object()?, &document.root.namespaces, "Table")?;
    Ok(result)
}

fn required<'a>(element: &'a Element, name: &str) -> Result<&'a Element> {
    element.child(name).ok_or_else(|| anyhow!("{} has no <{name}>", element.name))
}

fn check_source(
    input: &Element,
    input_namespaces: &[(String, String)],
    output: &Element,
    output_namespaces: &[(String, String)],
    path: &str,
) -> Result<()> {
    let scoped = |parent: &[(String, String)], current: &Element| {
        let mut result = parent.to_vec();
        result.extend_from_slice(&current.namespaces);
        result
    };
    let input_namespaces = scoped(input_namespaces, input);
    let output_namespaces = scoped(output_namespaces, output);
    // Whitespace between child elements is not data; in leaf strings preserve
    // all content, including whitespace. Generated identities, and every field
    // and property, are compared on their own path.
    let text_equal = if !input.children.is_empty() || !output.children.is_empty() {
        input.text.trim() == output.text.trim()
    } else {
        input.text == output.text
    };
    fn namespace<'a>(ns: &'a [(String, String)], prefix: &str) -> Option<&'a str> {
        ns.iter().rev().find(|(name, _)| name == prefix).map(|(_, uri)| uri.as_str())
    }
    if input.name != output.name
        || namespace(&input_namespaces, &input.prefix) != namespace(&output_namespaces, &output.prefix)
        || !text_equal || input.attrs != output.attrs
        || input.children.len() != output.children.len()
    {
        bail!("ExternalDataSource source differs after decoding {path} ({} vs {})", input.name, output.name);
    }
    for (a, b) in input.children.iter().zip(&output.children) {
        let path = format!("{path}/{}", a.name);
        check_source(a, &input_namespaces, b, &output_namespaces, &path)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metadata_model::{compile_descriptor, brace::parse_row};
    use std::{fs, path::{Path, PathBuf}};

    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn native_field_table_links_and_checks_ownership() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("ibcmd-eds-table-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&dir)?;
        let temp = Scratch(dir);
        let root = temp.0.as_path();
        let owner = root.join("ExternalDataSources/Source435.xml");
        let table_path = root.join("ExternalDataSources/Source435/Tables/ProbeTable.xml");
        fs::create_dir_all(table_path.parent().unwrap())?;
        let root_xml = crate::metadata_model::external_data_source::generated::external_data_source(
            "2.20", "Managed", [0, 1, 2],
        ).replace("<ChildObjects/>", "<ChildObjects><Table>ProbeTable</Table></ChildObjects>");
        fs::write(&owner, &root_xml)?;
        let identity = "43500000-0000-4000-8000-000000000070";
        let field = "43500000-0000-4000-8000-000000000099";
        let include = r#"xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xmlns:xs="http://www.w3.org/2001/XMLSchema""#;
        let generated = ["Manager", "Object", "Ref", "List", "Record", "RecordSet", "RecordKey", "RecordManager"]
            .iter().enumerate().map(|(i, name)| {
                let v = 2 * i + 80;
                format!(r#"<xr:GeneratedType name="ExternalDataSourceTable{name}.Source435.ProbeTable" category="{name}"><xr:TypeId>43500000-0000-4000-8000-0000000000{v:02}</xr:TypeId><xr:ValueId>43500000-0000-4000-8000-0000000000{:02}</xr:ValueId></xr:GeneratedType>"#, v + 1)
            }).collect::<String>();
        let table = crate::metadata_model::external_data_source::generated::document(
            "2.20",
            &format!(r#"<Table uuid="{identity}"><InternalInfo>{generated}</InternalInfo>
                <Properties><Name>ProbeTable</Name><Synonym/><Comment/><TableType>Table</TableType>
                <NameInDataSource>sample_table</NameInDataSource><ExpressionInDataSource/><TableDataType>NonobjectData</TableDataType>
                <KeyFields><xr:Field>ExternalDataSource.Source435.Table.ProbeTable.Field.ProbeId</xr:Field></KeyFields>
                <PresentationField/><ParentField/><UnfilledParentValue xsi:nil="true"/><Characteristics/>
                <UseStandardCommands>false</UseStandardCommands><QuickChoice>false</QuickChoice><InputByString/><CreateOnInput>Auto</CreateOnInput>
                <SearchStringModeOnInputByString>Begin</SearchStringModeOnInputByString><ChoiceDataGetModeOnInputByString>Directly</ChoiceDataGetModeOnInputByString>
                <ChoiceHistoryOnInput>Auto</ChoiceHistoryOnInput><DefaultObjectForm/><DefaultRecordForm/><DefaultListForm/><DefaultChoiceForm/>
                <ObjectPresentation/><ExtendedObjectPresentation/><RecordPresentation/><ExtendedRecordPresentation/><ListPresentation/>
                <ExtendedListPresentation/><Explanation/><IncludeHelpInContents>false</IncludeHelpInContents><ReadOnly>true</ReadOnly>
                <TransactionsIsolationLevel>ReadUncommitted</TransactionsIsolationLevel><DataVersionField/><EditType>InDialog</EditType>
                <BasedOn/><DataLockFields/><DataLockControlMode>Managed</DataLockControlMode></Properties>
                <ChildObjects><Field uuid="{field}"><Properties><Name>ProbeId</Name><Synonym/><Comment/>
                <Type><v8:Type>xs:boolean</v8:Type></Type><PasswordMode>false</PasswordMode><Format/><EditFormat/><ToolTip/>
                <MarkNegatives>false</MarkNegatives><Mask/><MultiLine>false</MultiLine><ExtendedEdit>false</ExtendedEdit>
                <MinValue xsi:nil="true"/><MaxValue xsi:nil="true"/><FillFromFillingValue>false</FillFromFillingValue>
                <FillValue xsi:nil="true"/><FillChecking>DontCheck</FillChecking><ChoiceParameterLinks/><ChoiceParameters/>
                <QuickChoice>Auto</QuickChoice><CreateOnInput>Auto</CreateOnInput><ChoiceHistoryOnInput>Auto</ChoiceHistoryOnInput><ChoiceForm/>
                <NameInDataSource>sample_id</NameInDataSource><ReadOnly>false</ReadOnly><AllowNull>false</AllowNull>
                </Properties></Field></ChildObjects></Table>"#),
        ).replace("<MetaDataObject ", &format!("<MetaDataObject {include} "));
        fs::write(&table_path, &table)?;
        let context = DescriptorContext::new(root, "2.20")?;
        let outer = parse_row(&compile_descriptor("ExternalDataSource", &owner, root_xml.as_bytes(), &context)?)?;
        assert_eq!(outer.at(&[5, 2]).and_then(Brace::as_atom), Some(identity));
        let row = parse_row(&compile_descriptor("Table", &table_path, table.as_bytes(), &context)?)?;
        assert_eq!(row.at(&[1, 18, 2, 2, 1]).and_then(Brace::as_atom), Some(field));
        assert_eq!(row.at(&[6, 1]).and_then(Brace::as_atom), Some("1"));
        assert_eq!(row.at(&[1, 16]).and_then(Brace::as_atom), Some("1"));
        assert_eq!(row.at(&[1, 33, 1, 1]).and_then(Brace::as_atom), Some("0"));
        let object_table = table
            .replace("<TableDataType>NonobjectData</TableDataType>", "<TableDataType>ObjectData</TableDataType>")
            .replace("<InputByString/>", "<InputByString><xr:Field>ExternalDataSource.Source435.Table.ProbeTable.Field.ProbeId</xr:Field></InputByString>");
        let object_row = parse_row(&compile_descriptor("Table", &table_path, object_table.as_bytes(), &context)?)?;
        assert_eq!(object_row.at(&[1, 16]).and_then(Brace::as_atom), Some("0"));
        assert_eq!(object_row.at(&[1, 20]).and_then(Brace::as_atom), Some("0"));
        assert_eq!(object_row.at(&[1, 33, 1, 1]).and_then(Brace::as_atom), Some("1"));
        assert_eq!(object_row.at(&[1, 33, 1, 2, 2, 1]).and_then(Brace::as_atom), Some(field));
        for malformed in [
            table.replace("<TableType>Table</TableType>", "<TableType>Query</TableType>"),
            table.replace("<InputByString/>", "<InputByString><Unknown/></InputByString>"),
            table.replace("<KeyFields>", "<KeyFields xmlns:xr=\"urn:wrong-readable\">"),
        ] {
            assert!(compile_descriptor("Table", &table_path, malformed.as_bytes(), &context).is_err());
        }
        let missing_table = root_xml.replace("<Table>ProbeTable</Table>", "<Table>Unknown</Table>");
        assert!(compile_descriptor("ExternalDataSource", Path::new("Source435.xml"), missing_table.as_bytes(), &context).is_err());
        Ok(())
    }
}
