//! Metadata records stored in older record versions, upgraded the way the
//! platform upgrades them when it loads a configuration.
//!
//! A configuration saved by an older platform keeps its records in the
//! object-record versions of that platform; 8.3.27 reads them and, on save,
//! writes the current version. The readers of this crate know the current
//! versions (and some older ones); a rule here rewrites a record from an older
//! version into one they read, member by member, only where the platform's own
//! upgrade is evidenced:
//!
//! - pairs of a corpus as stored and the same configuration re-serialized by
//!   8.3.27 (`_onecdec/reserialize.py`: its native XML loaded back and saved),
//!   compared record by record (`_onecdec/upgrade_rules.py`);
//! - fixtures derived from a platform-built configuration by the inverse
//!   rewrite, which the platform itself loads and dumps to the XML of the
//!   original (`_onecdec/make_upgrade_fixtures.py`).
//!
//! A record in a version no rule names is left as stored; its reader refuses
//! it as before (fail closed).

use ibcmd_schema::metadata_record_upgrades::{
    ATTRIBUTE_WRAPPER_UPGRADES, LegacyMetadataRecordLayout, enum_owner_upgrade,
    history_owner_upgrade, plan_owner_upgrade,
};
use std::ops::Range;

use super::metadata::{MetadataTextRow, parse_metadata_object_code};

/// Upgrade every row whose kind (as the configuration root states it) has a
/// rule for the version the row is stored in.
pub(super) fn upgrade_metadata_text_rows(rows: &mut [MetadataTextRow]) {
    for row in rows {
        let Some(kind) = row.kind.as_deref() else {
            continue;
        };
        if let Some(text) = upgrade_metadata_record(kind, &row.text) {
            row.object_code = parse_metadata_object_code(&text);
            row.text = text;
        }
    }
}

/// The record rewritten into a version the readers know, or `None` when no
/// rule applies (current versions, unknown versions, other kinds).
pub(super) fn upgrade_metadata_record(kind: &str, text: &str) -> Option<String> {
    match kind {
        "Constant" => {
            use crate::metadata_model::brace::{parse_row, serialize};
            let row = parse_row(text.as_bytes()).ok()?;
            let current = crate::metadata_model::simple::export::upgrade_constant_row(&row)?;
            Some(serialize(&current))
        }
        "ExchangePlan" => upgrade_plan_owner(kind, text),
        "ChartOfCharacteristicTypes" => {
            let owner = upgrade_plan_owner(kind, text);
            let child = upgrade_owned_child_commands(kind, owner.as_deref().unwrap_or(text));
            child.or(owner)
        }
        "AccumulationRegister" => upgrade_accumulation_register_owner(text),
        "Task" | "ChartOfCalculationTypes" => upgrade_task_calc_child_wrappers(kind, text),
        "Catalog" | "DataProcessor" | "InformationRegister" => {
            upgrade_owned_child_commands(kind, text)
        }
        "CommonPicture" => upgrade_common_picture(text),
        "Subsystem" => {
            let upgraded = retag_owner(text, "20", 8, "21")?;
            Some(upgrade_picture_slot(&upgraded, 5).unwrap_or(upgraded))
        }
        LegacyMetadataRecordLayout::ENUM_KIND => upgrade_enum(text),
        _ => None,
    }
}

/// Normalize only the measured owner graph envelopes. The payload, UUIDs,
/// flags already stored in the wrapper, child order, and all other collection
/// bodies stay byte-for-byte unchanged. These are storage upgrades, not new
/// defaults for modern XML or general attribute decoders.
fn upgrade_task_calc_child_wrappers(kind: &str, text: &str) -> Option<String> {
    use super::{
        CHART_OF_CALCULATION_TYPES_FORM_COLLECTION_UUID,
        CHART_OF_CALCULATION_TYPES_RESERVED_COLLECTION_UUIDS,
        CHART_OF_CALCULATION_TYPES_TABULAR_ATTRIBUTE_GROUP_UUID,
        METADATA_TEMPLATE_COLLECTION_UUID,
    };
    let task = kind == "Task";
    let markers: &[&str] = if task {
        &[
            METADATA_TEMPLATE_COLLECTION_UUID,
            "3f58cbfb-4172-4e54-be49-561a579bb38b",
            "8ddfb495-c5fc-46b9-bdc5-bcf58341bff0",
            "e97c0570-251c-4566-b0f1-10686820f143",
            "ee865d4b-a458-48a0-b38f-5a26898feeb0",
            "f27c2152-a2c9-4c30-adb1-130f5eb2590f",
        ]
    } else {
        &[
            CHART_OF_CALCULATION_TYPES_RESERVED_COLLECTION_UUIDS[0],
            CHART_OF_CALCULATION_TYPES_RESERVED_COLLECTION_UUIDS[1],
            CHART_OF_CALCULATION_TYPES_RESERVED_COLLECTION_UUIDS[2],
            METADATA_TEMPLATE_COLLECTION_UUID,
            CHART_OF_CALCULATION_TYPES_FORM_COLLECTION_UUID,
        ]
    };
    let (root, root_close) = members(text, text.find('{')?)?;
    let nested = |field: &Range<usize>| members(text, list_open(text, field)?);
    let at = |field: &Range<usize>| member(text, field);
    if root.len() != markers.len() + 3
        || at(&root[0]) != "1"
        || at(&root[2]).parse::<usize>().ok()? != markers.len()
        || !text.get(root_close + 1..)?.trim().is_empty()
    {
        return None;
    }
    let (owner, owner_close) = nested(&root[1])?;
    let old_task = match (task, at(owner.first()?), owner.len()) {
        (true, "31", 49) => true,
        (true, "33", 52) | (false, "35", 63) => false,
        _ => return None,
    };
    let mut edits = Vec::<(Range<usize>, &str)>::new();
    if old_task {
        edits.push((trimmed(text, &owner[0]), "33"));
        edits.push((owner_close..owner_close, ",0,0,0"));
    }
    for (index, (field, marker)) in root[3..].iter().zip(markers).enumerate() {
        let (collection, _) = nested(field)?;
        if at(collection.first()?) != *marker
            || collection.len() != at(collection.get(1)?).parse::<usize>().ok()?.checked_add(2)?
        {
            return None;
        }
        let (legacy_tag, legacy_len, modern_tag, tail) = match (task, index) {
            (true, 2) if old_task => ("1", 4, "3", ",1,0,{1,00000000-0000-0000-0000-000000000000}"),
            (true, 3) if old_task => ("3", 5, "4", ",1"),
            (false, 0) => ("0", 2, "1", ",5"),
            // Current readers already understand Calc attributes 3/5.
            // OldBoth must keep them untouched while its section is upgraded.
            _ => continue,
        };
        let section = !task && index == 0;
        for field in &collection[2..] {
            let (item, _) = nested(field)?;
            let (wrapper, wrapper_close) = nested(item.first()?)?;
            let tag = at(wrapper.first()?);
            if tag != legacy_tag {
                // In mixed collections leave modern entries to the strict
                // reader, which still validates all props and references.
                if tag == modern_tag || (task && index == 2 && tag == "2") {
                    continue;
                }
                return None;
            }
            if wrapper.len() != legacy_len
                || (section && (item.len() != 3 || at(&item[1]) != "1"))
                || (!section && (item.len() != 2 || at(&item[1]) != "0"))
            {
                return None;
            }
            let (payload, _) = nested(&wrapper[1])?;
            if section {
                if payload.len() != 9 || at(payload.first()?) != "11" { return None; }
                let (attributes, _) = nested(&item[2])?;
                if at(attributes.first()?) != CHART_OF_CALCULATION_TYPES_TABULAR_ATTRIBUTE_GROUP_UUID
                    || attributes.len() != at(attributes.get(1)?).parse::<usize>().ok()?.checked_add(2)?
                {
                    return None;
                }
            } else {
                if payload.len() != 23 || at(payload.first()?) != "27" { return None; }
                let (typed, _) = nested(&payload[1])?;
                if typed.len() != 3 || at(typed.first()?) != "2" { return None; }
                if !matches!(at(&wrapper[2]), "0" | "1" | "2")
                    || !matches!(at(wrapper.get(if task && index == 3 { 4 } else { 3 })?), "0" | "1")
                {
                    return None;
                }
                if task && index == 3 && !is_uuid(at(&wrapper[3])) { return None; }
            }
            edits.push((trimmed(text, &wrapper[0]), modern_tag));
            edits.push((wrapper_close..wrapper_close, tail));
        }
    }
    if edits.is_empty() { return None; }
    let mut out = text.to_owned();
    for (range, replacement) in edits.into_iter().rev() {
        out.replace_range(range, replacement);
    }
    Some(out)
}

/// An enum owner `{19,…}` (20 members) or `{18,…}` (19) -> `{20,…}` (21).
///
/// Evidence: one 8.3.27 corpus stores enums in all three versions; member by
/// member the older ones are the current one cut short -- version 19 lacks
/// the trailing choice-history-on-input code (dumped `Auto`, `0`), version 18
/// also the characteristics list before it (dumped empty, `{0,{0}}`). Their
/// `{0}` standard-attribute slot dumps no `<StandardAttributes>`, as in a
/// current enum.
fn upgrade_enum(text: &str) -> Option<String> {
    let root_open = text.find('{')?;
    let (root, _) = members(text, root_open)?;
    if !LegacyMetadataRecordLayout::ordinary_root(member(text, root.first()?)) {
        return None;
    }
    let (owner, owner_close) = members(text, list_open(text, root.get(1)?)?)?;
    let upgrade = enum_owner_upgrade(member(text, owner.first()?), owner.len())?;
    let target = upgrade.target_revision;
    let appended = upgrade.appended_members;
    let tag = trimmed(text, &owner[0]);
    Some(format!(
        "{}{target}{}{appended}{}",
        &text[..tag.start],
        &text[tag.end..owner_close],
        &text[owner_close..]
    ))
}

fn upgrade_document_journal(text: &str) -> Option<String> {
    let root_open = text.find('{')?;
    let (root, _) = members(text, root_open)?;
    let owner_open = list_open(text, root.get(1)?)?;
    let (owner, _) = members(text, owner_open)?;
    let attributes: String = member(text, owner.get(12)?)
        .chars()
        .filter(|c| !c.is_whitespace())
        .take(17)
        .collect();
    if !LegacyMetadataRecordLayout::document_journal_owner(owner.len(), &attributes) {
        return None;
    }
    match member(text, owner.first()?) {
        revision @ ("24" | "25") => retag_owner(text, revision, 17, "26"),
        _ => None,
    }
}

/// A command group `{1,{3,{3,…8 members},…},…}` -> its picture `{4,…,""}`.
///
/// Evidence: one 8.3.27 corpus stores 13 of its 31 command groups with the
/// older picture record; 8.3.27.2214 dumps them like the current ones (the
/// header block is left to `upgrade_header_blocks`).
fn upgrade_command_group(text: &str) -> Option<String> {
    let root_open = text.find('{')?;
    let (root, _) = members(text, root_open)?;
    if !LegacyMetadataRecordLayout::ordinary_root(member(text, root.first()?)) {
        return None;
    }
    let (owner, _) = members(text, list_open(text, root.get(1)?)?)?;
    if !LegacyMetadataRecordLayout::command_group_owner(member(text, owner.first()?), owner.len()) {
        return None;
    }
    upgrade_picture_slot(text, 1)
}

/// Only the picture slot of a known owning layout is eligible; a matching
/// sequence in its comment, content or an unrelated descriptor is not.
fn upgrade_picture_slot(text: &str, slot: usize) -> Option<String> {
    let (root, _) = members(text, text.find('{')?)?;
    let (owner, _) = members(text, list_open(text, root.get(1)?)?)?;
    let (picture, picture_close) = members(text, list_open(text, owner.get(slot)?)?)?;
    if !LegacyMetadataRecordLayout::command_picture(member(text, picture.first()?), picture.len()) {
        return None;
    }
    let tag = trimmed(text, &picture[0]);
    Some(format!(
        "{}4{},\"\"{}",
        &text[..tag.start],
        &text[tag.end..picture_close],
        &text[picture_close..]
    ))
}

/// The owner record `{<from>,…}` of `members` members retagged `<to>`, all
/// members kept.
///
/// Subsystem `{20,…}` -> `{21,…}` (8 members each): re-serialized by 8.3.27,
/// the subsystems of a real configuration stored as 20 and as 21 came back
/// alike -- `{22,…}` with one member `0` appended, nothing else changed (2 and
/// 4 records); the reader reads 21 as it is.
fn retag_owner(text: &str, from: &str, count: usize, to: &str) -> Option<String> {
    let root_open = text.find('{')?;
    let (root, _) = members(text, root_open)?;
    if member(text, root.first()?) != "1" {
        return None;
    }
    let owner_open = list_open(text, root.get(1)?)?;
    let (owner, _) = members(text, owner_open)?;
    if owner.len() != count || member(text, &owner[0]) != from {
        return None;
    }
    let tag = trimmed(text, &owner[0]);
    Some(format!("{}{to}{}", &text[..tag.start], &text[tag.end..]))
}

/// Every rule that reads a record by its shape alone (no kind needed), in the
/// order they apply; `None` when none does.
///
/// A code-3 record of one `{2,…}` header block is a common picture (the
/// older of its two layouts, see `metadata_source_for_text`): it is upgraded
/// whole, before the header rule would make it read as a Style's.
pub(super) fn upgrade_record_by_shape(text: &str, uuid: &str) -> Option<String> {
    if is_code3_picture_with_two_header(text) {
        let text = upgrade_header_blocks(text)?;
        return upgrade_common_picture(&text);
    }
    let grouped = upgrade_command_group(text);
    let text = grouped.as_deref().unwrap_or(text);
    let upgraded = upgrade_header_blocks(text).or(grouped.clone());
    let text_now = upgraded.as_deref().unwrap_or(text);
    let upgraded = upgrade_root_section_identities(text_now, uuid).or(upgraded);
    let text_now = upgraded.as_deref().unwrap_or(text);
    let upgraded = upgrade_legacy_history_owner(text_now).or(upgraded);
    let text_now = upgraded.as_deref().unwrap_or(text);
    let upgraded = upgrade_common_command(text_now).or(upgraded);
    let text_now = upgraded.as_deref().unwrap_or(text);
    let upgraded = upgrade_old_attribute_wrappers(text_now).or(upgraded);
    let text_now = upgraded.as_deref().unwrap_or(text);
    let upgraded = upgrade_catalog_predefined_data_name(text_now).or(upgraded);
    let text_now = upgraded.as_deref().unwrap_or(text);
    // Kinds are told by record version, so these old versions are read by
    // shape: a document journal of the same members
    // with an older tag (one 8.3.27 corpus, 17 journals, revision-12
    // standard attributes read as they are).
    let upgraded = upgrade_document_journal(text_now).or(upgraded);
    let text_now = upgraded.as_deref().unwrap_or(text);
    upgrade_form_record(text_now).or(upgraded)
}

/// Attribute collections whose old wrapper is a current one without the
/// trailing data-history slot: (collection, old tag, member count, new tag).
///
/// Evidence: one 8.3.27 corpus stores catalog attributes as `{3,<common>,
/// <indexing>,<use>,<fts>}`, document attributes as `{3,<common>,<indexing>,
/// <fts>}` and tabular-section attributes of both as `{6,<common>,<indexing>,
/// <fts>}` next to current `{5,…,<history>}` and `{8,…,<history>}` ones;
/// 8.3.27.2214 dumps the old ones with `<DataHistory>Use</DataHistory>` (`1`).
fn upgrade_old_attribute_wrappers(text: &str) -> Option<String> {
    let mut edits: Vec<(Range<usize>, &str)> = Vec::new();
    for upgrade in ATTRIBUTE_WRAPPER_UPGRADES {
        let collection = upgrade.collection_id;
        let marker = format!("{{{collection},");
        for open in unquoted_list_offsets(text, &marker) {
            let Some((items, _)) = members(text, open) else {
                continue;
            };
            for item in items.iter().skip(2) {
                let Some((wrapper_item, _)) =
                    list_open(text, item).and_then(|at| members(text, at))
                else {
                    continue;
                };
                let Some((wrapper, close)) = wrapper_item
                    .first()
                    .and_then(|first| list_open(text, first))
                    .and_then(|at| members(text, at))
                else {
                    continue;
                };
                let common = wrapper
                    .get(1)
                    .map(|range| member(text, range))
                    .unwrap_or("");
                if wrapper.first().is_some_and(|field| {
                    upgrade.accepts(member(text, field), wrapper.len(), common)
                }) {
                    edits.push((trimmed(text, &wrapper[0]), upgrade.target_revision));
                    if !upgrade.appended_members.is_empty() {
                        edits.push((close..close, upgrade.appended_members));
                    }
                }
            }
        }
    }
    if edits.is_empty() {
        return None;
    }
    edits.sort_by_key(|(range, _)| range.start);
    let mut out = String::with_capacity(text.len() + edits.len() * 2);
    let mut copied = 0;
    for (range, replacement) in edits {
        out.push_str(&text[copied..range.start]);
        out.push_str(replacement);
        copied = range.end;
    }
    out.push_str(&text[copied..]);
    Some(out)
}

/// A catalog standard-attribute list of eight `{1,8,{-10},…}` -> nine, the
/// `PredefinedDataName` (`{-13}`) entry inserted first as a copy of the
/// `Predefined` (`{-10}`) one.
///
/// Evidence: catalogs of versions 46/47 in one 8.3.27 corpus store eight
/// standard attributes; 8.3.27.2214 dumps nine, and in all 451 catalogs of
/// that dump the `PredefinedDataName` block equals the `Predefined` one.
fn upgrade_catalog_predefined_data_name(text: &str) -> Option<String> {
    for open in unquoted_list_offsets(text, "{1,8,") {
        let Some((list, _)) = members(text, open) else {
            continue;
        };
        // A catalog's eight codes; a task's list also opens with `{-10}`.
        let codes = [
            "{-10}", "{-8}", "{-7}", "{-6}", "{-5}", "{-4}", "{-3}", "{-2}",
        ];
        if list.len() != 26
            || codes
                .iter()
                .enumerate()
                .any(|(index, code)| member(text, &list[2 + index * 3]) != *code)
        {
            continue;
        }
        let triplet = text[list[2].start..list[4].end].trim_start();
        let triplet = triplet.replacen("{-10}", "{-13}", 1);
        let count = trimmed(text, &list[1]);
        let insert = trimmed(text, &list[2]).start;
        return Some(format!(
            "{}9{}{triplet},{}",
            &text[..count.start],
            &text[count.end..insert],
            &text[insert..]
        ));
    }
    None
}

/// Physical list starts only; record-shaped text in a quoted property is data.
fn unquoted_list_offsets(text: &str, marker: &str) -> Vec<usize> {
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let mut cursor = 0;
    let mut in_string = false;
    while cursor < bytes.len() {
        if bytes[cursor] == b'"' {
            if in_string && bytes.get(cursor + 1) == Some(&b'"') {
                cursor += 2;
                continue;
            }
            in_string = !in_string;
        } else if !in_string && bytes[cursor..].starts_with(marker.as_bytes()) {
            found.push(cursor);
        }
        cursor += 1;
    }
    found
}

/// AccumulationRegister owner `{26,…}` (26 members) -> `{28,…}` (26 members)
/// and legacy child wrappers (`Resource` `4 -> 5`, `Attribute` `2 -> 3`,
/// `Dimension` `6 -> 8`) plus inner common record `25 (21) -> 27 (23)`
/// appending `CreateOnInput=Auto (0), ChoiceHistoryOnInput=Auto (0)`.
fn upgrade_accumulation_register_owner(text: &str) -> Option<String> {
    const RESOURCES: &str = "b64d9a41-1642-11d6-a3c7-0050bae0a776";
    const ATTRIBUTES: &str = "b64d9a42-1642-11d6-a3c7-0050bae0a776";
    const DIMENSIONS: &str = "b64d9a43-1642-11d6-a3c7-0050bae0a776";

    let (root, _) = members(text, text.find('{')?)?;
    if root.len() != 9 || member(text, &root[0]) != "1" || member(text, &root[2]) != "6" {
        return None;
    }
    let nested = |field: &Range<usize>| members(text, list_open(text, field)?);
    let (owner, _) = nested(&root[1])?;
    if owner.len() != 26 || !matches!(member(text, &owner[0]), "26" | "28") {
        return None;
    }
    let mut edits = Vec::<(Range<usize>, &str)>::new();
    if member(text, &owner[0]) == "26" {
        edits.push((trimmed(text, &owner[0]), "28"));
    }
    for collection in &root[3..] {
        let (list, _) = nested(collection)?;
        let (old_tag, old_len, new_tag) = match member(text, list.first()?) {
            RESOURCES => ("4", 3usize, "5"),
            ATTRIBUTES => ("2", 4usize, "3"),
            DIMENSIONS => ("6", 6usize, "8"),
            _ => continue,
        };
        let count = member(text, list.get(1)?).parse::<usize>().ok()?;
        if list.len() != count.checked_add(2)? {
            return None;
        }
        for item in &list[2..] {
            let (entry, _) = nested(item)?;
            if entry.len() != 2 || member(text, &entry[1]) != "0" {
                return None;
            }
            let (wrapper, _) = nested(&entry[0])?;
            let tag = member(text, wrapper.first()?);
            if tag == old_tag {
                if wrapper.len() != old_len {
                    return None;
                }
                edits.push((trimmed(text, &wrapper[0]), new_tag));
            }
            let (common, common_close) = nested(wrapper.get(1)?)?;
            if member(text, common.first()?) == "25" {
                if common.len() != 21 || !member(text, common.get(1)?).starts_with("{2,") {
                    return None;
                }
                edits.push((trimmed(text, &common[0]), "27"));
                edits.push((common_close..common_close, ",0,0"));
            }
        }
    }
    if edits.is_empty() {
        return None;
    }
    edits.sort_by_key(|(range, _)| range.start);
    let mut out = text.to_owned();
    for (range, replacement) in edits.into_iter().rev() {
        out.replace_range(range, replacement);
    }
    Some(out)
}

/// Owned child commands of Catalog, ChartOfCharacteristicTypes, DataProcessor,
/// and InformationRegister whose command envelope is rev 0/1 with a rev-7
/// properties wrapper (and optionally a rev-3 picture).
///
/// Do not retag embedded numbers in comments, top-level commands, or commands
/// from unrelated collections.
fn upgrade_owned_child_commands(kind: &str, text: &str) -> Option<String> {
    let (root_count, collection_uuid, deep_4tuple_wrapper) = match kind {
        "Catalog" => (5usize, "4fe87c89-9ad4-43f6-9fdb-9dc83b3879c6", true),
        "ChartOfCharacteristicTypes" => (5usize, "95b5e1d4-abfa-4a16-818d-a5b07b7d3f73", true),
        "DataProcessor" => (5usize, "45556acb-826a-4f73-898a-6025fc9536e1", false),
        "InformationRegister" => (6usize, "b44ba719-945c-445c-8aab-1088fa4df16e", false),
        _ => return None,
    };
    if !text.contains(collection_uuid) {
        return None;
    }
    let nested = |field: &Range<usize>| members(text, list_open(text, field)?);
    let (root, _) = members(text, text.find('{')?)?;
    if root.len() != root_count + 3
        || member(text, &root[0]) != "1"
        || member(text, &root[2]).parse::<usize>().ok()? != root_count
    {
        return None;
    }
    let mut edits = Vec::<(Range<usize>, &str)>::new();
    for collection in &root[3..] {
        let (list, _) = nested(collection)?;
        if member(text, list.first()?) != collection_uuid {
            continue;
        }
        let count = member(text, list.get(1)?).parse::<usize>().ok()?;
        if list.len() != count.checked_add(2)? {
            return None;
        }
        for item in &list[2..] {
            let (item, _) = nested(item)?;
            if item.len() != 2 || member(text, &item[1]) != "0" {
                return None;
            }
            let (wrapper, _) = nested(&item[0])?;
            if wrapper.len() != 2 || member(text, &wrapper[0]) != "0" {
                return None;
            }
            let (body, _) = if deep_4tuple_wrapper {
                let (inner, _) = nested(&wrapper[1])?;
                if inner.len() != 4 || inner[..3].iter().any(|f| member(text, f) != "0") {
                    return None;
                }
                nested(&inner[3])?
            } else {
                nested(&wrapper[1])?
            };
            if !LegacyMetadataRecordLayout::common_command_envelope(
                member(text, body.first()?),
                body.len(),
            ) {
                return None;
            }
            let (ids, _) = nested(&body[1])?;
            if !LegacyMetadataRecordLayout::common_command_identity(
                member(text, ids.first()?),
                ids.len(),
            ) || !ids[1..]
                .iter()
                .all(|f| is_uuid(member(text, f)) && member(text, f) != NIL_UUID)
            {
                return None;
            }
            let (props, _) = nested(&body[2])?;
            if member(text, props.first()?) != "7" {
                continue;
            }
            if !LegacyMetadataRecordLayout::common_command_record(
                member(text, &props[0]),
                props.len(),
            ) || member(text, &props[4]) != "1"
                || member(text, &props[6]) != "0"
                || !member(text, &props[9]).starts_with("{3,")
                || !matches!(member(text, &props[10]), "0" | "1")
                || !matches!(member(text, &props[11]), "0" | "1")
            {
                return None;
            }
            let (picture, picture_close) = nested(props.get(1)?)?;
            let old_picture = match (member(text, picture.first()?), picture.len()) {
                ("3", 8) => true,
                ("4", 9) => false,
                _ => return None,
            };
            if member(text, &body[0]) == "0" {
                edits.push((trimmed(text, &body[0]), "1"));
            }
            edits.push((trimmed(text, &props[0]), "8"));
            if old_picture {
                edits.push((trimmed(text, &picture[0]), "4"));
                edits.push((picture_close..picture_close, ",\"\""));
            }
        }
    }
    if edits.is_empty() {
        return None;
    }
    let mut out = text.to_owned();
    for (range, replacement) in edits.into_iter().rev() {
        out.replace_range(range, replacement);
    }
    Some(out)
}

/// A common command `{1,{2,{0,<ids>,{7,{3,…8 members},…12 members}},…}}` ->
/// `{1,{2,{1,<ids>,{8,{4,…,""},…}},…}}`: the outer flag `0` -> `1`, the
/// record `7` -> `8` and its first member `{3,…}` -> `{4,…,""}`.
///
/// Evidence: one 8.3.27 corpus stores 436 common commands this way next to
/// current ones; 8.3.27.2214 dumps both alike, the old ones with the
/// defaults the current ones state (`_onecdec` exact compare, agp).
fn upgrade_common_command(text: &str) -> Option<String> {
    let root_open = text.find('{')?;
    let (root, _) = members(text, root_open)?;
    if !LegacyMetadataRecordLayout::common_command_root(member(text, root.first()?), root.len()) {
        return None;
    }
    let (wrapper, _) = members(text, list_open(text, &root[1])?)?;
    if !LegacyMetadataRecordLayout::common_command_wrapper(
        member(text, wrapper.first()?),
        wrapper.len(),
    ) {
        return None;
    }
    let (command, _) = members(text, list_open(text, &wrapper[1])?)?;
    if !LegacyMetadataRecordLayout::common_command_envelope(
        member(text, command.first()?),
        command.len(),
    ) {
        return None;
    }
    let (ids, _) = members(text, list_open(text, &command[1])?)?;
    if !LegacyMetadataRecordLayout::common_command_identity(member(text, ids.first()?), ids.len()) {
        return None;
    }
    let (record, _) = members(text, list_open(text, &command[2])?)?;
    if !LegacyMetadataRecordLayout::common_command_record(
        member(text, record.first()?),
        record.len(),
    ) {
        return None;
    }
    let (first, first_close) = members(text, list_open(text, &record[1])?)?;
    // A later variant (166 commands of the same corpus) already stores the
    // flag `1` and `{4,…,""}`; only its record tag is old.
    let old_first = match (member(text, &first[0]), first.len()) {
        ("3", 8) => true,
        ("4", 9) => false,
        _ => return None,
    };
    let mut edits = vec![
        (trimmed(text, &command[0]), "1"),
        (trimmed(text, &record[0]), "8"),
    ];
    if old_first {
        edits.push((trimmed(text, &first[0]), "4"));
        edits.push((first_close..first_close, ",\"\""));
    }
    let mut out = String::with_capacity(text.len() + 8);
    let mut copied = 0;
    for (range, replacement) in edits {
        out.push_str(&text[copied..range.start]);
        out.push_str(replacement);
        copied = range.end;
    }
    out.push_str(&text[copied..]);
    Some(out)
}

/// The two history processing flags were appended to these owner layouts.
/// Native 8.3.27 XML of R6 publishes false for both absent flags; the old
/// members occupy the same slots as the current readers, including DataHistory.
fn upgrade_legacy_history_owner(text: &str) -> Option<String> {
    let root_open = text.find('{')?;
    let (root, _) = members(text, root_open)?;
    if !LegacyMetadataRecordLayout::history_root(
        member(text, root.first()?),
        root.len(),
        member(text, root.get(2)?),
    ) {
        return None;
    }
    let owner_open = list_open(text, root.get(1)?)?;
    let (owner, owner_close) = members(text, owner_open)?;
    // Catalog rev 47 (53 members) predates explicit CreateOnInput (slot 53);
    // across all 24 rev-47 catalogs in the corpus, QuickChoice (slot 41) = 1
    // projects to CreateOnInput = DontUse (1), while QuickChoice = 0 projects
    // to CreateOnInput = Use (2).
    let (target, appended) = if member(text, owner.first()?) == "47" && owner.len() == 53 {
        let create_on_input = match member(text, owner.get(41)?) {
            "1" => ",1,{1,{0,0}},0,{1,2,0},0,0,0,0",
            "0" => ",2,{1,{0,0}},0,{1,2,0},0,0,0,0",
            _ => return None,
        };
        ("56", create_on_input)
    } else {
        // Catalog versions 52 and 53 (58 members, one 8.3.27 corpus) also lack
        // the data-history slot before the flags; 8.3.27.2214 dumps `DontUse`.
        let upgrade = history_owner_upgrade(member(text, owner.first()?), owner.len())?;
        (upgrade.target_revision, upgrade.appended_members)
    };
    let tag = trimmed(text, &owner[0]);
    Some(format!(
        "{}{target}{}{appended}{}",
        &text[..tag.start],
        &text[tag.end..owner_close],
        &text[owner_close..]
    ))
}

/// A form's metadata record `{12,<header>,…}` (5 members; an owned form under
/// `{0,…}`, a common form under `{4,…}`) -> `{13,…}`, members unchanged.
///
/// Evidence: re-serialized by 8.3.27, the 93 forms of two real
/// configurations stored as 12 came back as 13 with nothing else changed but
/// their header (upgraded on its own); the 2 common forms likewise.
fn upgrade_form_record(text: &str) -> Option<String> {
    let root_open = text.find('{')?;
    let (root, _) = members(text, root_open)?;
    if root.len() != 3 || member(text, &root[0]) != "1" {
        return None;
    }
    let wrapper_open = list_open(text, &root[1])?;
    let (mut wrapper, _) = members(text, wrapper_open)?;
    // One form record of 1C:Документооборот sits a level deeper,
    // `{1,{0,{12,…}},{0}}`.
    if LegacyMetadataRecordLayout::form_has_nested_wrapper(
        member(text, wrapper.first()?),
        wrapper.len(),
    ) {
        let inner_open = list_open(text, &wrapper[1])?;
        wrapper = members(text, inner_open)?.0;
        if member(text, wrapper.first()?) != "0" {
            return None;
        }
    }
    if !matches!(member(text, wrapper.first()?), "0" | "4") {
        return None;
    }
    let form_open = list_open(text, wrapper.get(1)?)?;
    let (form, close) = members(text, form_open)?;
    // A managed form before the purposes array. The earlier header upgrade
    // has validated the object identity and record structure separately.
    if form.len() == 4 && member(text, &form[0]) == "9"
        && wrapper.len() == 2 && member(text, &wrapper[0]) == "0"
        && member(text, &root[2]) == "0"
        && member(text, &form[1]).starts_with("{3,")
        && member(text, &form[2]) == "0" && member(text, &form[3]) == "1"
    {
        let tag = trimmed(text, &form[0]);
        let kind = super::FORM_APPLICATION_USE_PURPOSE_TYPE_UUID;
        return Some(format!(
            r##"{}13{},{{2,{{"#",{},1}},{{"#",{},2}}}}{}"##,
            &text[..tag.start], &text[tag.end..close], kind, kind, &text[close..]
        ));
    }
    if form.len() != 5
        || member(text, &form[0]) != "12"
        || !member(text, &form[1]).starts_with("{3,")
        || list_open(text, &form[4]).is_none()
    {
        return None;
    }
    let tag = trimmed(text, &form[0]);
    Some(format!("{}13{}", &text[..tag.start], &text[tag.end..]))
}

fn is_code3_picture_with_two_header(text: &str) -> bool {
    (|| {
        let root_open = text.find('{')?;
        let (root, _) = members(text, root_open)?;
        let owner_open = list_open(text, root.get(1)?)?;
        let (owner, _) = members(text, owner_open)?;
        let header = member(text, owner.get(1)?);
        Some(
            root.len() == 3
                && member(text, &root[0]) == "1"
                && owner.len() == 2
                && member(text, &owner[0]) == "3"
                && header.starts_with("{2,"),
        )
    })()
    .unwrap_or(false)
}

/// Common picture `{3,<header>}` -> `{4,<header>,0,0}`: the two availability
/// flags the older record has no member for read as unset.
///
/// Evidence: every such picture of three real configurations prints
/// `AvailabilityForChoice`/`AvailabilityForAppearance` false in the platform's
/// dump (901 + 673 + 12); re-serialized by 8.3.27 the 12 came back as
/// `{4,<header>,0,0}`. Once the header is upgraded (`{3,{2,…}}` or
/// `{3,{1,{0,0,…}}}` stored) the record reads as a Style's by its code, so
/// the rule is keyed by the kind the configuration root states.
fn upgrade_common_picture(text: &str) -> Option<String> {
    let root_open = text.find('{')?;
    let (root, _) = members(text, root_open)?;
    if root.len() != 3 || member(text, &root[0]) != "1" || member(text, &root[2]) != "0" {
        return None;
    }
    let owner_open = list_open(text, &root[1])?;
    let (owner, owner_close) = members(text, owner_open)?;
    if owner.len() != 2 || member(text, &owner[0]) != "3" || list_open(text, &owner[1]).is_none() {
        return None;
    }
    let tag = trimmed(text, &owner[0]);
    let mut out = String::with_capacity(text.len() + 8);
    out.push_str(&text[..tag.start]);
    out.push('4');
    out.push_str(&text[tag.end..owner_close]);
    out.push_str(",0,0");
    out.push_str(&text[owner_close..]);
    Some(out)
}

/// Exchange plan `{35,…}` (49 members) -> `{36,…}`
/// (50), the oldest version the reader knows: member 49 is appended as `0`.
///
/// Evidence: in seven real configurations re-serialized by 8.3.27 every `{35,…}` plan (30)
/// became `{37,…}` with members 49, 50 = `0`, `1` and the others unchanged;
/// every `{36,…}` plan (21) kept member 49 = `0` and gained member 50 = `1`.
/// The nested records (attributes `{3,…}`, standard attribute bags
/// `{13,24,…}`) are the ones a `{36,…}` plan keeps in real
/// configurations, which the reader already reads. The platform loads the fixture
/// `upgrade/exchange_plan/v35.cf` to the XML of the original.
fn upgrade_plan_owner(kind: &str, text: &str) -> Option<String> {
    let root_open = text.find('{')?;
    let (root, _) = members(text, root_open)?;
    if root.len() != 8 || member(text, &root[0]) != "1" || member(text, &root[2]) != "5" {
        return None;
    }
    let owner_open = list_open(text, &root[1])?;
    let (owner, owner_close) = members(text, owner_open)?;
    let rule = plan_owner_upgrade(kind, member(text, owner.first()?), owner.len())?;
    let tag = trimmed(text, &owner[0]);
    let mut out = String::with_capacity(text.len() + rule.appended_members.len());
    out.push_str(&text[..tag.start]);
    out.push_str(rule.target_revision);
    out.push_str(&text[tag.end..owner_close]);
    out.push_str(rule.appended_members);
    out.push_str(&text[owner_close..]);
    Some(out)
}

const NIL_UUID: &str = "00000000-0000-0000-0000-000000000000";

/// Every metadata header block in the older spelling rewritten into the
/// current one, or `None` when the text holds none.
///
/// Older spellings, after `<Name>,<Synonym>,<Comment>`:
/// - `{1,{0,0,<uuid>},…,0,<k>,<k (uuid, state) pairs>}` and the same with
///   `{1,0,<uuid>}`;
/// - `{2,{1,0,<uuid>},…,0,<k>,<pairs>,<nil>}`;
/// - `{0,{0,0,<uuid>},…}` (nothing after the comment).
///
/// Current: `{3,{1,0,<uuid>},<Name>,<Synonym>,<Comment>,0,0,<nil>,0}` -- the
/// only spelling 8.3.27 writes (seven configurations it re-serialized hold
/// no other).
///
/// Evidence: real configurations as stored and re-serialized by 8.3.27
/// (their native XML loaded back and saved): the old shapes, 23 000 blocks
/// in three of them, all came back in the current spelling with name,
/// synonym and comment unchanged and no pairs (property states the XML does
/// not carry -- the platform dumps nothing of them).
pub(super) fn upgrade_header_blocks(text: &str) -> Option<String> {
    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    let mut from = 0;
    while let Some(found) = text[from..].find(",0,") {
        // An identity `{0,0,` or `{1,0,`: the digit before the found `,0,`.
        let at = from + found;
        from = at + 1;
        if at < 2 || !matches!(&text.as_bytes()[at - 2..at], b"{0" | b"{1") {
            continue;
        }
        let at = at - 2;
        if let Some(edit) = header_block_at(text, at)
            && edits
                .last()
                .is_none_or(|(last, _)| last.end <= edit.0.start)
        {
            from = edit.0.end;
            edits.push(edit);
        }
    }
    if edits.is_empty() {
        return None;
    }
    let mut out = String::with_capacity(text.len() + edits.len() * 48);
    let mut done = 0;
    for (range, replacement) in edits {
        out.push_str(&text[done..range.start]);
        out.push_str(&replacement);
        done = range.end;
    }
    out.push_str(&text[done..]);
    Some(out)
}

/// The configuration root record `uuid` with its sections' object identities
/// `{0,0,<id>}` in the current spelling `{1,0,<id>}`, or `None`.
///
/// A root saved by an older platform (compatibility 8.3.9, container
/// version 216) spells them `{0,0,…}`; the platform's own dump of it names
/// the same ids as `<xr:ObjectId>` (and every root 8.3.27 writes spells them
/// `{1,0,…}`). Run after [`upgrade_header_blocks`], so the only `{0,0,<uuid>}`
/// left in a root are these identities.
pub(super) fn upgrade_root_section_identities(text: &str, uuid: &str) -> Option<String> {
    let body = text.trim_start_matches('\u{feff}').trim_start();
    let rest = body.strip_prefix("{2,")?.trim_start();
    let rest = rest.strip_prefix('{')?.trim_start();
    if !rest.starts_with(uuid) || !rest[uuid.len()..].trim_start().starts_with('}') {
        return None;
    }
    const OLD: &str = "{0,0,";
    let mut out = String::with_capacity(text.len());
    let mut done = 0;
    let mut from = 0;
    while let Some(found) = text[from..].find(OLD) {
        let at = from + found;
        from = at + OLD.len();
        let id_end = from + 36;
        if text.get(from..id_end).is_some_and(is_uuid) && text.as_bytes().get(id_end) == Some(&b'}')
        {
            out.push_str(&text[done..at]);
            out.push_str("{1,0,");
            done = from;
        }
    }
    if done == 0 {
        return None;
    }
    out.push_str(&text[done..]);
    Some(out)
}

/// The header block whose identity member `{0,0,<uuid>}` opens at `at`: its
/// range and its current spelling.
fn header_block_at(text: &str, at: usize) -> Option<(Range<usize>, String)> {
    let bytes = text.as_bytes();
    // Back over `<tag>,` and whitespace to the block's own opening brace.
    let mut index = at;
    let skip_ws = |mut index: usize| {
        while index > 0 && bytes[index - 1].is_ascii_whitespace() {
            index -= 1;
        }
        index
    };
    index = skip_ws(index);
    if index == 0 || bytes[index - 1] != b',' {
        return None;
    }
    index = skip_ws(index - 1);
    let tag_end = index;
    while index > 0 && bytes[index - 1].is_ascii_digit() {
        index -= 1;
    }
    let tag = &text[index..tag_end];
    index = skip_ws(index);
    if index == 0 || bytes[index - 1] != b'{' || !matches!(tag, "0" | "1" | "2") {
        return None;
    }
    let open = index - 1;
    let (fields, close) = members(text, open)?;
    let identity_open = list_open(text, fields.get(1)?)?;
    if identity_open != at {
        return None;
    }
    let (identity, _) = members(text, identity_open)?;
    let uuid = member(text, identity.get(2)?);
    if identity.len() != 3 || member(text, &identity[1]) != "0" || !is_uuid(uuid) {
        return None;
    }
    let old_identity = member(text, &identity[0]) == "0";
    if matches!(tag, "0" | "2") && old_identity == (tag == "2") {
        // `{0,{0,0,…}` and `{2,{1,0,…}` only.
        return None;
    }
    let name = member(text, fields.get(2)?);
    let synonym = member(text, fields.get(3)?);
    let comment = member(text, fields.get(4)?);
    if !is_quoted(name) || !synonym.starts_with('{') || !is_quoted(comment) {
        return None;
    }
    // `{2,…}` closes its pairs with the nil uuid.
    let trailing = usize::from(tag == "2");
    let well_formed = match (tag, fields.len()) {
        ("0", 5) => true,
        ("1" | "2", len) if len >= 7 + trailing && member(text, &fields[5]) == "0" => {
            let pairs = member(text, &fields[6]).parse::<usize>().ok()?;
            len == pairs.checked_mul(2)?.checked_add(7 + trailing)?
                && (trailing == 0 || member(text, &fields[len - 1]) == NIL_UUID)
                && (0..pairs).all(|pair| {
                    is_uuid(member(text, &fields[7 + 2 * pair]))
                        && member(text, &fields[8 + 2 * pair])
                            .bytes()
                            .all(|byte| byte.is_ascii_digit())
                })
        }
        _ => false,
    };
    well_formed.then(|| {
        (
            open..close + 1,
            format!("{{3,{{1,0,{uuid}}},{name},{synonym},{comment},0,0,{NIL_UUID},0}}"),
        )
    })
}

fn is_uuid(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(index, byte)| match index {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        })
}

fn is_quoted(value: &str) -> bool {
    value.len() >= 2 && value.starts_with('"') && value.ends_with('"')
}

/// The byte ranges of the members of the brace list opening at `open`
/// (separators excluded, surrounding whitespace kept) and the index of its
/// closing brace.
fn members(text: &str, open: usize) -> Option<(Vec<Range<usize>>, usize)> {
    let bytes = text.as_bytes();
    if bytes.get(open) != Some(&b'{') {
        return None;
    }
    let mut out = Vec::new();
    let (mut depth, mut start, mut quoted) = (0usize, open + 1, false);
    let mut index = open + 1;
    while index < bytes.len() {
        let byte = bytes[index];
        if quoted {
            if byte == b'"' {
                if bytes.get(index + 1) == Some(&b'"') {
                    index += 1;
                } else {
                    quoted = false;
                }
            }
        } else {
            match byte {
                b'"' => quoted = true,
                b'{' => depth += 1,
                b'}' if depth == 0 => {
                    out.push(start..index);
                    return Some((out, index));
                }
                b'}' => depth -= 1,
                b',' if depth == 0 => {
                    out.push(start..index);
                    start = index + 1;
                }
                _ => {}
            }
        }
        index += 1;
    }
    None
}

fn trimmed(text: &str, range: &Range<usize>) -> Range<usize> {
    let slice = &text[range.clone()];
    let start = range.start + (slice.len() - slice.trim_start().len());
    let end = range.end - (slice.len() - slice.trim_end().len());
    start..end.max(start)
}

fn member<'a>(text: &'a str, range: &Range<usize>) -> &'a str {
    &text[trimmed(text, range)]
}

/// The opening brace of a member that is itself a list.
fn list_open(text: &str, range: &Range<usize>) -> Option<usize> {
    let range = trimmed(text, range);
    (text.as_bytes().get(range.start) == Some(&b'{')).then_some(range.start)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_constant_generates_only_the_missing_value_key() {
        use crate::metadata_model::brace::parse_row;
        let object = "737521a5-43d0-41f0-a4ad-dfc3c37cb070";
        let old = format!(
            r#"{{1,{{14,{{25,{{2,{{0,{{0,0,{object}}},"Flag",{{0}},""}},{{"Pattern",{{"B"}}}}}},0,{{0}},{{0}},0,"",0,{{"U"}},{{"U"}},0,{NIL_UUID},2,0,{{5004,0}},{{3,0,0}},{{0,0}},0,{{0}},{{"S",""}},0}},{U},{P},{P},{U},1,0,{{0}},{{0}},{NIL_UUID},0}},0}}"#
        );
        use super::super::refs::constant_row_always_used as used;
        assert_eq!(used(&old, object), Some(false));
        let flagged = old.replace(&format!(",{NIL_UUID},0}},0}}"), &format!(",{NIL_UUID},1}},0}}"));
        assert_eq!(used(&flagged, object), Some(true));
        assert_eq!(used(&flagged, P), None);
        assert!(used(&flagged.replace("{14,", "{16,"), object).is_none());
        let modern = upgrade_metadata_record("Constant", &old).unwrap();
        assert_eq!(used(&modern, object), Some(false));
        let tree = parse_row(modern.as_bytes()).unwrap();
        let field = |n| tree.at(&[1, n]).unwrap().as_atom().unwrap();
        assert_eq!(field(0), "16");
        assert_eq!(tree.at(&[1, 1]).unwrap().as_list().unwrap().len(), 23);
        assert_eq!(field(13), "daa14d6b-3498-5b78-8285-1cb221421eae");
        assert_eq!(field(14), "5ec2dcc8-12bf-5c75-b73e-fe40f52fa318");
        assert_eq!(field(15), "0");
        assert_eq!(field(16), "0");
        assert!(upgrade_metadata_record("Constant", &modern).is_none());
        let mut v15 = tree.clone();
        let f = &mut v15.as_list_mut().unwrap()[1];
        let f = f.as_list_mut().unwrap();
        f.truncate(15);
        f[0] = crate::metadata_model::brace::Brace::atom(15);
        f[13] = crate::metadata_model::brace::Brace::uuid(P);
        let explicit = crate::metadata_model::simple::export::upgrade_constant_row(&v15).unwrap();
        assert_eq!(explicit.at(&[1, 13]).unwrap().as_atom(), Some(P));
        for bad in [old.replace("{25,", "{26,"), old.replace("{14,", "{15,"), old.replace(object, NIL_UUID)] {
            assert!(upgrade_metadata_record("Constant", &bad).is_none());
        }
        assert!(upgrade_metadata_record("SessionParameter", &old).is_none());
    }

    #[test]
    fn old_standard_attribute_bags_require_exact_key_order_and_shape() {
        use super::super::{
            INFORMATION_REGISTER_STANDARD_ATTRIBUTE_KEYS as KEYS,
            parse_information_register_standard_attribute_bag as read,
        };
        let build = |revision: usize, omit: &[usize]| {
            let mut s = format!("{{{revision},{}", KEYS.len() - omit.len());
            for (index, key) in KEYS.iter().enumerate() {
                if !omit.contains(&index) {
                    s.push_str(&format!(",{key},{{0}}"));
                }
            }
            s.push('}');
            s
        };
        for (revision, omit) in [
            (9, &[5, 12, 15][..]),
            (9, &[5, 15]),
            (11, &[5, 15]),
            (12, &[5]),
        ] {
            let bag = build(revision, omit);
            let result = read(&bag).unwrap();
            assert!(!result.has_type_reduction_mode);
            assert_eq!(result.values.len(), 24);
            assert_eq!(result.get(KEYS[4]), Some("{0}"));
            assert!(read(&bag.replacen(KEYS[0], KEYS[1], 1)).is_none());
        }
        assert!(read(&build(11, &[5, 12, 15])).is_none());
        assert!(read(&build(9, &[5, 11, 15])).is_none());
        assert!(read(&build(10, &[5, 15])).is_none());
    }

    #[test]
    fn subsystem_picture_upgrade_preserves_the_reference_and_ignores_unknown_tails() {
        for reference in ["{0}".to_owned(), format!("{{0,{U}}}")] {
            let kind = if reference == "{0}" { 0 } else { 1 };
            let old = format!(r#"{{1,{{20,{{h}},1,{{0,0}},0,{{3,{kind},{reference},"",-1,-1,1,0}},{{0}},{{0}}}},{{0}},0}}"#);
            let result = upgrade_metadata_record("Subsystem", &old).unwrap();
            assert!(result.contains(&format!(r#"{{4,{kind},{reference},"",-1,-1,1,0,""}}"#)));
            assert!(upgrade_metadata_record("Catalog", &old).is_none());
            assert!(upgrade_metadata_record("Subsystem", &old.replacen("{1,", "{0,", 1)).is_none());
            let wrong = old.replace("-1,1,0}", "-1,1,0,9}");
            assert!(upgrade_metadata_record("Subsystem", &wrong).unwrap().contains("-1,1,0,9}"));
        }
    }

    #[test]
    fn attribute_revision_three_keeps_its_recorded_history_slot() {
        use super::super::information_register_child_fields_current as current;
        let old = ["3", "{27,typed}", "0", "1", "0"];
        assert_eq!(current(&old).unwrap(), ["4", "{27,typed}", "0", "1", "0"]);
        assert_eq!(current(&old[..4]).unwrap(), &old[..4]);
    }

    #[test]
    fn legacy_attribute_wrappers_inside_comments_stay_unchanged() {
        let body = "{cf4abea7-37b2-11d4-940f-008048da11f9,1,{{3,{27,c},0,0,1},0}}";
        let comment = format!(r#"{{1,"prefix ""quoted"" {body}"}}"#);
        assert!(upgrade_old_attribute_wrappers(&comment).is_none());
        let actual = format!("{{x,{comment},{body}}}");
        let upgraded = upgrade_old_attribute_wrappers(&actual).unwrap();
        assert!(upgraded.contains(&comment));
        assert_eq!(upgraded.matches("{{5,{27,c},0,0,1,1},0}").count(), 1);
    }

    #[test]
    fn legacy_catalog_standard_attributes_inside_comments_stay_unchanged() {
        let codes = ["-10", "-8", "-7", "-6", "-5", "-4", "-3", "-2"];
        let entries = codes
            .map(|code| format!("{{{code}}},s,{{b{code}}}"))
            .join(",");
        let body = format!("{{1,8,{entries}}}");
        let comment = format!(r#"{{1,"prefix ""quoted"" {body}"}}"#);
        assert!(upgrade_catalog_predefined_data_name(&comment).is_none());
        let actual = format!("{{x,{comment},{body}}}");
        let upgraded = upgrade_catalog_predefined_data_name(&actual).unwrap();
        assert!(upgraded.contains(&comment));
        assert_eq!(upgraded.matches("{1,9,{-13}").count(), 1);
    }

    #[test]
    fn upgrades_old_attribute_wrappers() {
        let old = "{x,{cf4abea7-37b2-11d4-940f-008048da11f9,1,{{3,{27,c},0,0,1},0}},{45e46cbc-3e24-4165-8b7b-cc98a6f80211,1,{{3,{27,d},2,1},0}}}";
        assert_eq!(
            upgrade_old_attribute_wrappers(old).unwrap(),
            "{x,{cf4abea7-37b2-11d4-940f-008048da11f9,1,{{5,{27,c},0,0,1,1},0}},{45e46cbc-3e24-4165-8b7b-cc98a6f80211,1,{{5,{27,d},2,1,1},0}}}"
        );
    }

    #[test]
    fn inserts_catalog_predefined_data_name() {
        let entry = |code: &str| format!("{{{code}}},s,{{b{code}}}");
        let rest = ["-8", "-7", "-6", "-5", "-4", "-3", "-2"]
            .map(entry)
            .join(",");
        let old = format!("{{1,{{1,8,{},{rest}}}}}", entry("-10"));
        let new = format!("{{1,{{1,9,{{-13}},s,{{b-10}},{},{rest}}}}}", entry("-10"));
        assert_eq!(upgrade_catalog_predefined_data_name(&old).unwrap(), new);
        let task = ["-10", "-9", "-8", "-7", "-5", "-4", "-3", "-2"]
            .map(entry)
            .join(",");
        assert_eq!(
            upgrade_catalog_predefined_data_name(&format!("{{1,{{1,8,{task}}}}}")),
            None
        );
    }

    #[test]
    fn upgrades_old_command_group() {
        let old = "{1,{3,{3,0,{0},\"\",-1,-1,1,0},4,3,{0},{0},{h}},0}";
        assert_eq!(
            upgrade_command_group(old).unwrap(),
            "{1,{3,{4,0,{0},\"\",-1,-1,1,0,\"\"},4,3,{0},{0},{h}},0}"
        );
    }

    #[test]
    fn upgrades_old_enums() {
        let tail = "a,b,c,d,{h},1,e,f,n,n,2,1,n,n,{0},{0},{0},{0}";
        assert_eq!(
            upgrade_metadata_record("Enum", &format!("{{1,{{19,{tail},{{0,{{0}}}}}},x}}")).unwrap(),
            format!("{{1,{{20,{tail},{{0,{{0}}}},0}},x}}")
        );
        assert_eq!(
            upgrade_metadata_record("Enum", &format!("{{1,{{18,{tail}}},x}}")).unwrap(),
            format!("{{1,{{20,{tail},{{0,{{0}}}},0}},x}}")
        );
    }

    #[test]
    fn upgrades_old_common_command() {
        let old = "{1,{2,{0,{2,a,b},{7,{3,0,{0},\"\",-1,-1,1,0},3,{0},1,{0,0,0},0,{1,c},{\"Pattern\"},{h},0,0}}},0}";
        assert_eq!(
            upgrade_common_command(old).unwrap(),
            "{1,{2,{1,{2,a,b},{8,{4,0,{0},\"\",-1,-1,1,0,\"\"},3,{0},1,{0,0,0},0,{1,c},{\"Pattern\"},{h},0,0}}},0}"
        );
    }

    #[test]
    fn catalog_owned_command_revision_seven_is_scoped_to_its_envelope() {
        let header = r#"{3,{1,0,765be5b9-dd4d-42b4-aa96-bcb954e68bed},"Run",{0},"",0,0,00000000-0000-0000-0000-000000000000,0}"#;
        let props = r#"{7,{4,0,{0},"",-1,-1,1,0,""},3,{0},1,{0,0,0},0,{1,062c107a-7aa0-4715-a1ab-b8a2223c18ba},{"Pattern"},HEADER,0,0}"#.replace("HEADER", header);
        let item = "{{0,{0,0,0,{1,{2,0b27a2dd-0c2e-46f6-8040-a377a848902f,fe488f69-6d3d-4c63-b3a0-23057f97f942},PROPS}}},0}".replace("PROPS", &props);
        let old = r#"{1,{99,"{7,{4,0}"},5,{x,0},{y,0},{z,0},{w,0},{4fe87c89-9ad4-43f6-9fdb-9dc83b3879c6,1,ITEM}}"#.replace("ITEM", &item);
        let current = upgrade_metadata_record("Catalog", &old).unwrap();
        assert_eq!(current, old.replace("{7,{4,0,{0}", "{8,{4,0,{0}"));
        assert!(upgrade_metadata_record("Catalog", &current).is_none());
        assert!(upgrade_metadata_record("Document", &old).is_none());
        assert!(upgrade_metadata_record("Catalog", &old.replace("c6,1,", "c6,2,")).is_none());
        assert!(upgrade_metadata_record("Catalog", &old.replace("{4,0,{0}", "{3,0,{0}")).is_none());
    }

    #[test]
    fn managed_form_revision_nine_acquires_two_purposes_only_when_absent() {
        let old = r#"{1,{0,{9,{0,{0,0,4344f3d9-c646-41b6-a11d-ed0672ea1402},"Brief",{0},""},0,1}},0}"#;
        let upgraded = upgrade_record_by_shape(old, "4344f3d9-c646-41b6-a11d-ed0672ea1402").unwrap();
        assert!(upgraded.starts_with("{1,{0,{13,"));
        assert_eq!(upgraded.matches(super::super::FORM_APPLICATION_USE_PURPOSE_TYPE_UUID).count(), 2);
        assert!(upgrade_form_record(&upgraded).is_none());
        let unknown = upgrade_header_blocks(&old.replace("},0,1}},0}", "},0,0}},0}")).unwrap();
        assert!(upgrade_form_record(&unknown).is_none());
    }

    #[test]
    fn upgrades_form_inside_two_member_legacy_wrapper() {
        let header = format!(
            "{{3,{{1,0,aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa}},\"Form\",{{0}},\"\",0,0,{NIL_UUID},0}}"
        );
        for extra in ["", ",{0}"] {
            let old = format!("{{1,{{1,{{0,{{12,{header},0,1,{{2,1,2}}}},{{0}}}}{extra}}},{{0}}}}");
            assert_eq!(
                upgrade_form_record(&old),
                Some(old.replacen("{12,", "{13,", 1))
            );
        }
    }

    fn plan(tag: &str, count: usize) -> String {
        let owner = std::iter::once(tag.to_string())
            .chain((1..count).map(|index| format!("{{\"a,}}\",{index}}}")))
            .collect::<Vec<_>>()
            .join(",\r\n");
        format!("{{1,\r\n{{{owner}}},5,{{a}},{{b}},{{c}},{{d}},{{e}}}}")
    }

    #[test]
    fn legacy_plan_owner_versions_are_scoped_by_kind_and_arity() {
        for (kind, source, len, target, total) in [
            ("ExchangePlan", "28", 41, "36", 50),
            ("ExchangePlan", "31", 45, "36", 50),
            ("ExchangePlan", "32", 45, "36", 50),
            ("ExchangePlan", "33", 46, "36", 50),
            ("ChartOfCharacteristicTypes", "27", 51, "34", 59),
            ("ChartOfCharacteristicTypes", "32", 56, "34", 59),
        ] {
            let input = plan(source, len);
            let output = upgrade_metadata_record(kind, &input).unwrap();
            let (r, _) = members(&output, 0).unwrap();
            let (o, _) = members(&output, list_open(&output, &r[1]).unwrap()).unwrap();
            assert_eq!(o.len(), total);
            assert_eq!(member(&output, &o[0]), target);
            assert!(upgrade_metadata_record(kind, &plan(source, len + 1)).is_none());
            assert!(upgrade_metadata_record("Catalog", &input).is_none());
            assert!(upgrade_metadata_record(kind, &output).is_none());
        }
    }

    #[test]
    fn a_35_exchange_plan_gains_member_49() {
        let upgraded = upgrade_metadata_record("ExchangePlan", &plan("35", 49)).unwrap();
        let mut expected = plan("36", 49);
        let close = expected.find("},5,").unwrap();
        expected.insert_str(close, ",0");
        assert_eq!(upgraded, expected);
    }

    const U: &str = "0133535f-082a-4e61-a891-4b939fd004a0";
    const P: &str = "32e087ab-1491-49b6-aba7-43571b41ac2b";

    #[test]
    fn an_older_header_block_reads_in_the_current_spelling() {
        let old = format!(
            "{{1,\r\n{{1,\r\n{{2,\r\n{{1,\r\n{{0,0,{U}}},\"Имя\",\r\n{{1,\"ru\",\"Имя, \"\"да\"\"\"}},\"\",0,0}},\r\n{{\"Pattern\"}}}}}},0}}"
        );
        let new = format!(
            "{{1,\r\n{{1,\r\n{{2,\r\n{{3,{{1,0,{U}}},\"Имя\",{{1,\"ru\",\"Имя, \"\"да\"\"\"}},\"\",0,0,{NIL_UUID},0}},\r\n{{\"Pattern\"}}}}}},0}}"
        );
        assert_eq!(upgrade_header_blocks(&old).unwrap(), new);
        // Property states are not carried: the platform prints nothing of them.
        let with_states = format!("{{12,{{1,{{0,0,{U}}},\"М\",{{0}},\"к\",0,1,{P},3}},1,0}}");
        assert_eq!(
            upgrade_header_blocks(&with_states).unwrap(),
            format!("{{12,{{3,{{1,0,{U}}},\"М\",{{0}},\"к\",0,0,{NIL_UUID},0}},1,0}}")
        );
        let two = format!("{{2,{{1,0,{U}}},\"Ф\",{{0}},\"\",0,1,{P},3,{NIL_UUID}}}");
        assert_eq!(
            upgrade_header_blocks(&two).unwrap(),
            format!("{{3,{{1,0,{U}}},\"Ф\",{{0}},\"\",0,0,{NIL_UUID},0}}")
        );
        let one_new = format!("{{1,{{1,0,{U}}},\"Ф\",{{0}},\"\",0,0}}");
        assert_eq!(
            upgrade_header_blocks(&one_new).unwrap(),
            format!("{{3,{{1,0,{U}}},\"Ф\",{{0}},\"\",0,0,{NIL_UUID},0}}")
        );
        let short = format!("{{0,{{0,0,{U}}},\"У\",{{1,\"ru\",\"У\"}},\"\"}}");
        assert_eq!(
            upgrade_header_blocks(&short).unwrap(),
            format!("{{3,{{1,0,{U}}},\"У\",{{1,\"ru\",\"У\"}},\"\",0,0,{NIL_UUID},0}}")
        );
    }

    #[test]
    fn a_current_or_unrecognized_header_is_left_as_stored() {
        let current = format!("{{3,{{1,0,{U}}},\"И\",{{0}},\"\",0,0,{NIL_UUID},0}}");
        assert_eq!(upgrade_header_blocks(&current), None);
        // Pair count disagreeing with the members, a state that is no number,
        // an identity that is no header's.
        for text in [
            format!("{{1,{{0,0,{U}}},\"И\",{{0}},\"\",0,2,{P},3}}"),
            format!("{{1,{{0,0,{U}}},\"И\",{{0}},\"\",0,1,{P},x}}"),
            format!("{{1,{{0,0,{U}}},И,{{0}},\"\",0,0}}"),
            format!("{{5,{{0,0,{U}}},\"И\",{{0}},\"\",0,0}}"),
            // `{2,…}` without its closing nil, with the old identity.
            format!("{{2,{{1,0,{U}}},\"И\",{{0}},\"\",0,0}}"),
            format!("{{2,{{0,0,{U}}},\"И\",{{0}},\"\",0,0,{NIL_UUID}}}"),
            format!("{{0,{{1,0,{U}}},\"И\",{{0}},\"\"}}"),
            "{0,0,0}".to_string(),
            // A multi-byte character right before `,0,` (a panic once).
            "{€,0,0}".to_string(),
        ] {
            assert_eq!(upgrade_header_blocks(&text), None, "{text}");
        }
    }

    #[test]
    fn a_3_common_picture_gains_its_two_flags() {
        let old = format!(
            "{{1,\r\n{{3,\r\n{{3,{{1,0,{U}}},\"К\",{{0}},\"\",0,0,{NIL_UUID},0}}\r\n}},0}}"
        );
        let new = format!(
            "{{1,\r\n{{4,\r\n{{3,{{1,0,{U}}},\"К\",{{0}},\"\",0,0,{NIL_UUID},0}}\r\n,0,0}},0}}"
        );
        assert_eq!(upgrade_metadata_record("CommonPicture", &old).unwrap(), new);
        // A current picture, and a style of the same shape, are left alone.
        let current =
            format!("{{1,{{4,{{3,{{1,0,{U}}},\"К\",{{0}},\"\",0,0,{NIL_UUID},0}},1,0}},0}}");
        assert_eq!(upgrade_metadata_record("CommonPicture", &current), None);
        assert_eq!(upgrade_metadata_record("Style", &old), None);
    }

    #[test]
    fn a_12_form_record_reads_as_13() {
        let old = format!(
            "{{1,\r\n{{0,\r\n{{12,\r\n{{1,\r\n{{0,0,{U}}},\"Ф\",\r\n{{0}},\"\",0,1,{P},3}},0,1,\r\n{{2,a,b}}\r\n}}\r\n}},0}}"
        );
        let new = format!(
            "{{1,\r\n{{0,\r\n{{13,\r\n{{3,{{1,0,{U}}},\"Ф\",{{0}},\"\",0,0,{NIL_UUID},0}},0,1,\r\n{{2,a,b}}\r\n}}\r\n}},0}}"
        );
        assert_eq!(upgrade_record_by_shape(&old, U).unwrap(), new);
        let common = old.replace("{1,\r\n{0,\r\n{12,", "{1,\r\n{4,\r\n{12,");
        assert!(
            upgrade_record_by_shape(&common, U)
                .unwrap()
                .starts_with("{1,\r\n{4,\r\n{13,")
        );
        // Another wrapper, or a count that is no form's, keeps its tag.
        let other = old.replace("{1,\r\n{0,\r\n{12,", "{1,\r\n{7,\r\n{12,");
        assert!(upgrade_record_by_shape(&other, U).unwrap().contains("{12,"));
    }

    /// Evidence: 1C:Документооборот stores one form record one level deeper,
    /// `{1,{1,{0,{12,…}},{0}},0}`; re-serialized by 8.3.27 it comes back as
    /// `{1,{1,{0,{13,…}},{0}},0}`, like its five siblings stored as 13.
    #[test]
    fn a_nested_12_form_record_reads_as_13() {
        let old = format!(
            "{{1,\r\n{{1,\r\n{{0,\r\n{{12,\r\n{{1,\r\n{{0,0,{U}}},\"Ф\",\r\n{{0}},\"\",0,1,{P},3}},0,1,\r\n{{2,a,b}}\r\n}}\r\n}},\r\n{{0}}\r\n}},0}}"
        );
        let upgraded = upgrade_record_by_shape(&old, U).unwrap();
        assert!(
            upgraded.starts_with("{1,\r\n{1,\r\n{0,\r\n{13,"),
            "{upgraded}"
        );
    }

    #[test]
    fn a_20_subsystem_reads_as_21() {
        let old = "{1,\r\n{20,{h},1,\r\n{0,0},1,{p},{e},{c}},\r\n{a},0}";
        assert_eq!(
            upgrade_metadata_record("Subsystem", old).unwrap(),
            "{1,\r\n{21,{h},1,\r\n{0,0},1,{p},{e},{c}},\r\n{a},0}"
        );
        assert_eq!(
            upgrade_metadata_record("Subsystem", &old.replace("{20,", "{21,")),
            None
        );
        assert_eq!(
            upgrade_metadata_record("Subsystem", &old.replace(",{c}}", "}")),
            None
        );
    }

    #[test]
    fn other_versions_and_kinds_are_left_as_stored() {
        assert_eq!(
            upgrade_metadata_record("ExchangePlan", &plan("36", 50)),
            None
        );
        assert_eq!(
            upgrade_metadata_record("ExchangePlan", &plan("37", 51)),
            None
        );
        assert_eq!(
            upgrade_metadata_record("ExchangePlan", &plan("35", 48)),
            None
        );
        assert_eq!(
            upgrade_metadata_record("ChartOfCalculationTypes", &plan("35", 49)),
            None
        );
    }

    fn child_wrapper_fixture(task: bool, owner_tag: &str, attrs: &str, sections: &str) -> String {
        let owner_slots = match owner_tag { "31" => 49, "33" => 52, "35" => 63, _ => 50 };
        let owner = format!("{{{owner_tag}{}}}", ",0".repeat(owner_slots - 1));
        if task {
            format!("{{1,{owner},6,{{3daea016-69b7-4ed4-9453-127911372fe6,0}},{{3f58cbfb-4172-4e54-be49-561a579bb38b,0}},{{8ddfb495-c5fc-46b9-bdc5-bcf58341bff0,{attrs}}},{{e97c0570-251c-4566-b0f1-10686820f143,{sections}}},{{ee865d4b-a458-48a0-b38f-5a26898feeb0,0}},{{f27c2152-a2c9-4c30-adb1-130f5eb2590f,0}}}}")
        } else {
            format!("{{1,{owner},5,{{054aa8cf-faa6-4634-aef4-1087ca0d88fc,{sections}}},{{0dc22ad2-476a-4794-afae-cfa7ed251752,{attrs}}},{{2e90c75b-2f0c-4899-a7d4-5426eaefc96e,0}},{{3daea016-69b7-4ed4-9453-127911372fe6,0}},{{a7f8f92a-7a4b-484b-937e-42d242e64144,0}}}}")
        }
    }

    #[test]
    fn legacy_task_owner_and_child_wrappers_preserve_addressing_and_history() {
        let p = format!("{{27,{{2,0,0}}{}}}", ",0".repeat(21));
        let id = "fe7d434f-61f0-5876-98bd-40ded5283570";
        for dimension in [id, NIL_UUID] {
            let old = child_wrapper_fixture(true, "31",
                &format!("1,{{{{1,{p},2,0}},0}}"),
                &format!("1,{{{{3,{p},0,{dimension},1}},0}}"));
            let expected = child_wrapper_fixture(true, "33",
                &format!("1,{{{{3,{p},2,0,1,0,{{1,{NIL_UUID}}}}},0}}"),
                &format!("1,{{{{4,{p},0,{dimension},1,1}},0}}"));
            assert_eq!(upgrade_metadata_record("Task", &old).as_deref(), Some(expected.as_str()));
            assert!(upgrade_metadata_record("Task", &expected).is_none());
            assert!(upgrade_metadata_record("Document", &old).is_none());
            assert!(upgrade_metadata_record("Task", &old.replace(dimension, "not-a-uuid")).is_none());
            assert!(upgrade_metadata_record("Task", &old.replace("{27,", "{25,")).is_none());
            assert!(upgrade_metadata_record("Task", &old.replace("3f58cbfb-", "3f58cbfa-")).is_none());
        }
    }

    #[test]
    fn accumulation_register_rev_26_owner_retags_to_28_preserving_slots() {
        let owner = format!("{{26{}}}", ",0".repeat(25));
        let old = format!("{{1,{owner},6,{{a,0}},{{b,0}},{{c,0}},{{d,0}},{{e,0}},{{f,0}}}}");
        let upgraded = upgrade_metadata_record("AccumulationRegister", &old).unwrap();
        assert_eq!(upgraded, old.replacen("{26,", "{28,", 1));
        assert!(upgrade_metadata_record("AccumulationRegister", &upgraded).is_none());
        assert!(upgrade_metadata_record("InformationRegister", &old).is_none());
        assert!(upgrade_metadata_record("AccumulationRegister", &old.replacen(",6,", ",5,", 1)).is_none());

        // Legacy child wrappers (Resource 4->5, Attribute 2->3, Dimension 6->8)
        // and inner common record 25(21) -> 27(23) appending ,0,0.
        let c25 = format!("{{25,{{2,h,p}}{}}}", ",0".repeat(19));
        let c27 = format!("{{27,{{2,h,p}}{},0,0}}", ",0".repeat(19));
        let with_children = format!(
            "{{1,{owner},6,\
{{3daea016-69b7-4ed4-9453-127911372fe6,0}},\
{{99f328af-a77f-4572-a2d8-80ed20c81890,0}},\
{{b64d9a41-1642-11d6-a3c7-0050bae0a776,1,{{{{4,{c25},1}},0}}}},\
{{b64d9a42-1642-11d6-a3c7-0050bae0a776,1,{{{{2,{c25},1,0}},0}}}},\
{{b64d9a43-1642-11d6-a3c7-0050bae0a776,1,{{{{6,{c25},0,1,0,1}},0}}}},\
{{b64d9a44-1642-11d6-a3c7-0050bae0a776,0}}}}"
        );
        let expected = format!(
            "{{1,{{28{}}},6,\
{{3daea016-69b7-4ed4-9453-127911372fe6,0}},\
{{99f328af-a77f-4572-a2d8-80ed20c81890,0}},\
{{b64d9a41-1642-11d6-a3c7-0050bae0a776,1,{{{{5,{c27},1}},0}}}},\
{{b64d9a42-1642-11d6-a3c7-0050bae0a776,1,{{{{3,{c27},1,0}},0}}}},\
{{b64d9a43-1642-11d6-a3c7-0050bae0a776,1,{{{{8,{c27},0,1,0,1}},0}}}},\
{{b64d9a44-1642-11d6-a3c7-0050bae0a776,0}}}}",
            ",0".repeat(25)
        );
        assert_eq!(
            upgrade_metadata_record("AccumulationRegister", &with_children).as_deref(),
            Some(expected.as_str())
        );
        assert!(upgrade_metadata_record("AccumulationRegister", &expected).is_none());
    }

    #[test]
    fn catalog_rev_47_derives_create_on_input_from_quick_choice() {
        let make_rev47 = |quick_choice: &str| {
            let mut slots = vec!["0"; 53];
            slots[0] = "47";
            slots[41] = quick_choice;
            format!("{{1,{{{}}},5,{{a,0}},{{b,0}},{{c,0}},{{d,0}},{{e,0}}}}", slots.join(","))
        };
        let qc0 = upgrade_legacy_history_owner(&make_rev47("0")).unwrap();
        assert!(qc0.contains(",2,{1,{0,0}},0,{1,2,0},0,0,0,0}"));
        let qc1 = upgrade_legacy_history_owner(&make_rev47("1")).unwrap();
        assert!(qc1.contains(",1,{1,{0,0}},0,{1,2,0},0,0,0,0}"));
    }

    #[test]
    fn owned_child_commands_upgrade_v0_envelope_v3_picture_and_all_four_owner_kinds() {
        let header = r#"{3,{1,0,765be5b9-dd4d-42b4-aa96-bcb954e68bed},"Run",{0},"",0,0,00000000-0000-0000-0000-000000000000,0}"#;
        let props_old = r#"{7,{3,0,{0},"",-1,-1,1,0},3,{0},1,{0,0,0},0,{1,062c107a-7aa0-4715-a1ab-b8a2223c18ba},{"Pattern"},HEADER,0,1}"#.replace("HEADER", header);
        let props_new = r#"{8,{4,0,{0},"",-1,-1,1,0,""},3,{0},1,{0,0,0},0,{1,062c107a-7aa0-4715-a1ab-b8a2223c18ba},{"Pattern"},HEADER,0,1}"#.replace("HEADER", header);
        let body_old = format!("{{0,{{2,0b27a2dd-0c2e-46f6-8040-a377a848902f,fe488f69-6d3d-4c63-b3a0-23057f97f942}},{props_old}}}");
        let body_new = format!("{{1,{{2,0b27a2dd-0c2e-46f6-8040-a377a848902f,fe488f69-6d3d-4c63-b3a0-23057f97f942}},{props_new}}}");

        // DataProcessor (shallow wrapper, N=5)
        let dp_old = format!("{{1,{{16}},5,{{a,0}},{{b,0}},{{c,0}},{{d,0}},{{45556acb-826a-4f73-898a-6025fc9536e1,1,{{{{0,{body_old}}},0}}}}}}");
        let dp_exp = format!("{{1,{{16}},5,{{a,0}},{{b,0}},{{c,0}},{{d,0}},{{45556acb-826a-4f73-898a-6025fc9536e1,1,{{{{0,{body_new}}},0}}}}}}");
        assert_eq!(upgrade_metadata_record("DataProcessor", &dp_old).as_deref(), Some(dp_exp.as_str()));
        assert!(upgrade_metadata_record("DataProcessor", &dp_exp).is_none());

        // InformationRegister (shallow wrapper, N=6)
        let ir_old = format!("{{1,{{29}},6,{{a,0}},{{b,0}},{{c,0}},{{d,0}},{{e,0}},{{b44ba719-945c-445c-8aab-1088fa4df16e,1,{{{{0,{body_old}}},0}}}}}}");
        let ir_exp = format!("{{1,{{29}},6,{{a,0}},{{b,0}},{{c,0}},{{d,0}},{{e,0}},{{b44ba719-945c-445c-8aab-1088fa4df16e,1,{{{{0,{body_new}}},0}}}}}}");
        assert_eq!(upgrade_metadata_record("InformationRegister", &ir_old).as_deref(), Some(ir_exp.as_str()));
        assert!(upgrade_metadata_record("InformationRegister", &ir_exp).is_none());

        // ChartOfCharacteristicTypes (deep wrapper, N=5, chained after plan owner 32 -> 34)
        let cct_owner_old = format!("{{32{}}}", ",0".repeat(55));
        let cct_old = format!("{{1,{cct_owner_old},5,{{a,0}},{{b,0}},{{c,0}},{{d,0}},{{95b5e1d4-abfa-4a16-818d-a5b07b7d3f73,1,{{{{0,{{0,0,0,{body_old}}}}},0}}}}}}");
        let cct_up = upgrade_metadata_record("ChartOfCharacteristicTypes", &cct_old).unwrap();
        assert!(cct_up.starts_with("{1,{34,"));
        assert!(cct_up.contains(&body_new));
        assert!(upgrade_metadata_record("ChartOfCharacteristicTypes", &cct_up).is_none());
    }

    #[test]
    fn legacy_calc_chart_preserves_nondefault_modern_section_and_attribute_fields() {
        let p = format!("{{27,{{2,0,0}}{}}}", ",0".repeat(21));
        let s = format!("{{11{}}}", ",0".repeat(8));
        let group = "888744e1-b616-11d4-9436-004095e12fc7";
        let attrs = format!("2,{{{{3,{p},2,0,0}},0}},{{{{4,{p},0,1,1,0,{{1,{NIL_UUID}}}}},0}}");
        let empty = child_wrapper_fixture(true, "31", "0", "0");
        let current = child_wrapper_fixture(true, "33", "0", "0");
        assert_eq!(upgrade_metadata_record("Task", &empty).as_deref(), Some(current.as_str()));
        assert!(upgrade_metadata_record("Task", &current).is_none());
        assert!(upgrade_metadata_record("Task", &empty.replace("{31,", "{32,")).is_none());
        let secs = format!("2,{{{{0,{s}}},1,{{{group},0}}}},{{{{1,{s},9}},1,{{{group},0}}}}");
        let old = child_wrapper_fixture(false, "35", &attrs, &secs);
        let expected = child_wrapper_fixture(false, "35",
            &attrs,
            &secs.replacen(&format!("{{0,{s}}}"), &format!("{{1,{s},5}}"), 1));
        assert_eq!(upgrade_metadata_record("ChartOfCalculationTypes", &old).as_deref(), Some(expected.as_str()));
        assert!(upgrade_metadata_record("ChartOfCalculationTypes", &expected).is_none());
        assert!(upgrade_metadata_record("Task", &old).is_none());
        assert!(upgrade_metadata_record("ChartOfCalculationTypes", &old.replacen("{11,", "{10,", 1)).is_none());
        assert!(upgrade_metadata_record("ChartOfCalculationTypes", &old.replacen(group, "broken", 1)).is_none());
        assert!(upgrade_metadata_record("ChartOfCalculationTypes",
            &child_wrapper_fixture(false, "35", &attrs, "0")).is_none());
    }
}
