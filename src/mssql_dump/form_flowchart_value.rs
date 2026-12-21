//! The readable representation of decoration and connection items embedded
//! in a form attribute's FlowchartContextType (not template XML).
use std::fmt::Write as _;
use super::{
    BTreeMap, escape_xml_element_text, form_chart_bool, form_chart_code, form_chart_color, form_chart_compact,
    form_chart_integer, form_chart_localized_xml,
    parse_form_font_tuple_xml_tag, split_1c_braced_fields,
};
use crate::mssql_dump::{FlowchartPicture, parse_1c_string, parse_flowchart_picture};

fn split(field: &str) -> Option<Vec<&str>> {
    split_1c_braced_fields(field.trim(), 0)
}
fn at<'a>(fields: &[&'a str], slot: usize) -> Option<&'a str> {
    Some(fields.get(slot)?.trim())
}
fn number<'a>(fields: &[&'a str], slot: usize) -> Option<&'a str> {
    form_chart_integer(at(fields, slot)?)
}

fn leaf(xml: &mut String, tab: &str, name: &str, value: &str) {
    let _ = write!(xml, "{tab}<d4p1:{name}>{value}</d4p1:{name}>\r\n");
}

pub(super) fn item_xml(
    code: &str,
    raw: &str,
    refs: &BTreeMap<String, String>,
    indent: usize,
) -> Option<String> {
    let body = split(raw)?;
    let base = split(body.first()?)?;
    if base.len() != 5 || at(&base, 0)? != "4" {
        return None;
    }
    let kind = code.trim();
    if !matches!((kind, body.len(), at(&body, 1)?), ("0", 3, "2") | ("1", 7, "3")) {
        return None;
    }
    let outer = split(body.last()?)?;
    if outer.len() != 1 { return None; }
    let data = split(outer.first()?)?;
    if at(&data, 1)? != "6" { return None; }
    let style = split(data.first()?)?;
    if style.len() != 14 || at(&style, 0)? != "7" || at(&style, 13)? != "0" {
        return None;
    }
    let base_tab = "\t".repeat(indent);
    let tab = format!("{base_tab}\t");
    let mut xml = format!("{base_tab}<d4p1:item>\r\n");
    leaf(&mut xml, &tab, "itemType", kind);
    leaf(&mut xml, &tab, "itemId", number(&base, 1)?);
    leaf(&mut xml, &tab, "currentLanguage", "#");
    xml.push_str(&form_chart_localized_xml("itemTitle", at(&base, 2)?, indent+1)?);
    xml.push_str(&form_chart_localized_xml("tipText", at(&style, 5)?, indent+1)?);
    leaf(&mut xml, &tab, "itemCode", &escape_xml_element_text(&parse_1c_string(at(&base, 3)?)?));
    leaf(&mut xml, &tab, "itemTabOrder", number(&base, 4)?);
    for (name, slot) in [("backColor", 1), ("textColor", 3), ("lineColor", 2)] {
        leaf(&mut xml, &tab, name, &form_chart_color(at(&style, slot)?, refs)?);
    }
    leaf(&mut xml, &tab, "groupNum", number(&style, 12)?);
    leaf(&mut xml, &tab, "zOrder", number(&style, 9)?);
    leaf(&mut xml, &tab, "hyperlink", form_chart_bool(at(&style, 10)?)?);
    leaf(&mut xml, &tab, "transparent", form_chart_bool(at(&style, 11)?)?);
    let raw_font = at(&style, 4)?;
    // Unlike ordinary form controls, every scheme item publishes its font,
    // including the default ({7,3,0,1,100} on 250 independent native rows).
    let font = if form_chart_compact(raw_font) == "{7,3,0,1,100}" {
        r#"<d4p1:textFont kind="AutoFont"/>"#.to_string()
    } else {
        parse_form_font_tuple_xml_tag(raw_font, refs, "d4p1:textFont")?
    };
    let _ = write!(xml, "{tab}{font}\r\n");
    leaf(&mut xml, &tab, "alignHor", form_chart_code(at(&style, 6)?, &[("0","Left"),("1","Center"),("2","Right")])?);
    leaf(&mut xml, &tab, "alignVer", form_chart_code(at(&style, 7)?, &[("0","Top"),("1","Center"),("2","Bottom")])?);
    leaf(&mut xml, &tab, "picturePlacement", form_chart_code(at(&style, 8)?, &[("1","Left"),("2","Top")])?);
    if kind == "0" {
        decoration(&mut xml, &tab, &data)?;
    } else {
        connection(&mut xml, &tab, &body, &data)?;
    }
    let _ = write!(xml, "{base_tab}</d4p1:item>\r\n");
    Some(xml)
}

fn decoration(xml: &mut String, tab: &str, data: &[&str]) -> Option<()> {
    if data.len() != 12 || !matches!(at(data, 8)?, "0" | "1")
        || at(data, 10)? != "0" || at(data, 11)? != "0"
    {
        return None;
    }
    for (name, slot) in [("rectLeft",2),("rectRight",4),("rectTop",3),("rectBottom",5)] {
        leaf(xml, tab, name, number(data, slot)?);
    }
    match parse_flowchart_picture(at(data, 7)?)? {
        FlowchartPicture::Empty => { let _ = write!(xml, "{tab}<d4p1:picture/>\r\n"); }
        FlowchartPicture::Embedded { data, load_transparent, .. } => {
            let _ = write!(xml, "{tab}<d4p1:picture t=\"{load_transparent}\">");
            let payload = crate::module_blob::encode_base64(&data);
            for (i, chunk) in payload.as_bytes().chunks(64).enumerate() {
                if i != 0 { xml.push_str("\r\n"); }
                xml.push_str(std::str::from_utf8(chunk).ok()?);
            }
            xml.push_str("</d4p1:picture>\r\n");
        }
        FlowchartPicture::Ref {..} => return None,
    }
    leaf(xml, tab, "pictureStyle", form_chart_code(at(data,6)?, &[("0","0"),("4","4")])?);
    leaf(xml, tab, "shape", form_chart_code(at(data,9)?, &[("0","None"),("11","Block"),("12","HorizontalBrackets")])?);
    leaf(xml, tab, "flipMode", "0");
    let _ = write!(xml, "{tab}<d4p1:angle xsi:type=\"xs:decimal\">0</d4p1:angle>\r\n");
    Some(())
}

fn connection(xml: &mut String, tab: &str, body: &[&str], data: &[&str]) -> Option<()> {
    let count = at(data,2)?.parse::<usize>().ok()?;
    let line = 3usize.checked_add(count.checked_mul(2)?)?;
    let spec = split(data.get(line)?)?;
    if spec.len() != 8 || at(&spec,0)? != "4" || at(&spec,1)? != "0"
        || form_chart_compact(at(&spec,2)?) != "{0}" || at(&spec,3)? != "1" || at(&spec,5)? != "0"
        || at(&spec,6)? != "e45c0cd8-a878-4bcb-8e1a-af934481e1cc" || at(&spec,7)? != "0"
    {
        return None;
    }
    let count_segments = at(data,line+4)?.parse::<usize>().ok()?;
    if count < 2 || data.len() != line.checked_add(7)?.checked_add(count_segments.checked_mul(5)?)? {
        return None;
    }
    let inner = format!("{tab}\t");
    for i in 0..count {
        let _ = write!(xml, "{tab}<d4p1:point>\r\n");
        leaf(xml, &inner, "x", number(data, 3+2*i)?);
        leaf(xml, &inner, "y", number(data, 4+2*i)?);
        let _ = write!(xml, "{tab}</d4p1:point>\r\n");
    }
    for i in 0..count_segments {
        let _ = write!(xml, "{tab}<d4p1:userSegment>\r\n");
        for (j, name) in ["startX","startY","endX","endY","startIndex"].into_iter().enumerate() {
            leaf(xml,&inner,name,number(data,line+5+i*5+j)?);
        }
        let _ = write!(xml, "{tab}</d4p1:userSegment>\r\n");
    }
    let width = number(&spec,4)?;
    let _ = write!(xml, "{tab}<d4p1:border width=\"{width}\" gap=\"false\">\r\n{inner}<v8ui:style xsi:type=\"d4p1:ConnectorLineType\">Solid</v8ui:style>\r\n{tab}</d4p1:border>\r\n");
    for (name, slot) in [("connectFromItemId",2),("connectFromPortIndex",3),("connectToItemId",4)] {
        leaf(xml,tab,name,number(body,slot)?);
    }
    leaf(xml,tab,"decorativeLine",form_chart_bool(at(body,5)?)?);
    leaf(xml,tab,"portIndexFrom",number(data,line+2)?);
    leaf(xml,tab,"portIndexTo",number(data,line+3)?);
    leaf(xml,tab,"textPos",form_chart_code(at(data,line+1)?, &[("0","FirstSegment")])?);
    let arrows = &[("0","None"),("1","Filled")];
    leaf(xml,tab,"beginArrowStyle",form_chart_code(at(data,data.len()-2)?, arrows)?);
    leaf(xml,tab,"endArrowStyle",form_chart_code(at(data,data.len()-1)?, arrows)?);
    Some(())
}
