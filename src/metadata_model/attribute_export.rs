//! The export direction of `attribute.rs`: the `{27,...}` attribute body with
//! its choice parameters, links and link by type -> the XML properties, in
//! an owner's order or by name. It reads the forward code tables of
//! `attribute.rs`; `export::values` re-exports it.

use anyhow::{Result, anyhow, bail};

use super::{
    CHOICE_FOLDERS_AND_ITEMS, CHOICE_HISTORY_ON_INPUT, CREATE_ON_INPUT, FILL_CHECKING, QUICK_CHOICE,
};
use crate::metadata_model::brace::Brace;
use crate::metadata_model::export::values::{
    Header, Owner, bool_text, code_text, header, header_elements, localized_element, reference_name,
};
use crate::metadata_model::export::{
    Build, ExportContext, NameIndex, atom, el, item, leaf, list, number, short, string, xml_text,
};
use crate::metadata_model::types::export::{data_path_text, type_element, value_element};
use crate::metadata_model::xml::Element;

// ---------------------------------------------------------------------------
// Choice parameters, links, link by type.

/// `{3,<n>,<segment>...,<link item>}` -> `<qname>` (self-closed when empty).
pub(crate) fn link_by_type_element(
    qname: &str,
    node: &Brace,
    owner: Owner<'_>,
    names: &NameIndex,
) -> Result<Element> {
    let fields = list(node)?;
    let count = number(item(fields, 1)?)? as usize;
    if count == 0 {
        return Ok(el(qname));
    }
    let segments = fields
        .get(2..2 + count)
        .ok_or_else(|| anyhow!("short link by type {}", short(node)))?;
    let link_item = atom(item(fields, 2 + count)?)?;
    Ok(el(qname)
        .child(leaf("xr:DataPath", data_path_text(segments, owner, names)?))
        .child(leaf("xr:LinkItem", link_item)))
}

/// `{5006,<n>,"name",<segments>,<segment>...,<0|1>...}` -> `<qname>`.
pub(crate) fn choice_parameter_links_element(
    qname: &str,
    node: &Brace,
    owner: Owner<'_>,
    names: &NameIndex,
) -> Result<Element> {
    let fields = list(node)?;
    let count = number(item(fields, 1)?)? as usize;
    let mut element = el(qname);
    let mut position = 2;
    for _ in 0..count {
        let name = string(item(fields, position)?)?;
        let segment_count = number(item(fields, position + 1)?)? as usize;
        let segments = fields
            .get(position + 2..position + 2 + segment_count)
            .ok_or_else(|| anyhow!("short choice parameter link {}", short(node)))?;
        let change = match atom(item(fields, position + 2 + segment_count)?)? {
            "0" => "Clear",
            "1" => "DontChange",
            other => bail!("unknown ValueChange {other}"),
        };
        element.children.push(
            el("xr:Link")
                .child(leaf("xr:Name", name))
                .child(
                    leaf("xr:DataPath", data_path_text(segments, owner, names)?)
                        .attr("type", "xs:string"),
                )
                .child(leaf("xr:ValueChange", change)),
        );
        position += 3 + segment_count;
    }
    Ok(element)
}

/// `{0,<n>,"name",<value>...}` -> `<qname><app:item name=..><app:value/>`.
pub(crate) fn choice_parameters_element(
    qname: &str,
    node: &Brace,
    names: &NameIndex,
) -> Result<Element> {
    let fields = list(node)?;
    let count = number(item(fields, 1)?)? as usize;
    let mut element = el(qname);
    for index in 0..count {
        let name = string(item(fields, 2 + 2 * index)?)?;
        let value = item(fields, 3 + 2 * index)?;
        element
            .children
            .push(el("app:item").attr("name", name).child(value_element(
                "app:value",
                value,
                names,
            )?));
    }
    Ok(element)
}

// ---------------------------------------------------------------------------
// The attribute body.

/// Returns `true` when every leaf of a non-empty `{"Pattern", ...}` is
/// proven not to admit `xs:string` (numeric, boolean, date, or a concrete
/// metadata reference). Defined types, type sets, `xs:string`, and unknown
/// UUIDs conservatively return `false`.
fn pattern_excludes_string(type_pattern: &Brace, names: &NameIndex) -> bool {
    let Some(items) = type_pattern.as_list() else {
        return false;
    };
    if items.len() < 2 || items[0].as_str() != Some("Pattern") {
        return false;
    }
    items[1..].iter().all(|leaf| match leaf.as_list() {
        Some([code, _, _, _]) if code.as_str() == Some("N") => true,
        Some([code]) if code.as_str() == Some("B") => true,
        Some([code, ..]) if code.as_str() == Some("D") => true,
        Some([code, id]) if code.as_str() == Some("#") => {
            let Ok(uuid) = atom(id) else {
                return false;
            };
            names.type_name(uuid).is_some_and(|name| {
                matches!(
                    name.split('.').next(),
                    Some(
                        "CatalogRef"
                            | "DocumentRef"
                            | "EnumRef"
                            | "ChartOfAccountsRef"
                            | "ChartOfCharacteristicTypesRef"
                            | "ChartOfCalculationTypesRef"
                            | "ExchangePlanRef"
                            | "BusinessProcessRef"
                            | "BusinessProcessRoutePointRef"
                            | "TaskRef"
                    )
                )
            })
        }
        _ => false,
    })
}

/// Native projects an old empty-string default on an attribute whose declared
/// type excludes `xs:string` (numeric, boolean, date, or concrete metadata
/// reference) to `xsi:nil="true"`. Defined types, string unions, and explicit
/// values stay on the ordinary typed-value reader.
fn attribute_fill_value_element(
    value: &Brace,
    type_pattern: &Brace,
    names: &NameIndex,
) -> Result<Element> {
    let empty_string = matches!(
        value.as_list(),
        Some([tag, value]) if tag.as_str() == Some("S") && value.as_str() == Some("")
    );
    if empty_string && pattern_excludes_string(type_pattern, names) {
        return Ok(el("FillValue").attr("nil", "true"));
    }
    value_element("FillValue", value, names)
}

/// The uuid of an attribute body `{27,{2,<md base>,<pattern>},...}`.
pub(crate) fn attribute_header(body: &Brace) -> Result<Header> {
    let slots = list(body)?;
    if atom(item(slots, 0)?)? != "27" {
        bail!("not an attribute body: {}", short(body));
    }
    let typed = list(item(slots, 1)?)?;
    header(item(typed, 1)?)
}

/// Extract only identity from the historical 25/21 form. This does not
/// accept its properties for the modern attribute decoder.
pub(crate) fn attribute_header_for_index(body: &Brace) -> Result<Header> {
    let slots = list(body)?;
    if atom(item(slots, 0)?)? != "25" {
        return attribute_header(body);
    }
    let typed = list(item(slots, 1)?)?;
    if slots.len() != 21 || typed.len() != 3 || atom(item(typed, 0)?)? != "2" {
        bail!("invalid legacy attribute header envelope");
    }
    let pattern = list(item(typed, 2)?)?;
    if string(item(pattern, 0)?)? != "Pattern" {
        bail!("invalid legacy attribute type pattern");
    }
    let result = header(item(typed, 1)?)?;
    if result.name.is_empty() || uuid::Uuid::parse_str(&result.uuid)?.is_nil() {
        bail!("invalid legacy attribute identity");
    }
    Ok(result)
}

/// The `<Properties>` children of an attribute body, in XML order: the
/// header, `Type`, the body's properties (`FillFromFillingValue` and
/// `FillValue` only when `with_fill`), then the owner's own `tail`.
pub(crate) fn attribute_properties(
    body: &Brace,
    with_fill: bool,
    tail: Vec<Element>,
    owner: Owner<'_>,
    context: &ExportContext,
) -> Result<Element> {
    let names = &context.names;
    let slots = list(body)?;
    if atom(item(slots, 0)?)? != "27" || slots.len() != 23 {
        bail!("not an attribute body: {}", short(body));
    }
    let typed = list(item(slots, 1)?)?;
    let head = header(item(typed, 1)?)?;
    let [name, synonym, comment] = header_elements(&head)?;
    let mut properties = el("Properties")
        .child(name)
        .child(synonym)
        .child(comment)
        .child(type_element("Type", item(typed, 2)?, names)?)
        .child(leaf("PasswordMode", bool_text(&slots[2])?))
        .child(localized_element("Format", &slots[3])?)
        .child(localized_element("EditFormat", &slots[18])?)
        .child(localized_element("ToolTip", &slots[4])?)
        .child(leaf("MarkNegatives", bool_text(&slots[5])?))
        .child(leaf("Mask", xml_text(string(&slots[6])?)))
        .child(leaf("MultiLine", bool_text(&slots[7])?))
        .child(leaf("ExtendedEdit", bool_text(&slots[17])?))
        .child(value_element("MinValue", &slots[8], names)?)
        .child(value_element("MaxValue", &slots[9], names)?);
    if with_fill {
        properties = properties
            .child(leaf("FillFromFillingValue", bool_text(&slots[20])?))
            .child(attribute_fill_value_element(&slots[19], item(typed, 2)?, names)?);
    }
    properties = properties
        .child(leaf("FillChecking", code_text(&slots[13], FILL_CHECKING)?))
        .child(leaf(
            "ChoiceFoldersAndItems",
            code_text(&slots[10], CHOICE_FOLDERS_AND_ITEMS)?,
        ))
        .child(choice_parameter_links_element(
            "ChoiceParameterLinks",
            &slots[14],
            owner,
            names,
        )?)
        .child(choice_parameters_element(
            "ChoiceParameters",
            &slots[16],
            names,
        )?)
        .child(leaf("QuickChoice", code_text(&slots[12], QUICK_CHOICE)?))
        .child(leaf(
            "CreateOnInput",
            code_text(&slots[21], CREATE_ON_INPUT)?,
        ))
        .child(leaf(
            "ChoiceForm",
            reference_name(atom(&slots[11])?, names)?,
        ))
        .child(link_by_type_element(
            "LinkByType",
            &slots[15],
            owner,
            names,
        )?)
        .child(leaf(
            "ChoiceHistoryOnInput",
            code_text(&slots[22], CHOICE_HISTORY_ON_INPUT)?,
        ));
    Ok(properties.children(tail))
}

// ---------------------------------------------------------------------------
// The attribute body by property, in any XML order.

/// The XML properties an attribute body `{27,...}` holds, by name: the md
/// header, `Type`, and the 21 properties of its slots.
pub(crate) const ATTRIBUTE_BODY_PROPERTIES: &[&str] = &[
    "Name",
    "Synonym",
    "Comment",
    "Type",
    "PasswordMode",
    "Format",
    "EditFormat",
    "ToolTip",
    "MarkNegatives",
    "Mask",
    "MultiLine",
    "ExtendedEdit",
    "MinValue",
    "MaxValue",
    "FillFromFillingValue",
    "FillValue",
    "FillChecking",
    "ChoiceFoldersAndItems",
    "ChoiceParameterLinks",
    "ChoiceParameters",
    "QuickChoice",
    "CreateOnInput",
    "ChoiceForm",
    "LinkByType",
    "ChoiceHistoryOnInput",
];

/// A decoded attribute body: its header and its properties as XML elements
/// by name, for an owner to place in its own order (a constant writes its
/// own properties between `Type` and `PasswordMode` and has no fill value; a
/// register dimension or resource adds its own): the general form of
/// [`attribute_properties`].
pub(crate) struct AttributeElements {
    elements: Vec<(&'static str, Option<Element>)>,
}

impl AttributeElements {
    /// The element of one property of [`ATTRIBUTE_BODY_PROPERTIES`], once.
    pub fn take(&mut self, name: &str) -> Result<Element> {
        self.elements
            .iter_mut()
            .find(|(candidate, _)| *candidate == name)
            .and_then(|(_, element)| element.take())
            .ok_or_else(|| anyhow!("attribute body has no <{name}> left"))
    }

    /// The elements of `order`: body properties are taken, any other name
    /// comes from `extra` (the owner's own properties, by name).
    pub fn ordered(
        mut self,
        order: &[&str],
        mut extra: impl FnMut(&str) -> Result<Element>,
    ) -> Result<Vec<Element>> {
        let mut out = Vec::with_capacity(order.len());
        for name in order {
            if ATTRIBUTE_BODY_PROPERTIES.contains(name) {
                out.push(self.take(name)?);
            } else {
                out.push(extra(name)?);
            }
        }
        Ok(out)
    }
}

/// `{27,{2,<md base>,<pattern>},...}` -> its properties by name.
pub(crate) fn attribute_elements(
    body: &Brace,
    owner: Owner<'_>,
    context: &ExportContext,
) -> Result<AttributeElements> {
    let names = &context.names;
    let slots = list(body)?;
    if atom(item(slots, 0)?)? != "27" || slots.len() != 23 {
        bail!("not an attribute body: {}", short(body));
    }
    let typed = list(item(slots, 1)?)?;
    let head = header(item(typed, 1)?)?;
    let [name, synonym, comment] = header_elements(&head)?;
    let elements = vec![
        ("Name", name),
        ("Synonym", synonym),
        ("Comment", comment),
        ("Type", type_element("Type", item(typed, 2)?, names)?),
        ("PasswordMode", leaf("PasswordMode", bool_text(&slots[2])?)),
        ("Format", localized_element("Format", &slots[3])?),
        ("EditFormat", localized_element("EditFormat", &slots[18])?),
        ("ToolTip", localized_element("ToolTip", &slots[4])?),
        (
            "MarkNegatives",
            leaf("MarkNegatives", bool_text(&slots[5])?),
        ),
        ("Mask", leaf("Mask", xml_text(string(&slots[6])?))),
        ("MultiLine", leaf("MultiLine", bool_text(&slots[7])?)),
        ("ExtendedEdit", leaf("ExtendedEdit", bool_text(&slots[17])?)),
        ("MinValue", value_element("MinValue", &slots[8], names)?),
        ("MaxValue", value_element("MaxValue", &slots[9], names)?),
        (
            "FillFromFillingValue",
            leaf("FillFromFillingValue", bool_text(&slots[20])?),
        ),
        ("FillValue", attribute_fill_value_element(&slots[19], item(typed, 2)?, names)?),
        (
            "FillChecking",
            leaf("FillChecking", code_text(&slots[13], FILL_CHECKING)?),
        ),
        (
            "ChoiceFoldersAndItems",
            leaf(
                "ChoiceFoldersAndItems",
                code_text(&slots[10], CHOICE_FOLDERS_AND_ITEMS)?,
            ),
        ),
        (
            "ChoiceParameterLinks",
            choice_parameter_links_element("ChoiceParameterLinks", &slots[14], owner, names)?,
        ),
        (
            "ChoiceParameters",
            choice_parameters_element("ChoiceParameters", &slots[16], names)?,
        ),
        (
            "QuickChoice",
            leaf("QuickChoice", code_text(&slots[12], QUICK_CHOICE)?),
        ),
        (
            "CreateOnInput",
            leaf("CreateOnInput", code_text(&slots[21], CREATE_ON_INPUT)?),
        ),
        (
            "ChoiceForm",
            leaf("ChoiceForm", reference_name(atom(&slots[11])?, names)?),
        ),
        (
            "LinkByType",
            link_by_type_element("LinkByType", &slots[15], owner, names)?,
        ),
        (
            "ChoiceHistoryOnInput",
            leaf(
                "ChoiceHistoryOnInput",
                code_text(&slots[22], CHOICE_HISTORY_ON_INPUT)?,
            ),
        ),
    ];
    Ok(AttributeElements {
        elements: elements
            .into_iter()
            .map(|(name, element)| (name, Some(element)))
            .collect(),
    })
}

/// `{2,<md base>,<pattern>}` (a session parameter, a sequence dimension, the
/// head of every attribute body) -> the header and the `Type` element.
pub(crate) fn typed_header_elements(node: &Brace, names: &NameIndex) -> Result<(Header, Element)> {
    let typed = list(node)?;
    if atom(item(typed, 0)?)? != "2" {
        bail!("not a typed header: {}", short(node));
    }
    Ok((
        header(item(typed, 1)?)?,
        type_element("Type", item(typed, 2)?, names)?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metadata_model::brace::parse_row;

    #[test]
    fn legacy_index_reads_only_checked_identity_not_modern_properties() {
        let ident = "cf450208-3f39-4d58-aad5-a419852936c4";
        let record = |tag: u8, len: usize, typed: u8| {
            let suffix = ",0".repeat(len - 2);
            let text = format!(r#"{{{tag},{{{typed},{{3,{{1,0,{ident}}},"Key",{{1,0}},""}},{{"Pattern",{{"B"}}}}}}{suffix}}}"#);
            parse_row(text.as_bytes()).unwrap()
        };
        let old = record(25, 21, 2);
        let id = attribute_header_for_index(&old).unwrap();
        assert_eq!((id.uuid.as_str(), id.name.as_str()), (ident, "Key"));
        assert!(attribute_header(&old).is_err());
        assert!(attribute_header_for_index(&record(25, 20, 2)).is_err());
        assert!(attribute_header_for_index(&record(25, 21, 3)).is_err());
        assert!(attribute_header_for_index(&record(24, 21, 2)).is_err());
        assert_eq!(attribute_header_for_index(&record(27, 23, 2)).unwrap().uuid, ident);
    }

    #[test]
    fn legacy_empty_fill_is_nil_for_an_exclusively_numeric_or_boolean_pattern() {
        let names = NameIndex::default();
        for (pattern, value, nil) in [
            (r#"{"Pattern",{"N",10,0,0}}"#, r#"{"S",""}"#, true),
            (r#"{"Pattern",{"B"}}"#, r#"{"S",""}"#, true),
            (r#"{"Pattern",{"B"},{"S"}}"#, r#"{"S",""}"#, false),
            (r#"{"Pattern",{"B"}}"#, r#"{"B",0}"#, false),
            (r#"{"Pattern",{"N",10,0,0},{"S"}}"#, r#"{"S",""}"#, false),
            (r#"{"Pattern",{"S"}}"#, r#"{"S",""}"#, false),
            (r#"{"Pattern",{"N",10,0,0}}"#, r#"{"S","literal"}"#, false),
        ] {
            let actual = attribute_fill_value_element(
                &parse_row(value.as_bytes()).unwrap(), &parse_row(pattern.as_bytes()).unwrap(), &names,
            ).unwrap();
            assert_eq!(actual.is_nil(), nil, "{pattern} {value}");
        }
    }
}
