//! Embedded graphical-scheme items in a form attribute. The form value uses
//! the shared record 5 container, but its XML is not a GraphicalSchema
//! template and its last field is 0, not the template's item ordinal.
use std::fmt::Write as _;

use anyhow::{Result, ensure};
use super::{
    Children, XmlNode, attributes_are, boolean, code, color, exact, font, integer,
    localized, string, style_of, width_of,
};

const H_ALIGN: &[(&str, &str)] = &[("Left", "0"), ("Center", "1"), ("Right", "2")];
const V_ALIGN: &[(&str, &str)] = &[("Top", "0"), ("Center", "1"), ("Bottom", "2")];
const PLACEMENT: &[(&str, &str)] = &[("Left", "1"), ("Top", "2")];
const SHAPE: &[(&str, &str)] = &[("None", "0"), ("Block", "11"), ("HorizontalBrackets", "12")];
const ARROW: &[(&str, &str)] = &[("None", "0"), ("Filled", "1")];
const LINE_UUID: &str = "e45c0cd8-a878-4bcb-8e1a-af934481e1cc";

pub(super) fn item(node: &XmlNode) -> Result<(String, String, String)> {
    let mut c = Children::chart(node)?;
    let kind = code(c.required("itemType")?, &[("0", "0"), ("1", "1")])?;
    let id = integer(c.required("itemId")?)?;
    exact(c.required("currentLanguage")?, "#")?;
    let title = localized(c.required("itemTitle")?)?;
    let tip = localized(c.required("tipText")?)?;
    let name = string(c.required("itemCode")?)?;
    let tab_order = integer(c.required("itemTabOrder")?)?;
    let back = color(c.required("backColor")?)?;
    let text = color(c.required("textColor")?)?;
    let line = color(c.required("lineColor")?)?;
    let group = integer(c.required("groupNum")?)?;
    let z = integer(c.required("zOrder")?)?;
    let hyperlink = boolean(c.required("hyperlink")?)?;
    let transparent = boolean(c.required("transparent")?)?;
    let font = font(c.required("textFont")?)?;
    let horizontal = code(c.required("alignHor")?, H_ALIGN)?;
    let vertical = code(c.required("alignVer")?, V_ALIGN)?;
    let placement = code(c.required("picturePlacement")?, PLACEMENT)?;
    let base = format!("{{4,{id},{title},{name},{tab_order}}}");
    let style = format!(
        "{{7,{back},{line},{text},{font},{tip},{horizontal},{vertical},{placement},{z},{hyperlink},{transparent},{group},0}}"
    );
    let body = if kind == "0" {
        let left = integer(c.required("rectLeft")?)?;
        let right = integer(c.required("rectRight")?)?;
        let top = integer(c.required("rectTop")?)?;
        let bottom = integer(c.required("rectBottom")?)?;
        let picture = picture(c.required("picture")?)?;
        let picture_style = code(c.required("pictureStyle")?, &[("0", "0"), ("4", "4")])?;
        let shape = code(c.required("shape")?, SHAPE)?;
        exact(c.required("flipMode")?, "0")?;
        let angle = c.required("angle")?;
        ensure!(attributes_are(angle, &[("xsi:type", "xs:decimal")]) && angle.children.is_empty() && angle.text.trim()=="0",
            "the embedded graphical scheme angle is not in the measured layout");
        // The decoration's post-picture slot mirrors the style transparency:
        // 328/328 source items and the independent native XML reimport agree.
        format!("{{{base},2,{{{{{style},6,{left},{top},{right},{bottom},{picture_style},{picture},{transparent},{shape},0,0}}}}}}")
    } else {
        connection(&mut c, &base, &style)?
    };
    c.finish()?;
    Ok((kind.to_string(), id, body))
}

fn picture(node: &XmlNode) -> Result<String> {
    ensure!(node.children.is_empty(), "graphical scheme picture has unexpected children");
    if node.attributes.is_empty() && node.text.trim().is_empty() {
        return Ok(r#"{4,0,{0},"",-1,-1,1,0,""}"#.into());
    }
    ensure!(node.attributes.len() == 1, "unexpected graphical scheme picture attributes");
    let load_transparent = match node.attribute("t") {
        Some("false") => 0,
        Some("true") => 1,
        _ => anyhow::bail!("unexpected graphical scheme picture transparency"),
    };
    let bytes = crate::module_blob::decode_base64_mime(&node.text)
        .ok_or_else(|| anyhow::anyhow!("invalid graphical scheme image encoding"))?;
    ensure!(!bytes.is_empty(), "empty decorated picture");
    let payload = crate::module_blob::encode_base64(&bytes);
    let mut record = format!("{{4,3,{{0}},\"\",-1,-1,{load_transparent},{{{{#base64:");
    for (i, chunk) in payload.as_bytes().chunks(64).enumerate() {
        if i != 0 { record.push_str("\r\r\n"); }
        record.push_str(std::str::from_utf8(chunk)?);
    }
    record.push_str("}},0,\"\"}");
    Ok(record)
}

fn connection(c: &mut Children<'_>, base: &str, style: &str) -> Result<String> {
    let mut points = Vec::new();
    while let Some(node) = c.optional("point") {
        let mut p = Children::chart(node)?;
        points.push([integer(p.required("x")?)?, integer(p.required("y")?)?]);
        p.finish()?;
    }
    ensure!(points.len() >= 2, "embedded graphical scheme connection needs two points");
    let mut segments = Vec::new();
    while let Some(node) = c.optional("userSegment") {
        let mut p = Children::chart(node)?;
        let mut segment = Vec::new();
        for tag in ["startX", "startY", "endX", "endY", "startIndex"] {
            segment.push(integer(p.required(tag)?)?);
        }
        p.finish()?;
        segments.push(segment);
    }
    let border = c.required("border")?;
    ensure!(border.attributes.len() == 2 && border.attribute("gap")==Some("false"),
        "unmeasured graphical scheme connector gap");
    let width = width_of(border)?;
    let line_style = match style_of(border, "d4p1:ConnectorLineType")? {
        "Solid" => "1",
        other => anyhow::bail!("unmeasured graphical scheme connector style {other}"),
    };
    let from = integer(c.required("connectFromItemId")?)?;
    let port = integer(c.required("connectFromPortIndex")?)?;
    let to = integer(c.required("connectToItemId")?)?;
    let decorative = boolean(c.required("decorativeLine")?)?;
    let from_port = integer(c.required("portIndexFrom")?)?;
    let to_port = integer(c.required("portIndexTo")?)?;
    let position = code(c.required("textPos")?, &[("FirstSegment", "0")])?;
    let start_arrow = code(c.required("beginArrowStyle")?, ARROW)?;
    let end_arrow = code(c.required("endArrowStyle")?, ARROW)?;
    let mut body = format!("{{{base},3,{from},{port},{to},{decorative},{{{{{style},6,{}",points.len());
    for [x,y] in points { write!(body,",{x},{y}")?; }
    write!(body,",{{4,0,{{0}},{line_style},{width},0,{LINE_UUID},0}},{position},{from_port},{to_port},{}",segments.len())?;
    for segment in segments { write!(body,",{}",segment.join(","))?; }
    write!(body,",{start_arrow},{end_arrow}}}}}}}")?;
    Ok(body)
}


#[cfg(test)]
mod tests {
    use crate::compiler::bodies::form_chart::format_form_embedded_flowchart;

    #[test]
    fn embedded_connector_keeps_native_auto_font_and_color() {
        let xml = r##"<Settings xmlns:d4p1="http://v8.1c.ru/8.2/data/graphscheme" xsi:type="d4p1:FlowchartContextType">
    <d4p1:backColor>style:FieldBackColor</d4p1:backColor>
    <d4p1:enableGrid>false</d4p1:enableGrid>
    <d4p1:drawGridMode>Lines</d4p1:drawGridMode>
    <d4p1:gridHorizontalStep>20</d4p1:gridHorizontalStep>
    <d4p1:gridVerticalStep>20</d4p1:gridVerticalStep>
    <d4p1:bpUUID>00000000-0000-0000-0000-000000000000</d4p1:bpUUID>
    <d4p1:useOutput>Auto</d4p1:useOutput>
    <d4p1:item>
        <d4p1:itemType>1</d4p1:itemType>
        <d4p1:itemId>263</d4p1:itemId>
        <d4p1:currentLanguage>#</d4p1:currentLanguage>
        <d4p1:itemTitle/>
        <d4p1:tipText/>
        <d4p1:itemCode>Connector</d4p1:itemCode>
        <d4p1:itemTabOrder>359</d4p1:itemTabOrder>
        <d4p1:backColor>auto</d4p1:backColor>
        <d4p1:textColor>style:FormTextColor</d4p1:textColor>
        <d4p1:lineColor>web:YellowGreen</d4p1:lineColor>
        <d4p1:groupNum>0</d4p1:groupNum>
        <d4p1:zOrder>9</d4p1:zOrder>
        <d4p1:hyperlink>false</d4p1:hyperlink>
        <d4p1:transparent>false</d4p1:transparent>
        <d4p1:textFont kind="AutoFont"/>
        <d4p1:alignHor>Center</d4p1:alignHor>
        <d4p1:alignVer>Center</d4p1:alignVer>
        <d4p1:picturePlacement>Left</d4p1:picturePlacement>
        <d4p1:point>
            <d4p1:x>120</d4p1:x>
            <d4p1:y>70</d4p1:y>
        </d4p1:point>
        <d4p1:point>
            <d4p1:x>140</d4p1:x>
            <d4p1:y>70</d4p1:y>
        </d4p1:point>
        <d4p1:border width="1" gap="false">
            <v8ui:style xsi:type="d4p1:ConnectorLineType">Solid</v8ui:style>
        </d4p1:border>
        <d4p1:connectFromItemId>153</d4p1:connectFromItemId>
        <d4p1:connectFromPortIndex>0</d4p1:connectFromPortIndex>
        <d4p1:connectToItemId>261</d4p1:connectToItemId>
        <d4p1:decorativeLine>true</d4p1:decorativeLine>
        <d4p1:portIndexFrom>3</d4p1:portIndexFrom>
        <d4p1:portIndexTo>5</d4p1:portIndexTo>
        <d4p1:textPos>FirstSegment</d4p1:textPos>
        <d4p1:beginArrowStyle>None</d4p1:beginArrowStyle>
        <d4p1:endArrowStyle>Filled</d4p1:endArrowStyle>
    </d4p1:item>
</Settings>"##;
        let record = format_form_embedded_flowchart(xml).unwrap();
        assert!(record.contains("{3,4,{0}},{3,2,{146}},{3,3,{-3}},{7,3,0,1,100}"));
        assert!(record.contains(",3,153,0,261,1,"));
        assert!(record.contains("},0,3,5,0,0,1"));
        assert!(format_form_embedded_flowchart(&xml.replace("Solid", "Dashed")).is_err());
    }
}
