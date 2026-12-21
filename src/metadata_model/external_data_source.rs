//! ExternalDataSource and its separately stored table rows. The canonical
//! XML adapter admits namespaces/identities; the schema owns physical slots.

use std::collections::BTreeSet;

use anyhow::{Result, anyhow, bail};
use ibcmd_core::artifact::ProfileId;
use ibcmd_core::diagnostic::ObjectPath;
use ibcmd_core::identity::ObjectUuid;
use ibcmd_schema::external_data_source as schema;
use ibcmd_xml::{
    XmlReader,
    metadata::{MetadataEnvelope, decode_table_external_data_source},
};

use super::brace::{Brace, parse_row};
#[cfg(test)]
use super::brace::NIL_UUID;
use super::common::Header;
use super::export::values::{
    Owner, attribute_header, attribute_properties, bool_text, code_text, header, header_elements,
    localized_element, reference_name, value_element,
};
use super::export::{
    Build, ExportContext, GeneratedTypeName, ObjectNames, atom, el, item, leaf, list, number,
    short, string, write_document, xml_text,
};
use super::xml::Element;
use super::{DescriptorContext, ObjectXml};
use crate::brace_list;

#[derive(Debug)]
struct Record {
    head: Header,
    generated: [(String, String); 3],
    lock_mode: i64,
    table_uuids: Vec<String>,
}

/// Exact original source admission precedes the legacy local-name DOM.
pub(crate) fn validate_source(xml: &[u8], version: &str) -> Result<MetadataEnvelope> {
    let document = XmlReader::from_slice(xml)?;
    Ok(decode_table_external_data_source(
        &document,
        ProfileId::parse(&format!("xml-{version}"))?,
        ObjectPath::root(),
    )?)
}

fn uuid(value: &str) -> Result<String> {
    let parsed = ObjectUuid::parse(value)?;
    if parsed.as_bytes().iter().all(|byte| *byte == 0) {
        bail!("ExternalDataSource identity is nil");
    }
    Ok(parsed.to_string())
}

pub(crate) fn compile(object: &ObjectXml<'_>, context: &DescriptorContext) -> Result<Brace> {
    // Decoded host-owned DOMs have the established writer's own bindings.
    // Original source compilation instead retains its admitted envelope and
    // calls compile_admitted directly, without losing inherited namespaces.
    let bytes = write_document(object.element, &context.version);
    let document = XmlReader::from_slice(bytes.as_bytes())?;
    let canonical = decode_table_external_data_source(
        &document,
        ProfileId::parse(&format!("xml-{}", context.version))?,
        ObjectPath::root(),
    )?;
    compile_admitted(object, &canonical, context)
}

/// Encode the same canonical envelope admitted from the original source.
/// Prefix bindings belong to that envelope, not the local-name object subtree.
pub(crate) fn compile_admitted(
    object: &ObjectXml<'_>,
    canonical: &MetadataEnvelope,
    context: &DescriptorContext,
) -> Result<Brace> {
    let head = Header::of(object)?;
    if head.uuid != canonical.root().identity().uuid().to_string() || head.name != object.name {
        bail!("ExternalDataSource descriptor identity differs");
    }
    let mut generated: [(String, String); 3] = Default::default();
    for (ordinal, category) in schema::GENERATED_CATEGORIES.iter().enumerate() {
        let item = canonical
            .root()
            .generated_types()
            .iter()
            .find(|item| item.kind().as_str() == category.category)
            .ok_or_else(|| anyhow!("ExternalDataSource missing generated category"))?;
        generated[ordinal] = (
            item.uuid().to_string(),
            item.value_id()
                .ok_or_else(|| anyhow!("ExternalDataSource missing generated ValueId"))?
                .to_string(),
        );
    }
    let properties = object.properties()?;
    let lock_mode = schema::data_lock_code(
        properties
            .child_text("DataLockControlMode")
            .unwrap_or_default(),
    )
    .ok_or_else(|| anyhow!("ExternalDataSource unknown DataLockControlMode"))?;
    let mut table_uuids = Vec::new();
    let mut seen = BTreeSet::new();
    if let Some(children) = object.child_objects() {
        for child in children.children_named("Table") {
            let name = format!("ExternalDataSource.{}.Table.{}", head.name, child.text);
            let id = uuid(
                context.index.uuid_of(&name)
                    .ok_or_else(|| anyhow!("no source descriptor for {name}"))?,
            )?;
            if !seen.insert(id.clone()) {
                bail!("ExternalDataSource has more than one Table named by {id}");
            }
            table_uuids.push(id);
        }
    }
    Ok(Record { head, generated, lock_mode, table_uuids }.to_brace())
}

impl Record {
    fn to_brace(&self) -> Brace {
        let mut body = vec![
            Brace::atom(schema::RECORD_CODE),
            brace_list![Brace::num(0), self.head.to_brace()],
        ];
        for (type_id, value_id) in &self.generated {
            body.push(Brace::uuid(type_id));
            body.push(Brace::uuid(value_id));
        }
        body.push(Brace::num(0));
        body.push(Brace::num(self.lock_mode));
        let mut outer = vec![Brace::num(1), Brace::List(body), Brace::num(3)];
        for id in schema::EMPTY_COLLECTIONS {
            let members = if id == EDS_TABLES_COLL { self.table_uuids.as_slice() } else { &[] };
            let mut coll = vec![Brace::uuid(id), Brace::num(members.len() as i64)];
            coll.extend(members.iter().map(|member| Brace::uuid(member)));
            outer.push(Brace::List(coll));
        }
        Brace::List(outer)
    }

    fn from_brace(row: &Brace) -> Result<Self> {
        let outer = list(row)?;
        if outer.len() != schema::OUTER_ARITY || atom(&outer[0])? != "1" || atom(&outer[2])? != "3"
        {
            bail!("ExternalDataSource invalid outer layout");
        }
        let body = list(&outer[1])?;
        if body.len() != schema::BODY_ARITY
            || atom(&body[0])? != schema::RECORD_CODE
            || atom(&body[8])? != "0"
        {
            bail!("ExternalDataSource invalid body layout");
        }
        let identity = list(&body[1])?;
        if identity.len() != 2 || atom(&identity[0])? != "0" {
            bail!("ExternalDataSource invalid identity wrapper");
        }
        let stored_head = list(&identity[1])?;
        let decoded_head = header(&identity[1])?;
        let own_identity = list(&stored_head[1])?;
        let tail_invalid = match stored_head.len() {
            5 => false,
            6 => stored_head[5].as_atom() != Some("0"),
            9 => {
                [5, 6, 8]
                    .iter()
                    .any(|slot| stored_head[*slot].as_atom() != Some("0"))
                    || atom(&stored_head[7])? != "00000000-0000-0000-0000-000000000000"
            }
            _ => true,
        };
        if own_identity.len() != 3
            || !matches!(atom(&own_identity[0])?, "0" | "1")
            || atom(&own_identity[1])? != "0"
            || tail_invalid
        {
            bail!("ExternalDataSource invalid header identity/tail");
        }
        uuid(&decoded_head.uuid)?;
        if decoded_head.name.is_empty() {
            bail!("ExternalDataSource empty name");
        }
        let [name, synonym, comment] = header_elements(&decoded_head)?;
        let properties = el("Properties").child(name).child(synonym).child(comment);
        let head = Header::from_properties(&decoded_head.uuid, &properties);
        let mut languages = BTreeSet::new();
        if head
            .synonym
            .iter()
            .any(|(language, _)| language.is_empty() || !languages.insert(language))
        {
            bail!("ExternalDataSource invalid synonym languages");
        }
        let mut generated: [(String, String); 3] = Default::default();
        let mut seen = BTreeSet::from([head.uuid.clone()]);
        for (index, category) in schema::GENERATED_CATEGORIES.iter().enumerate() {
            let type_id = uuid(atom(&body[category.type_slot])?)?;
            let value_id = uuid(atom(&body[category.value_slot])?)?;
            if !seen.insert(type_id.clone()) || !seen.insert(value_id.clone()) {
                bail!("ExternalDataSource duplicate generated identity");
            }
            generated[index] = (type_id, value_id);
        }
        let mode = schema::data_lock_name(atom(&body[9])?)
            .ok_or_else(|| anyhow!("ExternalDataSource unknown lock mode"))?;
        let lock_mode = schema::data_lock_code(mode).expect("schema inverse");
        let mut table_uuids = Vec::new();
        for (collection, expected) in outer[3..].iter().zip(schema::EMPTY_COLLECTIONS) {
            let fields = list(collection)?;
            if fields.len() < 2 || atom(&fields[0])? != expected {
                bail!("ExternalDataSource unexpected child collection");
            }
            let declared = number(&fields[1])? as usize;
            if fields.len() != 2 + declared {
                bail!("ExternalDataSource child collection count mismatch");
            }
            if expected == EDS_TABLES_COLL {
                for u in &fields[2..] {
                    table_uuids.push(uuid(atom(u)?)?);
                }
            } else if declared != 0 {
                bail!("ExternalDataSource requires empty non-table collections");
            }
        }
        Ok(Self {
            head,
            generated,
            lock_mode,
            table_uuids,
        })
    }

    fn from_brace_empty(row: &Brace) -> Result<Self> {
        let record = Self::from_brace(row)?;
        if !record.table_uuids.is_empty() {
            bail!("ExternalDataSource requires the exact empty child collections");
        }
        Ok(record)
    }

    fn element(&self, names: Option<&super::export::NameIndex>) -> Result<Element> {
        let mut internal = el("InternalInfo");
        for (category, (type_id, value_id)) in
            schema::GENERATED_CATEGORIES.iter().zip(&self.generated)
        {
            internal.children.push(
                el("xr:GeneratedType")
                    .attr("name", schema::generated_name(*category, &self.head.name))
                    .attr("category", category.category)
                    .child(leaf("xr:TypeId", type_id))
                    .child(leaf("xr:ValueId", value_id)),
            );
        }
        let header_tree = self.head.to_brace();
        let head = header(&header_tree).expect("validated header");
        let fields = header_elements(&head).expect("validated localized string");
        let mut children = el("ChildObjects");
        if !self.table_uuids.is_empty() {
            let names = names.ok_or_else(|| anyhow!("ExternalDataSource tables require names"))?;
            let prefix = format!("{}.{}.Table.", schema::KIND, self.head.name);
            for table_uuid in &self.table_uuids {
                let full = names
                    .name(table_uuid)
                    .ok_or_else(|| anyhow!("no name for Table {table_uuid}"))?;
                let short_name = full
                    .strip_prefix(&prefix)
                    .ok_or_else(|| anyhow!("Table {full} is not owned by {}", self.head.name))?;
                children.children.push(leaf("Table", short_name));
            }
        }
        Ok(el(schema::KIND)
            .attr("uuid", &self.head.uuid)
            .child(internal)
            .child(el("Properties").children(fields).child(leaf(
                "DataLockControlMode",
                schema::data_lock_name(&self.lock_mode.to_string()).expect("validated mode"),
            )))
            .child(children))
    }
}

pub(crate) fn decode(row: &Brace) -> Result<Element> {
    Record::from_brace_empty(row)?.element(None)
}

pub(crate) fn decode_with_context(row: &Brace, context: &ExportContext) -> Result<Element> {
    Record::from_brace(row)?.element(Some(&context.names))
}

#[path = "external_data_source_table_writer.rs"]
mod table_writer;
pub(crate) use table_writer::compile_table;

const EDS_TABLES_COLL: &str = "e3403acd-1c95-421b-87e4-4dfa29d38b52";
const EDS_TABLE_FIELDS_COLL: &str = "c7075688-01c1-41ba-bd1c-1023c8189079";
const EDS_TABLE_INPUT_FIELD_REF: &str = "60ea359f-3a6e-48bb-8e71-d2a457572918";
const EDS_TABLE_FORMS_COLL: &str = "5bb6f09e-5d80-41f6-8070-9faa4d15b69b";
const EDS_TABLE_TEMPLATES_COLL: &str = "3daea016-69b7-4ed4-9453-127911372fe6";
const EDS_TABLE_COMMANDS_COLL: &str = "17816ebc-4068-496e-adc4-8879945a832f";

/// Only directly declared table UUIDs of an ExternalDataSource descriptor.
pub(crate) fn command_table_members(body: &[u8]) -> Result<(String, String, Vec<String>)> {
    let decoded = Record::from_brace(&parse_row(body)?)?;
    Ok((decoded.head.uuid, decoded.head.name, decoded.table_uuids))
}

/// The physical identity and UseStandardCommands of a measured Table row.
pub(crate) fn command_table_header(body: &[u8]) -> Result<(String, String, bool)> {
    let tree = parse_row(body)?;
    let root = list(&tree)?;
    let rec = list(item(root, 1)?)?;
    if atom(item(rec, 0)?)? != "11"
        || atom(item(rec, 20)?)? != "0"
        || !matches!(atom(item(rec, 16)?)?, "0" | "1")
    {
        bail!("not a measured ExternalDataSource Table command owner");
    }
    let head = header(item(list(item(rec, 1)?)?, 1)?)?;
    Ok((head.uuid, head.name, bool_text(item(rec, 21)?)? == "true"))
}

pub(crate) fn table_names(row: &Brace, owner: &str) -> Result<ObjectNames> {
    let root = list(row)?;
    let owner_rec = list(item(root, 1)?)?;
    if atom(item(owner_rec, 0)?)? != "11" {
        bail!("not an ExternalDataSource Table record: {}", short(row));
    }
    let head = header(item(list(item(owner_rec, 1)?)?, 1)?)?;
    let eds_name = owner
        .strip_prefix("ExternalDataSource.")
        .unwrap_or(owner);
    let full_name = format!("{owner}.Table.{}", head.name);
    let mut types = Vec::new();
    let type_slots = [
        ("Manager", 2usize),
        ("Object", 10),
        ("Ref", 12),
        ("List", 14),
        ("Record", 6),
        ("RecordSet", 4),
        ("RecordKey", 8),
        ("RecordManager", 36),
    ];
    for (category, slot) in type_slots {
        types.push(GeneratedTypeName {
            name: format!("ExternalDataSourceTable{category}.{eds_name}.{}", head.name),
            category: category.to_string(),
            type_id: atom(item(owner_rec, slot)?)?.to_string(),
            value_id: atom(item(owner_rec, slot + 1)?)?.to_string(),
        });
    }
    let mut children = Vec::new();
    let count = number(item(root, 2)?)? as usize;
    for coll in root.iter().skip(3).take(count) {
        let fields = list(coll)?;
        if atom(item(fields, 0)?)? == EDS_TABLE_FIELDS_COLL {
            let n = number(item(fields, 1)?)? as usize;
            for entry in fields.iter().skip(2).take(n) {
                let rec = list(item(list(entry)?, 0)?)?;
                let fhead = attribute_header(item(rec, 1)?)?;
                children.push((format!("{full_name}.Field.{}", fhead.name), fhead.uuid));
            }
        }
    }
    Ok(ObjectNames {
        uuid: head.uuid,
        full_name,
        children,
        types,
    })
}

/// A table's ordered input-search fields are in the counted collection at
/// slot 33, separate from its key fields.
fn decode_table_input_by_string(
    node: &Brace,
    owner: &str,
    context: &ExportContext,
) -> Result<Element> {
    let [present, contents] = list(node)? else {
        bail!("bad ExternalDataSource Table InputByString wrapper");
    };
    let [layout, count, entries @ ..] = list(contents)? else {
        bail!("no ExternalDataSource Table InputByString count");
    };
    if atom(present)? != "1"
        || atom(layout)? != "0"
        || usize::try_from(number(count)?)? != entries.len()
    {
        bail!("unsupported ExternalDataSource Table InputByString collection");
    }
    let field_prefix = format!("{owner}.Field.");
    let mut input = el("InputByString");
    for item in entries {
        let [marker, kind, payload] = list(item)? else {
            bail!("bad ExternalDataSource Table InputByString reference");
        };
        let [scope, id] = list(payload)? else {
            bail!("bad ExternalDataSource Table InputByString field");
        };
        if string(marker)? != "#" || atom(kind)? != EDS_TABLE_INPUT_FIELD_REF || atom(scope)? != "0" {
            bail!("unsupported ExternalDataSource Table InputByString field reference");
        }
        let name = reference_name(atom(id)?, &context.names)?;
        if !name.starts_with(&field_prefix) {
            bail!("ExternalDataSource Table {owner} does not own input field {name}");
        }
        input.children.push(leaf("xr:Field", name));
    }
    Ok(input)
}

pub(crate) fn decode_table(row: &Brace, context: &ExportContext) -> Result<Element> {
    let root = list(row)?;
    let rec = list(item(root, 1)?)?;
    if atom(item(rec, 0)?)? != "11" {
        bail!("not an ExternalDataSource Table record: {}", short(row));
    }
    let head = header(item(list(item(rec, 1)?)?, 1)?)?;
    let full_name = context
        .names
        .name(&head.uuid)
        .ok_or_else(|| anyhow!("no name for Table {}", head.uuid))?
        .to_string();
    let eds_name = full_name
        .strip_prefix("ExternalDataSource.")
        .and_then(|rest| rest.split_once(".Table."))
        .map(|(e, _)| e)
        .ok_or_else(|| anyhow!("{full_name} is not an ExternalDataSource Table"))?;
    let owner = Owner {
        kind: "Table",
        full_name: &full_name,
    };

    let mut internal = el("InternalInfo");
    for (category, slot) in [
        ("Manager", 2usize),
        ("Object", 10),
        ("Ref", 12),
        ("List", 14),
        ("Record", 6),
        ("RecordSet", 4),
        ("RecordKey", 8),
        ("RecordManager", 36),
    ] {
        internal.children.push(
            el("xr:GeneratedType")
                .attr(
                    "name",
                    format!("ExternalDataSourceTable{category}.{eds_name}.{}", head.name),
                )
                .attr("category", category)
                .child(leaf("xr:TypeId", atom(item(rec, slot)?)?))
                .child(leaf("xr:ValueId", atom(item(rec, slot + 1)?)?)),
        );
    }

    let [name, synonym, comment] = header_elements(&head)?;
    let mut key_fields = el("KeyFields");
    {
        let kf = list(item(rec, 18)?)?;
        let n = number(item(kf, 1)?)? as usize;
        for entry in kf.iter().skip(2).take(n) {
            let payload = list(item(list(entry)?, 2)?)?;
            let target = atom(item(payload, 1)?)?;
            key_fields
                .children
                .push(leaf("xr:Field", reference_name(target, &context.names)?));
        }
    }
    // Slot 20 is zero for both native field-table data types. Slot 16 is
    // the data-type code, not the XML kind: native import rejects Query.
    if atom(item(rec, 20)?)? != "0" {
        bail!("unmeasured ExternalDataSource Table mode {}", short(item(rec, 20)?));
    }
    let data_type = code_text(item(rec, 16)?, &[("ObjectData", 0), ("NonobjectData", 1)])?;
    let expr = list(item(rec, 44)?)?;
    let modes = list(item(rec, 41)?)?;
    let input_by_string = decode_table_input_by_string(item(rec, 33)?, &full_name, context)?;
    let mut based_on = el("BasedOn");
    {
        let bo = list(item(rec, 49)?)?;
        let n = number(item(bo, 1)?)? as usize;
        for entry in bo.iter().skip(2).take(n) {
            let payload = list(item(list(entry)?, 2)?)?;
            let target = atom(item(payload, 1)?)?;
            based_on.children.push(
                leaf("xr:Item", reference_name(target, &context.names)?)
                    .attr("type", "xr:MDObjectRef"),
            );
        }
    }
    let ref_or_empty = |slot: usize| -> Result<String> {
        reference_name(atom(item(rec, slot)?)?, &context.names)
    };
    let properties = el("Properties")
        .child(name)
        .child(synonym)
        .child(comment)
        .child(leaf("TableType", "Table"))
        .child(leaf("NameInDataSource", xml_text(string(item(rec, 17)?)?)))
        .child(leaf(
            "ExpressionInDataSource",
            xml_text(string(item(expr, 1)?)?),
        ))
        .child(leaf("TableDataType", data_type))
        .child(key_fields)
        .child(leaf("PresentationField", ref_or_empty(19)?))
        .child(leaf("ParentField", ref_or_empty(38)?))
        .child(value_element(
            "UnfilledParentValue",
            item(rec, 39)?,
            &context.names,
        )?)
        .child(el("Characteristics"))
        .child(leaf("UseStandardCommands", bool_text(item(rec, 21)?)?))
        .child(leaf("QuickChoice", bool_text(item(rec, 22)?)?))
        .child(input_by_string)
        .child(leaf(
            "CreateOnInput",
            code_text(item(rec, 40)?, &[("Auto", 0), ("DontUse", 1), ("Use", 2)])?,
        ))
        .child(leaf(
            "SearchStringModeOnInputByString",
            code_text(item(modes, 0)?, &[("Begin", 1), ("AnyPart", 2)])?,
        ))
        .child(leaf(
            "ChoiceDataGetModeOnInputByString",
            code_text(item(modes, 2)?, &[("Directly", 0), ("Background", 1)])?,
        ))
        .child(leaf(
            "ChoiceHistoryOnInput",
            code_text(item(rec, 42)?, &[("Auto", 0), ("DontUse", 1)])?,
        ))
        .child(leaf("DefaultObjectForm", ref_or_empty(23)?))
        .child(leaf("DefaultRecordForm", ref_or_empty(24)?))
        .child(leaf("DefaultListForm", ref_or_empty(25)?))
        .child(leaf("DefaultChoiceForm", ref_or_empty(26)?))
        .child(localized_element("ObjectPresentation", item(rec, 27)?)?)
        .child(localized_element(
            "ExtendedObjectPresentation",
            item(rec, 28)?,
        )?)
        .child(localized_element("RecordPresentation", item(rec, 34)?)?)
        .child(localized_element(
            "ExtendedRecordPresentation",
            item(rec, 35)?,
        )?)
        .child(localized_element("ListPresentation", item(rec, 29)?)?)
        .child(localized_element(
            "ExtendedListPresentation",
            item(rec, 30)?,
        )?)
        .child(localized_element("Explanation", item(rec, 31)?)?)
        .child(leaf("IncludeHelpInContents", bool_text(item(rec, 43)?)?))
        .child(leaf("ReadOnly", bool_text(item(rec, 45)?)?))
        .child(leaf(
            "TransactionsIsolationLevel",
            code_text(
                item(rec, 46)?,
                &[
                    ("Auto", 0),
                    ("ReadUncommitted", 1),
                    ("ReadCommitted", 2),
                    ("RepeatableRead", 3),
                    ("Serializable", 4),
                ],
            )?,
        ))
        .child(leaf("DataVersionField", ref_or_empty(47)?))
        .child(leaf(
            "EditType",
            code_text(
                item(rec, 48)?,
                &[("InList", 0), ("InDialog", 1), ("BothWays", 2)],
            )?,
        ))
        .child(based_on)
        .child(el("DataLockFields"))
        .child(leaf(
            "DataLockControlMode",
            code_text(item(rec, 51)?, &[("Automatic", 0), ("Managed", 1)])?,
        ));

    let mut children = el("ChildObjects");
    let count = number(item(root, 2)?)? as usize;
    for coll in root.iter().skip(3).take(count) {
        let fields = list(coll)?;
        let class = atom(item(fields, 0)?)?;
        let n = number(item(fields, 1)?)? as usize;
        match class {
            EDS_TABLE_FIELDS_COLL => {
                for entry in fields.iter().skip(2).take(n) {
                    let f_rec = list(item(list(entry)?, 0)?)?;
                    let body = item(f_rec, 1)?;
                    let fhead = attribute_header(body)?;
                    let tail = vec![
                        leaf("NameInDataSource", xml_text(string(item(f_rec, 2)?)?)),
                        leaf("ReadOnly", bool_text(item(f_rec, 3)?)?),
                        leaf("AllowNull", bool_text(item(f_rec, 4)?)?),
                    ];
                    let mut fprops = attribute_properties(body, true, tail, owner, context)?;
                    // EDS Field uses the generic record, but native XML does
                    // not publish the folders or link-by-type slots on this
                    // owner. Read the measured defaults only, never discard
                    // populated slots. ChoiceHistoryOnInput precedes ChoiceForm.
                    let attribute = list(body)?;
                    if atom(item(attribute, 10)?)? != "0"
                        || item(attribute, 15)? != &brace_list![Brace::num(3), Brace::num(0), Brace::num(0)]
                    {
                        bail!("ExternalDataSource Field uses an unsupported choice slot");
                    }
                    fprops.children.retain(|p| !matches!(p.name.as_str(), "ChoiceFoldersAndItems" | "LinkByType"));
                    let form = fprops.children.iter().position(|p| p.name == "ChoiceForm")
                        .ok_or_else(|| anyhow!("ExternalDataSource Field has no ChoiceForm"))?;
                    let history = fprops.children.iter().position(|p| p.name == "ChoiceHistoryOnInput")
                        .ok_or_else(|| anyhow!("ExternalDataSource Field has no ChoiceHistoryOnInput"))?;
                    fprops.children.swap(form, history);
                    children
                        .children
                        .push(el("Field").attr("uuid", fhead.uuid).child(fprops));
                }
            }
            EDS_TABLE_FORMS_COLL | EDS_TABLE_TEMPLATES_COLL => {
                let tag = if class == EDS_TABLE_FORMS_COLL {
                    "Form"
                } else {
                    "Template"
                };
                let prefix = format!("{full_name}.{tag}.");
                for entry in fields.iter().skip(2).take(n) {
                    let u = atom(entry)?;
                    let full = context
                        .names
                        .name(u)
                        .ok_or_else(|| anyhow!("no name for {tag} {u}"))?;
                    let short_name = full
                        .strip_prefix(&prefix)
                        .ok_or_else(|| anyhow!("{tag} {full} not owned by {full_name}"))?;
                    children.children.push(leaf(tag, short_name));
                }
            }
            EDS_TABLE_COMMANDS_COLL => {
                for entry in fields.iter().skip(2).take(n) {
                    let inner = item(list(item(list(entry)?, 0)?)?, 1)?;
                    let body = item(list(inner)?, 3)?;
                    children
                        .children
                        .push(super::objects::export::command(body, context)?);
                }
            }
            _ => {}
        }
    }

    Ok(el("Table")
        .attr("uuid", head.uuid)
        .child(internal)
        .child(properties)
        .child(children))
}

pub(crate) fn names(row: &Brace) -> Result<ObjectNames> {
    let record = Record::from_brace(row)?;
    Ok(ObjectNames {
        uuid: record.head.uuid.clone(),
        full_name: format!("{}.{}", schema::KIND, record.head.name),
        children: Vec::new(),
        types: schema::GENERATED_CATEGORIES
            .iter()
            .zip(&record.generated)
            .map(|(category, (type_id, value_id))| GeneratedTypeName {
                name: schema::generated_name(*category, &record.head.name),
                category: category.category.to_string(),
                type_id: type_id.clone(),
                value_id: value_id.clone(),
            })
            .collect(),
    })
}

pub(crate) fn parse(text: &str) -> Result<Brace> {
    crate::compiler::families::native::validate_descriptor_layout(
        text.as_bytes(),
        schema::MAX_VALUE_DEPTH,
    )?;
    let row = parse_row(text.as_bytes())?;
    Record::from_brace_empty(&row)?;
    Ok(row)
}

/// A complete, validated EDS never enters code2's SettingsStorage or
/// ScheduledJob classification. Unsupported recognized shapes return no kind.
pub(crate) fn source_family(
    text: &str,
    expected_uuid: &str,
) -> Option<(&'static str, &'static str)> {
    let row = parse(text).ok()?;
    let found = names(&row).ok()?;
    (found.uuid == expected_uuid).then_some((schema::KIND, schema::COLLECTION))
}

/// The exact object name and complete canonical XML, from one parsed row.
pub(crate) fn export_source(
    text: &str,
    expected_uuid: &str,
    version: &str,
) -> Result<(String, String)> {
    let row = parse(text)?;
    let record = Record::from_brace(&row)?;
    if record.head.uuid != expected_uuid {
        bail!("ExternalDataSource row identity differs");
    }
    let result = write_document(&record.element(None)?, version);
    validate_source(result.as_bytes(), version)?;
    Ok((record.head.name, result))
}

#[cfg(test)]
pub(crate) mod generated {
    use crate as product;
    include!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/common/eds_generated.rs"
    ));
}

#[cfg(test)]
mod tests {
    use super::super::brace::{serialize, serialize_row};
    use super::super::{compile_descriptor, index::ConfigIndex};
    use super::generated as fixture;
    use super::*;
    use crate::module_blob::MetadataSourceContext;
    use std::path::{Path, PathBuf};

    fn context(version: &str) -> DescriptorContext {
        DescriptorContext {
            root: PathBuf::from("."),
            index: ConfigIndex::default(),
            source: MetadataSourceContext::new(PathBuf::from(".")),
            version: version.into(),
        }
    }
    fn compile(xml: &str, version: &str) -> Result<Brace> {
        parse_row(&compile_descriptor(
            schema::KIND,
            Path::new("ExternalDataSources/Source435.xml"),
            xml.as_bytes(),
            &context(version),
        )?)
    }
    fn set(row: &mut Brace, path: &[usize], value: Brace) {
        let mut node = row;
        for slot in path {
            node = &mut node.as_list_mut().unwrap()[*slot];
        }
        *node = value;
    }

    #[test]
    fn inherited_and_scoped_namespace_aliases_keep_exact_descriptor_both_dialects() {
        for version in ["2.20", "2.21"] {
            let source = fixture::external_data_source(version, "Automatic", [2, 0, 1]);
            let descriptor = |xml: &str, dialect: &str| {
                compile_descriptor(
                    schema::KIND,
                    Path::new("ExternalDataSources/Source435.xml"),
                    xml.as_bytes(),
                    &context(dialect),
                )
            };
            let expected = descriptor(&source, version).unwrap();
            let readable = source
                .replace("xmlns:xr=", "xmlns:r=")
                .replace("<xr:", "<r:")
                .replace("</xr:", "</r:");
            let core = source
                .replace("xmlns:v8=", "xmlns:d=")
                .replace("<v8:", "<d:")
                .replace("</v8:", "</d:");
            let metadata = |xml: &str| {
                let mut alias = xml.replace("xmlns=", "xmlns:m=");
                for name in [
                    "MetaDataObject",
                    "ExternalDataSource",
                    "InternalInfo",
                    "Properties",
                    "Name",
                    "Synonym",
                    "Comment",
                    "DataLockControlMode",
                    "ChildObjects",
                ] {
                    alias = alias
                        .replace(&format!("<{name}"), &format!("<m:{name}"))
                        .replace(&format!("</{name}>"), &format!("</m:{name}>"));
                }
                alias
            };
            let aliases = metadata(
                &readable
                    .replace("xmlns:v8=", "xmlns:d=")
                    .replace("<v8:", "<d:")
                    .replace("</v8:", "</d:"),
            );
            let r = "xmlns:r=\"http://v8.1c.ru/8.3/xcf/readable\"";
            let d = "xmlns:d=\"http://v8.1c.ru/8.1/data/core\"";
            let stripped = aliases
                .replace(&format!(" {r}"), "")
                .replace(&format!(" {d}"), "");
            let object_scoped = stripped.replace(
                "<m:ExternalDataSource uuid=",
                &format!("<m:ExternalDataSource {r} {d} uuid="),
            );
            let container_scoped = stripped
                .replace("<m:InternalInfo>", &format!("<m:InternalInfo {r}>"))
                .replace("<m:Synonym>", &format!("<m:Synonym {d}>"));
            let shadowed = container_scoped.replace(
                "<m:MetaDataObject ",
                "<m:MetaDataObject xmlns:r=\"urn:wrong-outer-readable\" xmlns:d=\"urn:wrong-outer-core\" ",
            );
            for xml in [
                readable,
                core,
                metadata(&source),
                aliases,
                object_scoped,
                container_scoped.clone(),
                shadowed,
            ] {
                let actual = descriptor(&xml, version).unwrap();
                assert_eq!(actual, expected, "{version}: {xml}");
                let row = parse_row(&actual).unwrap();
                for (ordinal, (type_id, value_id)) in fixture::PAIRS.iter().enumerate() {
                    assert_eq!(
                        row.at(&[1, 2 + 2 * ordinal]).unwrap().as_atom(),
                        Some(*type_id)
                    );
                    assert_eq!(
                        row.at(&[1, 3 + 2 * ordinal]).unwrap().as_atom(),
                        Some(*value_id)
                    );
                }
                let (_, output) =
                    export_source(&serialize(&row), fixture::OBJECT_UUID, version).unwrap();
                assert_eq!(descriptor(&output, version).unwrap(), expected);
                let opposite = if version == "2.20" { "2.21" } else { "2.20" };
                assert!(descriptor(&xml, opposite).is_err());
            }
            for malformed in [
                container_scoped.replace(r, "xmlns:r=\"urn:foreign\""),
                container_scoped.replace(d, "xmlns:d=\"urn:foreign\""),
                container_scoped.replace("category=\"TablesManager\"", "category=\"Manager\""),
                container_scoped.replace("<r:TypeId>", "<r:TypeId unexpected=\"1\">"),
                container_scoped.replace(
                    "</m:Properties>",
                    "<m:Name>Duplicate</m:Name></m:Properties>",
                ),
            ] {
                assert!(
                    descriptor(&malformed, version).is_err(),
                    "{version}: {malformed}"
                );
            }
        }
    }

    #[test]
    fn generated_empty_family_round_trips_every_pair_and_enum_both_profiles() {
        for version in ["2.20", "2.21"] {
            for (mode, code) in [
                ("Automatic", "0"),
                ("Managed", "1"),
                ("AutomaticAndManaged", "2"),
            ] {
                let source = fixture::external_data_source(version, mode, [2, 0, 1]);
                let row = compile(&source, version).unwrap();
                assert_eq!(row.as_list().unwrap().len(), 6);
                assert_eq!(row.at(&[1, 9]).unwrap().as_atom(), Some(code));
                for (ordinal, (type_id, value_id)) in fixture::PAIRS.iter().enumerate() {
                    assert_eq!(
                        row.at(&[1, 2 + 2 * ordinal]).unwrap().as_atom(),
                        Some(*type_id)
                    );
                    assert_eq!(
                        row.at(&[1, 3 + 2 * ordinal]).unwrap().as_atom(),
                        Some(*value_id)
                    );
                }
                let indexed = super::super::export::object_names(schema::KIND, &row).unwrap();
                assert_eq!(indexed.types.len(), 3);
                assert_eq!(indexed.full_name, "ExternalDataSource.Source435");
                let (name, xml) =
                    export_source(&serialize(&row), fixture::OBJECT_UUID, version).unwrap();
                assert_eq!(name, fixture::NAME);
                assert_eq!(xml.matches("<xr:GeneratedType ").count(), 3);
                assert!(xml.contains("category=\"CubesManager\""));
                assert!(xml.contains("<ChildObjects/>"));
                assert!(xml.contains("line1\nquoted \"text\""));
                assert!(xml.starts_with('\u{feff}'));
                assert_eq!(compile(&xml, version).unwrap(), row);
                assert_eq!(
                    source_family(&serialize(&row), fixture::OBJECT_UUID),
                    Some((schema::KIND, schema::COLLECTION))
                );
                assert!(export_source(&serialize(&row), fixture::JOB_UUID, version).is_err());
            }
        }
    }

    #[test]
    fn original_xml_namespace_identity_presence_and_unknown_fields_are_not_lost() {
        let source = fixture::external_data_source("2.20", "Automatic", [0, 1, 2]);
        let variants = [
            source.replace("http://v8.1c.ru/8.3/MDClasses", "urn:foreign"),
            source.replace("http://v8.1c.ru/8.3/xcf/readable", "urn:foreign"),
            source.replace("http://v8.1c.ru/8.1/data/core", "urn:foreign"),
            source.replace("category=\"TablesManager\"", "category=\"Manager\""),
            source.replace(
                "ExternalDataSourceTablesManager.Source435",
                "ExternalDataSourceTablesManager.Other",
            ),
            source.replace(fixture::PAIRS[2].0, fixture::PAIRS[1].0),
            source.replace(fixture::PAIRS[2].1, fixture::PAIRS[1].1),
            source.replace(fixture::OBJECT_UUID, NIL_UUID),
            source.replace(fixture::PAIRS[0].0, NIL_UUID),
            source.replace(fixture::PAIRS[0].1, NIL_UUID),
            source.replace("<Comment>", "<Comment extra=\"lost\">"),
            source.replace(
                "<ChildObjects/>",
                "<ChildObjects><Table>Unknown</Table></ChildObjects>",
            ),
            source.replace("<ChildObjects/>", ""),
            source.replace("<DataLockControlMode>Automatic</DataLockControlMode>", ""),
            source.replace(
                "<DataLockControlMode>Automatic</DataLockControlMode>",
                "<DataLockControlMode>Foreign</DataLockControlMode>",
            ),
            source.replace("</Properties>", "<Future>lost</Future></Properties>"),
            source.replace("</Properties>", "<Name>Duplicate</Name></Properties>"),
            source.replace("<xr:TypeId>", "<xr:TypeId future=\"lost\">"),
        ];
        for (ordinal, xml) in variants.iter().enumerate() {
            assert!(
                compile(xml, "2.20").is_err(),
                "negative source case {ordinal}"
            );
        }
        assert!(
            compile(&source, "2.21").is_err(),
            "source dialect must match the requested profile"
        );
    }

    #[test]
    fn malformed_native_layout_never_promotes_or_exports_a_header_projection() {
        let valid = compile(
            &fixture::external_data_source("2.20", "Automatic", [0, 1, 2]),
            "2.20",
        )
        .unwrap();
        for (path, value) in [
            (vec![0], Brace::num(0)),
            (vec![2], Brace::num(2)),
            (vec![1, 0], Brace::num(3)),
            (vec![1, 8], Brace::num(1)),
            (vec![1, 9], Brace::num(3)),
            (vec![1, 1, 0], Brace::num(1)),
            (vec![1, 1, 1, 1, 0], Brace::num(2)),
            (vec![1, 1, 1, 5], Brace::num(1)),
            (
                vec![1, 1, 1, 3],
                brace_list![
                    Brace::num(2),
                    Brace::str("en"),
                    Brace::str("one"),
                    Brace::str("en"),
                    Brace::str("two")
                ],
            ),
            (vec![1, 2], Brace::str(fixture::PAIRS[0].0)),
            (vec![1, 7], Brace::uuid(fixture::PAIRS[0].1)),
            (vec![3, 0], Brace::uuid(fixture::OBJECT_UUID)),
            (vec![3, 1], Brace::num(1)),
        ] {
            let mut row = valid.clone();
            set(&mut row, &path, value);
            assert!(decode(&row).is_err(), "bad slot {path:?}");
            let text = serialize(&row);
            assert_eq!(source_family(&text, fixture::OBJECT_UUID), None);
            assert!(export_source(&text, fixture::OBJECT_UUID, "2.20").is_err());
        }
        let mut row = valid.clone();
        row.as_list_mut().unwrap().push(Brace::num(0));
        assert!(decode(&row).is_err());
        let mut trailing = serialize_row(&valid);
        trailing.extend_from_slice(b"{0}");
        assert!(parse(std::str::from_utf8(&trailing).unwrap()).is_err());
        let deep = format!("{}0{}", "{".repeat(4096), "}".repeat(4096));
        assert!(parse(&deep).is_err()); // canonical scanner refuses before recursive Brace allocation.
    }

    #[test]
    fn scheduled_job_shared_code_remains_a_different_layout() {
        let row = parse_row(
            &compile_descriptor(
                "ScheduledJob",
                Path::new("ScheduledJobs/Job435.xml"),
                fixture::scheduled_job("2.20").as_bytes(),
                &context("2.20"),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(row.as_list().unwrap().len(), 3);
        assert_eq!(row.at(&[1, 0]).unwrap().as_atom(), Some("2"));
        assert_eq!(row.at(&[1]).unwrap().as_list().unwrap().len(), 10);
        assert!(decode(&row).is_err());
        assert_eq!(source_family(&serialize(&row), fixture::JOB_UUID), None);
    }

    #[test]
    fn corrupt_localized_counts_return_errors_without_panicking() {
        let valid = compile(
            &fixture::external_data_source("2.20", "Automatic", [0, 1, 2]),
            "2.20",
        )
        .unwrap();
        for count in [
            "-1",
            "9223372036854775807",
            "9223372036854775808",
            "18446744073709551615",
        ] {
            let mut row = valid.clone();
            set(&mut row, &[1, 1, 1, 3], brace_list![Brace::atom(count)]);
            assert!(decode(&row).is_err(), "bad localized count {count}");
            assert!(names(&row).is_err(), "bad localized count {count}");
            let text = serialize(&row);
            assert_eq!(
                source_family(&text, fixture::OBJECT_UUID),
                None,
                "count {count}"
            );
            assert!(
                export_source(&text, fixture::OBJECT_UUID, "2.20").is_err(),
                "count {count}"
            );
        }
    }

    #[test]
    fn generated_configuration_retains_the_declared_eds_and_job_binary_families() {
        for version in ["2.20", "2.21"] {
            let root = Path::new(".");
            let config = fixture::configuration(version);
            let files = vec![
                (
                    root.join("Configuration.xml"),
                    std::sync::Arc::new(config.as_bytes().to_vec()),
                ),
                (
                    root.join("ExternalDataSources/Source435.xml"),
                    std::sync::Arc::new(
                        fixture::external_data_source(version, "Automatic", [0, 1, 2]).into_bytes(),
                    ),
                ),
                (
                    root.join("ScheduledJobs/Job435.xml"),
                    std::sync::Arc::new(fixture::scheduled_job(version).into_bytes()),
                ),
            ];
            let context = DescriptorContext::with_files(root, version, &files).unwrap();
            // Preserve the original incomplete fixture as a negative witness:
            // child names alone do not authorize seven contained root IDs.
            let start = config.find("<InternalInfo>").unwrap();
            let end =
                config[start..].find("</InternalInfo>").unwrap() + start + "</InternalInfo>".len();
            let incomplete = format!("{}{}", &config[..start], &config[end..]);
            assert!(
                compile_descriptor(
                    "Configuration",
                    &root.join("Configuration.xml"),
                    incomplete.as_bytes(),
                    &context,
                )
                .is_err()
            );
            let row = parse_row(
                &compile_descriptor(
                    "Configuration",
                    &root.join("Configuration.xml"),
                    config.as_bytes(),
                    &context,
                )
                .unwrap(),
            )
            .unwrap();
            let objects = super::super::export::configuration_objects(&row).unwrap();
            assert!(objects.contains(&("ExternalDataSource".into(), fixture::OBJECT_UUID.into())));
            assert!(objects.contains(&("ScheduledJob".into(), fixture::JOB_UUID.into())));
            assert_eq!(objects.len(), 2);
            assert_eq!(
                context.index.configuration_uuid.as_deref(),
                Some(fixture::CONFIGURATION_UUID)
            );
        }
    }

    #[test]
    fn large_comment_has_no_new_source_or_row_byte_ceiling() {
        let comment = "x".repeat(8 * 1_048_576 + 1);
        let source = fixture::external_data_source("2.20", "Automatic", [0, 1, 2])
            .replace("line1&#10;quoted \"text\"", &comment);
        let row = compile(&source, "2.20").unwrap();
        assert_eq!(
            row.at(&[1, 1, 1, 4]).unwrap().as_str().unwrap().len(),
            comment.len()
        );
        let (_, output) = export_source(&serialize(&row), fixture::OBJECT_UUID, "2.20").unwrap();
        assert_eq!(compile(&output, "2.20").unwrap(), row);
    }
}
