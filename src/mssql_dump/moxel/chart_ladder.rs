//! Section splitter and revision normalization ladder for MOXCEL `Chart` payloads.
//!
//! Keeps revision-specific layout deltas (`53`/`54-short -> 54-long`,
//! `61 -> 64 -> 71 -> 73 -> 74`, `75 -> 74`, and sparse data-source tail
//! profiles) out of the semantic chart decoder in `moxel.rs`.

use std::borrow::Cow;

use super::{
    MAX_MOXEL_CHART_POINTS, compact_moxel_chart_token, format_legacy_moxel_chart_rectangle_decimal,
    moxel_chart_fraction_to_percent, moxel_chart_marker, parse_moxel_chart_bool,
    parse_moxel_chart_color, parse_moxel_chart_localized, parse_moxel_chart_usize,
    split_1c_braced_fields, validate_moxel_chart_v74_post_axes_tail,
    validate_moxel_chart_v74_scale_id_list,
};

const LEGACY_53_54_BORDER_CANONICAL: &str =
    "{3,0,{0},0,0,0,48312c09-257f-4b29-b280-284dd89efc1e}";
const NIL_UUID: &str = "00000000-0000-0000-0000-000000000000";

const SCALE_TITLE_AREA_REV1: &str = "{1,4,0.5,0.5,{7,3,0,1,100},{3,4,{0}},{3,4,{0}},1,\
{3,0,{0},0,1,0,48312c09-257f-4b29-b280-284dd89efc1e},{3,4,{0}},4,2,0}";

const SCALE_REV0_CANONICAL: &str = "{0,0,0,2,{1,0},{0,4,0.5,0.5,{7,3,0,1,100},\
{3,4,{0}},{3,4,{0}},1,{3,0,{0},0,1,0,48312c09-257f-4b29-b280-284dd89efc1e},{3,4,{0}},4}}";

const DEFAULT_SCALE_REV2: &str = "{2,0,0,2,{1,0},{1,4,0.5,0.5,{7,3,0,1,100},{3,4,{0}},{3,4,{0}},1,\
{3,0,{0},0,1,0,48312c09-257f-4b29-b280-284dd89efc1e},{3,4,{0}},4,2,0},\
2,0,0,{3,4,{0}},{7,3,0,1,100},{3,4,{0}},2,{1,0},0,{3,4,{0}},0,0,0,0,0,0}";

/// Physical revision tag carried in `data[0]` of a MOXCEL `{ {11}, {rev, ...} }` chart.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ChartSourceRev {
    V47,
    V53,
    V54,
    V61,
    V64,
    V71,
    V73,
    V74,
    V75,
}

impl ChartSourceRev {
    pub(super) fn parse(token: &str) -> Option<Self> {
        match token.trim() {
            "47" => Some(Self::V47),
            "53" => Some(Self::V53),
            "54" => Some(Self::V54),
            "61" => Some(Self::V61),
            "64" => Some(Self::V64),
            "71" => Some(Self::V71),
            "73" => Some(Self::V73),
            "74" => Some(Self::V74),
            "75" => Some(Self::V75),
            _ => None,
        }
    }

    pub(super) const fn is_legacy_47_54(self) -> bool {
        matches!(self, Self::V47 | Self::V53 | Self::V54)
    }

    const fn inline_tail_prefix_len(self) -> usize {
        if self.is_legacy_47_54() { 101 } else { 100 }
    }

    const fn v73_75_post_base_len(self) -> Option<usize> {
        match self {
            Self::V73 => Some(91),
            Self::V74 => Some(97),
            Self::V75 => Some(105),
            Self::V47 | Self::V53 | Self::V54 | Self::V61 | Self::V64 | Self::V71 => None,
        }
    }
}

/// Dispatch decision for the `47 / 53 / 54-short / 54-long` legacy parser path.
#[derive(Debug)]
pub(super) enum LegacyChartDispatch<'a> {
    /// Not a `47`/`53`/`54` chart; proceed to the modern ladder.
    NotLegacy,
    /// Ready for `parse_moxel_chart_legacy_47_54` (either borrowed verbatim or normalized).
    Legacy(Cow<'a, [&'a str]>),
    /// Recognized `53` or `54-short` profile failed strict admission; fail closed with no fallback.
    Invalid,
}

/// Normalizes `rev 53` and `rev 54-short` (both proven 0×0 profiles) into the
/// 142-token `rev 54-long` layout consumed by `parse_moxel_chart_legacy_47_54`,
/// while forwarding original `47` and `54-long` untouched.
pub(super) fn dispatch_legacy_47_54<'a>(data: &'a [&'a str]) -> LegacyChartDispatch<'a> {
    let Some(rev) = data.first().map(|token| token.trim()) else {
        return LegacyChartDispatch::NotLegacy;
    };
    match rev {
        "47" => LegacyChartDispatch::Legacy(Cow::Borrowed(data)),
        "53" => match normalize_v53_to_legacy_54_long(data) {
            Some(upgraded) => LegacyChartDispatch::Legacy(Cow::Owned(upgraded)),
            None => LegacyChartDispatch::Invalid,
        },
        "54" => {
            if data.len() == 141 {
                match normalize_v54_short_to_legacy_54_long(data) {
                    Some(upgraded) => LegacyChartDispatch::Legacy(Cow::Owned(upgraded)),
                    None => LegacyChartDispatch::Invalid,
                }
            } else {
                LegacyChartDispatch::Legacy(Cow::Borrowed(data))
            }
        }
        _ => LegacyChartDispatch::NotLegacy,
    }
}

fn validate_empty_0x0_prefix(
    header: &[&str],
    points_header: &[&str],
    tail: &[&str],
) -> Option<()> {
    if header.len() < 5 || points_header.len() < 2 || tail.len() < 4 {
        return None;
    }
    if header[1].trim() != "1"
        || header[2].trim() != "0"
        || header[3].trim() != "1"
        || header[4].trim() != "0"
        || points_header[0].trim() != "1"
        || points_header[1].trim() != "0"
        || tail[0].trim() != "-1"
        || tail[1].trim() != "0"
        || tail[2].trim() != "6"
        || tail[3].trim() != "0"
    {
        return None;
    }
    Some(())
}

fn normalize_v53_to_legacy_54_long<'a>(data: &'a [&'a str]) -> Option<Vec<&'a str>> {
    // Physical rev 53: strictly 0x0 (h = 18), t.len = 121 (cut = 101, q.len = 20), total = 139.
    if data.len() != 139 {
        return None;
    }
    let header = data.get(..5)?;
    let points_header = data.get(16..18)?;
    let tail = data.get(18..)?;
    validate_empty_0x0_prefix(header, points_header, tail)?;

    if tail.get(94)?.trim() != "1"
        || compact_moxel_chart_token(tail.get(95)?) != "{0}"
        || compact_moxel_chart_token(tail.get(96)?) != "{3,3,{-22}}"
        || compact_moxel_chart_token(tail.get(97)?) != LEGACY_53_54_BORDER_CANONICAL
        || tail.get(98)?.trim() != "\"\""
        || tail.get(99)?.trim() != "0"
        || tail.get(100)?.trim() != "1"
    {
        return None;
    }
    let q = tail.get(101..)?;
    if q.len() != 20
        || q[0].trim() != "0"
        || q[1].trim() != "0"
        || q[7].trim() != "0"
        || q[8].trim() != "0"
        || q[9].trim() != "0"
    {
        return None;
    }

    let mut upgraded = Vec::with_capacity(142);
    upgraded.extend_from_slice(data);
    upgraded[0] = "54";
    upgraded.extend(["0", "0", NIL_UUID]);
    Some(upgraded)
}

fn normalize_v54_short_to_legacy_54_long<'a>(data: &'a [&'a str]) -> Option<Vec<&'a str>> {
    // Physical rev 54-short: strictly 0x0 (h = 18), t.len = 123 (cut = 100, q.len = 23), total = 141.
    if data.len() != 141 {
        return None;
    }
    let header = data.get(..5)?;
    let points_header = data.get(16..18)?;
    let tail = data.get(18..)?;
    validate_empty_0x0_prefix(header, points_header, tail)?;

    if tail.get(94)?.trim() != "0"
        || compact_moxel_chart_token(tail.get(95)?) != "{3,3,{-22}}"
        || compact_moxel_chart_token(tail.get(96)?) != LEGACY_53_54_BORDER_CANONICAL
        || tail.get(97)?.trim() != "\"\""
        || tail.get(98)?.trim() != "0"
        || tail.get(99)?.trim() != "1"
    {
        return None;
    }
    let q = tail.get(100..)?;
    if q.len() != 23
        || q[0].trim() != "0"
        || q[1].trim() != "0"
        || q[7].trim() != "0"
        || q[8].trim() != "0"
        || q[9].trim() != "0"
        || q[20].trim() != "0"
        || q[21].trim() != "0"
        || q[22].trim() != NIL_UUID
    {
        return None;
    }

    let mut upgraded = Vec::with_capacity(142);
    upgraded.extend_from_slice(&data[..18 + 94]);
    upgraded.extend(["1", "{0}"]);
    upgraded.extend_from_slice(&data[18 + 95..]);
    Some(upgraded)
}

/// Physical layout of the chart's tail behind `tail[98]`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ChartTailKind {
    /// Standard inline layout (`tail[98] == "0"`): `tail[99]` is `isRandomizedNewValues`,
    /// followed by `3 * S * P` inline data triples and inline `post` (including trailing `S * P`).
    Inline,
    /// Sparse data-source layout (`tail[98] == "1"` on rev `73`/`74`): `tail[99]` is already
    /// `post[0]`, with no `isRandomizedNewValues`, no `3 * S * P` triples, and no trailing `S * P`.
    Sparse,
}

/// Physical sections of a MOXCEL chart record sliced from `data` without cloning.
#[derive(Clone, Debug)]
pub(super) struct ChartSections<'a> {
    pub(super) source_rev: ChartSourceRev,
    pub(super) tail_kind: ChartTailKind,
    pub(super) header: &'a [&'a str],
    pub(super) series: &'a [&'a str],
    pub(super) extra_series: &'a [&'a str],
    pub(super) points_header: &'a [&'a str],
    pub(super) points: &'a [&'a str],
    pub(super) series_count: usize,
    pub(super) point_count: usize,
    /// Front metadata plus inline `3 * S * P` data triples (excluding `post`),
    /// or `front[0..99]` for `ChartTailKind::Sparse`.
    pub(super) tail: &'a [&'a str],
    /// Physical `post` section (`q` for legacy 47/53/54).
    pub(super) post: &'a [&'a str],
}

/// Canonical `rev 74` chart view ready for `decode_moxel_chart_v74`.
pub(super) struct CanonicalChartV74<'a> {
    pub(super) raw: ChartSections<'a>,
    pub(super) post: Cow<'a, [&'a str]>,
    pub(super) scale_id_count: usize,
    pub(super) axes_position: usize,
    pub(super) legend_start: usize,
    pub(super) rectangle_start: usize,
}

/// Splits raw `data` tokens into validated structural chart sections.
pub(super) fn split_chart_sections<'a>(data: &'a [&'a str]) -> Option<ChartSections<'a>> {
    let source_rev = ChartSourceRev::parse(data.first()?)?;
    if !source_rev.is_legacy_47_54() && data.len() > MAX_MOXEL_CHART_POINTS * 16 {
        return None;
    }
    let header = data.get(..5)?;
    let series_count = parse_moxel_chart_usize(header[4])?;
    let series_slots = series_count.checked_mul(11)?;
    if series_slots > data.len() {
        return None;
    }
    let series_end = 5usize.checked_add(series_slots)?;
    let series = data.get(5..series_end)?;
    let extra_end = series_end.checked_add(11)?;
    let extra_series = data.get(series_end..extra_end)?;
    let points_header_end = extra_end.checked_add(2)?;
    let points_header = data.get(extra_end..points_header_end)?;
    let point_count = parse_moxel_chart_usize(points_header[1])?;
    if point_count > MAX_MOXEL_CHART_POINTS {
        return None;
    }
    let points_slots = point_count.checked_mul(11)?;
    let points_end = points_header_end.checked_add(points_slots)?;
    let points = data.get(points_header_end..points_end)?;

    let raw_tail = data.get(points_end..)?;
    let tail_kind = if source_rev.is_legacy_47_54() {
        ChartTailKind::Inline
    } else {
        match raw_tail.get(98)?.trim() {
            "0" => ChartTailKind::Inline,
            "1" if matches!(source_rev, ChartSourceRev::V73 | ChartSourceRev::V74) => {
                if series_count == 0 || point_count == 0 {
                    return None;
                }
                ChartTailKind::Sparse
            }
            _ => return None,
        }
    };

    let post_start = match tail_kind {
        ChartTailKind::Inline => {
            let real_data_slots = series_count.checked_mul(point_count)?.checked_mul(3)?;
            source_rev
                .inline_tail_prefix_len()
                .checked_add(real_data_slots)?
        }
        ChartTailKind::Sparse => 99usize,
    };
    if post_start > raw_tail.len() {
        return None;
    }
    let (tail, post) = raw_tail.split_at(post_start);
    Some(ChartSections {
        source_rev,
        tail_kind,
        header,
        series,
        extra_series,
        points_header,
        points,
        series_count,
        point_count,
        tail,
        post,
    })
}

fn expected_post_len(
    base_len: usize,
    tail_kind: ChartTailKind,
    series_count: usize,
    point_count: usize,
    scale_id_count: usize,
) -> Option<usize> {
    let base_minus_one = base_len.checked_sub(1)?;
    let sp_tail = match tail_kind {
        ChartTailKind::Inline => series_count.checked_mul(point_count)?,
        ChartTailKind::Sparse => 0,
    };
    base_minus_one
        .checked_add(2usize.checked_mul(series_count)?)?
        .checked_add(point_count)?
        .checked_add(scale_id_count)?
        .checked_add(sp_tail)
}

fn build_scale_rev2(orientation: &str, label_format: &str) -> String {
    format!(
        "{{2,0,0,2,{{1,0}},{SCALE_TITLE_AREA_REV1},2,0,0,{{3,4,{{0}}}},{{7,3,0,1,100}},{{3,4,{{0}}}},{orientation},{label_format},0,{{3,4,{{0}}}},0,0,0,0,0,0}}"
    )
}

fn build_palette_record(code: &str) -> String {
    format!("{{0,{code},{{3,4,{{0}}}},{{3,4,{{0}}}},0,0}}")
}

fn build_legend_series_rev74(color: &str, marker: &str) -> String {
    format!(
        "{{{},{},0,0,0,\"\",{{1,0}},{{1,0}},{{1,0}},0}}",
        color.trim(),
        marker.trim()
    )
}

fn validate_historical_61_71_common(raw: &ChartSections<'_>) -> Option<(usize, usize)> {
    if raw.tail_kind != ChartTailKind::Inline {
        return None;
    }
    let s = raw.series_count;
    let p = raw.point_count;
    match (raw.source_rev, s, p) {
        (ChartSourceRev::V71 | ChartSourceRev::V64 | ChartSourceRev::V61, 0, 0) => {
            validate_empty_0x0_prefix(raw.header, raw.points_header, raw.tail)?;
        }
        (ChartSourceRev::V61, 1, 1) => {
            if raw.header[3].trim() != "1"
                || raw.points_header[0].trim() != "1"
                || raw.tail[0].trim() != "0"
                || raw.tail[1].trim() != "0"
                || raw.tail[2].trim() != "38"
                || raw.tail[3].trim() != "0"
                || raw.series.get(4)?.trim() != "1"
                || raw.points.get(1)?.trim() != "1"
            {
                return None;
            }
        }
        _ => return None,
    }

    // Common front guards for historical 61/64/71 profiles.
    if raw.tail.get(26)?.trim() != "0"
        || raw.tail.get(45)?.trim() != "0"
        || raw.tail.get(55)?.trim() != "0"
        || raw.tail.get(81)?.trim() != "1"
        || raw.tail.get(94)?.trim() != "0"
        || compact_moxel_chart_token(raw.tail.get(95)?) != "{3,3,{-22}}"
        || raw.tail.get(97)?.trim() != "\"\""
        || raw.tail.get(98)?.trim() != "0"
        || raw.tail.get(99)?.trim() != "1"
    {
        return None;
    }

    let q = raw.post;
    if q.len() < 26 {
        return None;
    }
    match raw.source_rev {
        ChartSourceRev::V61 | ChartSourceRev::V71 => {
            if q[0].trim() != "14" || q[1].trim() != "2" {
                return None;
            }
        }
        ChartSourceRev::V64 => {
            if q[0].trim() != "0" || q[1].trim() != "0" {
                return None;
            }
        }
        _ => return None,
    }

    let t7 = parse_moxel_chart_bool(q.get(7)?)?;
    let t8 = parse_moxel_chart_bool(q.get(8)?)?;
    let t9 = parse_moxel_chart_bool(q.get(9)?)?;
    if t7 != t8 || t7 != t9 {
        return None;
    }
    if q.get(10)?.trim() != "0"
        || q.get(11)?.trim() != "0"
        || q.get(12)?.trim() != "95"
        || moxel_chart_fraction_to_percent(q.get(13)?)?.as_str() != "10"
        || moxel_chart_fraction_to_percent(q.get(14)?)?.as_str() != "10"
        || moxel_chart_fraction_to_percent(q.get(15)?)?.as_str() != "3"
        || q.get(20)?.trim() != "0"
        || q.get(22)?.trim() != NIL_UUID
    {
        return None;
    }

    let scale_id_count = parse_moxel_chart_usize(q.get(23)?)?;
    let n_allowed = match raw.source_rev {
        ChartSourceRev::V61 | ChartSourceRev::V64 => scale_id_count == 0,
        ChartSourceRev::V71 => scale_id_count <= 1,
        _ => false,
    };
    if !n_allowed {
        return None;
    }
    validate_moxel_chart_v74_scale_id_list(q, s, scale_id_count)?;

    let axes_position = 26usize.checked_add(s)?.checked_add(scale_id_count)?;
    validate_moxel_chart_v74_post_axes_tail(q, axes_position)?;
    if compact_moxel_chart_token(q.get(axes_position.checked_add(17)?)?) != "{3,4,{0}}" {
        return None;
    }

    Some((scale_id_count, axes_position))
}

fn upgrade_v71_post(raw: &ChartSections<'_>, storage: &mut Vec<String>) -> Option<(usize, usize)> {
    let (scale_id_count, axes_position) = validate_historical_61_71_common(raw)?;
    let q = raw.post;
    let legend_start = axes_position.checked_add(20)?;
    let rectangle_start = legend_start.checked_add(16)?;
    if q.len() != rectangle_start.checked_add(25)? {
        return None;
    }
    // Validate `q[21]` as unsigned rebuildTime without modulo normalization.
    parse_moxel_chart_usize(q.get(21)?)?;

    // Upgrade 3 rev-1 scales (21 fields, f0=1, f8=0) -> rev-2 (22 fields, f0=2, +trailing 0).
    let mut upgraded_scales = Vec::with_capacity(3);
    for i in 0..3usize {
        let fields = split_1c_braced_fields(q.get(axes_position + 12 + i)?, 0)?;
        if fields.len() != 21 || fields[0].trim() != "1" || fields[8].trim() != "0" {
            return None;
        }
        upgraded_scales.push(format!("{{2,{},0}}", fields[1..].join(",")));
    }

    // Upgrade sole extra-series legend entry from rev-71 2-tuple -> rev-74 10-tuple.
    let legend_fields = split_1c_braced_fields(q.get(legend_start)?, 0)?;
    if legend_fields.len() != 2 {
        return None;
    }
    parse_moxel_chart_color(legend_fields[0])?;
    moxel_chart_marker(legend_fields[1])?;
    let upgraded_legend = build_legend_series_rev74(legend_fields[0], legend_fields[1]);

    // Validate 12 cache numbers, 3 placement codes (1, 5, 1), 4 `{0,0}` tuples, and rev-71 tail.
    for idx in legend_start + 1..rectangle_start - 3 {
        if !q.get(idx)?.trim().parse::<f64>().ok()?.is_finite() {
            return None;
        }
    }
    if q.get(rectangle_start - 3)?.trim() != "1"
        || q.get(rectangle_start - 2)?.trim() != "5"
        || q.get(rectangle_start - 1)?.trim() != "1"
    {
        return None;
    }
    for idx in rectangle_start + 12..rectangle_start + 16 {
        if compact_moxel_chart_token(q.get(idx)?) != "{0,0}" {
            return None;
        }
    }
    if q.get(rectangle_start + 18)?.trim() != "0"
        || q.get(rectangle_start + 19)?.trim() != "0"
        || compact_moxel_chart_token(q.get(rectangle_start + 20)?) != "{0,0,0,0,0}"
        || compact_moxel_chart_token(q.get(rectangle_start + 21)?) != "{0,0,0,0}"
        || q.get(rectangle_start + 22)?.trim() != "0"
        || !q.get(rectangle_start + 23)?.trim().is_empty()
        || q.get(rectangle_start + 24)?.trim() != "60"
    {
        return None;
    }

    storage.clear();
    storage.reserve(q.len() + 9);
    for token in &q[..axes_position + 12] {
        storage.push((*token).to_string());
    }
    storage.extend(upgraded_scales);
    for token in &q[axes_position + 15..legend_start] {
        storage.push((*token).to_string());
    }
    storage.push(upgraded_legend);
    for token in &q[legend_start + 1..rectangle_start + 23] {
        storage.push((*token).to_string());
    }
    storage.push(String::new());
    storage.push("60".to_string());
    // 71 -> 73 (+3 canonical defaults) and 73 -> 74 (+6 zeros).
    storage.push(DEFAULT_SCALE_REV2.to_string());
    storage.push("{0,0,{0,1,0,1,0},0,0}".to_string());
    storage.push("0".to_string());
    for _ in 0..6 {
        storage.push("0".to_string());
    }

    Some((scale_id_count, axes_position))
}

fn upgrade_v64_or_v61_post(
    raw: &ChartSections<'_>,
    storage: &mut Vec<String>,
) -> Option<(usize, usize)> {
    let (scale_id_count, axes_position) = validate_historical_61_71_common(raw)?;
    let q = raw.post;
    let s = raw.series_count;
    let p = raw.point_count;
    let legend_start = axes_position.checked_add(20)?;

    let expected_physical_len = match raw.source_rev {
        ChartSourceRev::V64 => axes_position.checked_add(21)?,
        ChartSourceRev::V61 => axes_position.checked_add(20)?,
        _ => return None,
    };
    if q.len() != expected_physical_len {
        return None;
    }

    let show_title = parse_moxel_chart_bool(raw.tail.get(12)?)?;
    let show_legend = parse_moxel_chart_bool(raw.tail.get(13)?)?;
    if show_title != show_legend {
        return None;
    }

    let normalized_rebuild = match raw.source_rev {
        ChartSourceRev::V64 => {
            parse_moxel_chart_usize(q.get(21)?)?;
            q[21].trim().to_string()
        }
        ChartSourceRev::V61 => {
            let raw_rebuild: u64 = q.get(21)?.trim().parse().ok()?;
            if !matches!(raw_rebuild / 10_000_000, 0 | 112) {
                return None;
            }
            (raw_rebuild % 10_000_000).to_string()
        }
        _ => return None,
    };

    // All three rev-0 scales must match the proven compact default exactly.
    for i in 0..3usize {
        if compact_moxel_chart_token(q.get(axes_position + 12 + i)?) != SCALE_REV0_CANONICAL {
            return None;
        }
    }
    // Validate `tail[39]` before embedding verbatim into `valuesScale.labelFormat`.
    let values_fmt = raw.tail.get(39)?.trim();
    parse_moxel_chart_localized(values_fmt)?;

    // Validate and round all 12 legacy rectangle decimals `tail[82..94]` (15 significant digits).
    let mut rounded_rects = Vec::with_capacity(12);
    for idx in 82..94usize {
        rounded_rects.push(format_legacy_moxel_chart_rectangle_decimal(
            raw.tail.get(idx)?,
        )?);
    }

    // Build projected legend entries (`P` points + `S + 1` series).
    let mut legend_entries = Vec::with_capacity(p + s + 1);
    match raw.source_rev {
        ChartSourceRev::V64 => {
            let legend_fields = split_1c_braced_fields(q.get(legend_start)?, 0)?;
            if legend_fields.len() != 2 {
                return None;
            }
            parse_moxel_chart_color(legend_fields[0])?;
            moxel_chart_marker(legend_fields[1])?;
            legend_entries.push(build_legend_series_rev74(
                legend_fields[0],
                legend_fields[1],
            ));
        }
        ChartSourceRev::V61 => {
            for point in raw.points.chunks_exact(11) {
                if point[1].trim() != "1" {
                    return None;
                }
                parse_moxel_chart_color(point[3])?;
                moxel_chart_marker(point[5])?;
                legend_entries.push(format!("{{{}}}", point[3].trim()));
            }
            for series in raw
                .series
                .chunks_exact(11)
                .chain(std::iter::once(raw.extra_series))
            {
                parse_moxel_chart_color(series[0])?;
                moxel_chart_marker(series[2])?;
                legend_entries.push(build_legend_series_rev74(series[0], series[2]));
            }
        }
        _ => return None,
    }

    let sp = s.checked_mul(p)?;
    storage.clear();
    storage.reserve(96 + 2 * s + p + sp);

    for (idx, token) in q[..axes_position + 12].iter().enumerate() {
        if idx == 21 {
            storage.push(normalized_rebuild.clone());
        } else {
            storage.push((*token).to_string());
        }
    }
    // 3 projected rev-2 scales: points uses `q[1]` orientation, values uses `tail[39]` format.
    storage.push(build_scale_rev2(q[1].trim(), "{1,0}"));
    storage.push(build_scale_rev2("2", values_fmt));
    storage.push(build_scale_rev2("2", "{1,0}"));
    for token in &q[axes_position + 15..legend_start] {
        storage.push((*token).to_string());
    }
    storage.extend(legend_entries);

    // 12 non-published cache slots (copy of `tail[82..94]`) + 3 semantic placement codes.
    for idx in 82..94usize {
        storage.push(raw.tail[idx].to_string());
    }
    storage.push("1".to_string());
    storage.push(if show_legend { "5" } else { "6" }.to_string());
    storage.push(if show_title { "1" } else { "8" }.to_string());

    // 12 rounded rectangle decimals in wire order (left, top, right, bottom).
    storage.extend(rounded_rects);
    for _ in 0..4 {
        storage.push("{0,0}".to_string());
    }
    storage.push(build_palette_record(q[0].trim()));
    storage.push(build_palette_record("14"));
    storage.push("0".to_string());
    storage.push("0".to_string());
    storage.push("{0,0,0,0,0}".to_string());
    storage.push("{0,0,0,0}".to_string());
    storage.push("0".to_string());
    // Virtual non-published S*P inline placeholder for rev 61 1x1 so canonical `post`
    // matches rev 74 inline length without claiming rev 61 carries this slot on the wire.
    for _ in 0..sp {
        storage.push("{{1,{1,0},0},0}".to_string());
    }
    storage.push(String::new());
    storage.push("60".to_string());
    // 71 -> 73 (+3 canonical defaults) and 73 -> 74 (+6 zeros).
    storage.push(DEFAULT_SCALE_REV2.to_string());
    storage.push("{0,0,{0,1,0,1,0},0,0}".to_string());
    storage.push("0".to_string());
    for _ in 0..6 {
        storage.push("0".to_string());
    }

    Some((scale_id_count, axes_position))
}

/// Normalizes a `61` / `64` / `71` / `73` / `74` / `75` chart into a canonical
/// `rev 74` view backed by either borrowed slices (`74`/`75`), copied slice
/// references (`73`), or `upgraded_storage` owned by the caller (`61`/`64`/`71`).
pub(super) fn normalize_moxel_chart_to_canonical_v74<'a, 'b>(
    raw: ChartSections<'a>,
    upgraded_storage: &'b mut Vec<String>,
) -> Option<CanonicalChartV74<'b>>
where
    'a: 'b,
{
    let series_count = raw.series_count;
    let point_count = raw.point_count;

    if matches!(
        raw.source_rev,
        ChartSourceRev::V61 | ChartSourceRev::V64 | ChartSourceRev::V71
    ) {
        let (scale_id_count, axes_position) = match raw.source_rev {
            ChartSourceRev::V71 => upgrade_v71_post(&raw, upgraded_storage)?,
            ChartSourceRev::V64 | ChartSourceRev::V61 => {
                upgrade_v64_or_v61_post(&raw, upgraded_storage)?
            }
            _ => unreachable!(),
        };
        let expected_canonical_len = expected_post_len(
            97,
            raw.tail_kind,
            series_count,
            point_count,
            scale_id_count,
        )?;
        if upgraded_storage.len() != expected_canonical_len {
            return None;
        }
        let legend_start = axes_position.checked_add(20)?;
        let rectangle_start = axes_position
            .checked_add(36)?
            .checked_add(series_count)?
            .checked_add(point_count)?;
        let post_refs: Vec<&'b str> = upgraded_storage.iter().map(String::as_str).collect();
        return Some(CanonicalChartV74 {
            raw,
            post: Cow::Owned(post_refs),
            scale_id_count,
            axes_position,
            legend_start,
            rectangle_start,
        });
    }

    let physical_base = raw.source_rev.v73_75_post_base_len()?;
    let scale_id_count = parse_moxel_chart_usize(raw.post.get(23)?)?;

    // Strict scale-id count admission by physical layout:
    // - Inline: `N = S + 1`, plus the measured `S = P = N = 0` empty-chart form.
    // - Sparse: `N = 0` (bound candidate) or `N = S + 1` (unbound mode=true).
    let expected_full_n = series_count.checked_add(1)?;
    let n_allowed = match raw.tail_kind {
        ChartTailKind::Inline => {
            scale_id_count == expected_full_n
                || (series_count == 0 && point_count == 0 && scale_id_count == 0)
        }
        ChartTailKind::Sparse => scale_id_count == 0 || scale_id_count == expected_full_n,
    };
    if !n_allowed {
        return None;
    }

    let expected_physical_len = expected_post_len(
        physical_base,
        raw.tail_kind,
        series_count,
        point_count,
        scale_id_count,
    )?;
    if raw.post.len() != expected_physical_len {
        return None;
    }

    let post: Cow<'b, [&'b str]> = match raw.source_rev {
        ChartSourceRev::V73 => {
            let mut upgraded = Vec::with_capacity(raw.post.len() + 6);
            upgraded.extend_from_slice(raw.post);
            upgraded.extend(["0"; 6]);
            Cow::Owned(upgraded)
        }
        ChartSourceRev::V74 => Cow::Borrowed(raw.post),
        ChartSourceRev::V75 => {
            if raw.tail_kind != ChartTailKind::Inline {
                return None;
            }
            let keep_len = raw.post.len().checked_sub(8)?;
            let appended = raw.post.get(keep_len..)?;
            if !appended
                .iter()
                .all(|member| compact_moxel_chart_token(member) == "{3,4,{0}}")
            {
                return None;
            }
            Cow::Borrowed(&raw.post[..keep_len])
        }
        ChartSourceRev::V47
        | ChartSourceRev::V53
        | ChartSourceRev::V54
        | ChartSourceRev::V61
        | ChartSourceRev::V64
        | ChartSourceRev::V71 => return None,
    };

    let expected_canonical_len = expected_post_len(
        97,
        raw.tail_kind,
        series_count,
        point_count,
        scale_id_count,
    )?;
    if post.len() != expected_canonical_len {
        return None;
    }

    let axes_position = 26usize
        .checked_add(series_count)?
        .checked_add(scale_id_count)?;
    let legend_start = axes_position.checked_add(20)?;
    let rectangle_start = axes_position
        .checked_add(36)?
        .checked_add(series_count)?
        .checked_add(point_count)?;

    Some(CanonicalChartV74 {
        raw,
        post,
        scale_id_count,
        axes_position,
        legend_start,
        rectangle_start,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCALE_REV1_CANONICAL: &str = "{1,0,0,2,{1,0},{1,4,0.5,0.5,{7,3,0,1,100},{3,4,{0}},{3,4,{0}},1,\
{3,0,{0},0,1,0,48312c09-257f-4b29-b280-284dd89efc1e},{3,4,{0}},4,2,0},\
2,0,0,{3,4,{0}},{7,3,0,1,100},{3,4,{0}},2,{1,0},0,{3,4,{0}},0,0,0,0,0}";
    const SCALE_REV1_NIL_UUID_SHOW: &str = "{1,0,0,2,{1,0},{1,4,0.5,0.5,{7,3,0,1,100},{3,4,{0}},{3,4,{0}},1,\
{3,0,{0},0,1,0,00000000-0000-0000-0000-000000000000},{3,4,{0}},4,2,0},\
0,0,0,{3,4,{0}},{7,3,0,1,100},{3,4,{0}},2,{1,0},0,{3,4,{0}},0,0,0,0,0}";
    const AXIS_EMPTY: &str = "{0,0,{0,1,0,1,0},0,0}";
    const SOLID_LINE_1: &str = "{4,0,{0},1,1,0,e5cabe59-d992-4d31-8086-3116931aff81,0}";
    const SOLID_LINE_2: &str = "{4,0,{0},1,2,0,e5cabe59-d992-4d31-8086-3116931aff81,0}";
    const AUTO_FONT: &str = "{7,3,0,1,100}";
    const BORDER_WITHOUT: &str = "{3,0,{0},0,0,0,48312c09-257f-4b29-b280-284dd89efc1e}";
    const BORDER_SINGLE: &str = "{3,0,{0},1,1,0,48312c09-257f-4b29-b280-284dd89efc1e}";

    fn synthetic_chart_data(
        rev: &str,
        s: usize,
        p: usize,
        sparse: bool,
        n: usize,
        post_len: usize,
        v75_tail_override: Option<(usize, &str)>,
    ) -> Vec<String> {
        let mut data = Vec::new();
        data.push(rev.to_string());
        data.push("1".to_string());
        data.push("0".to_string());
        data.push("1".to_string());
        data.push(s.to_string());
        for _ in 0..(s + 1) * 11 {
            data.push("0".to_string());
        }
        data.push("1".to_string());
        data.push(p.to_string());
        for _ in 0..p * 11 {
            data.push("0".to_string());
        }
        let tail_start = data.len();
        let tail_len = if sparse { 99 } else { 100 + 3 * s * p };
        for _ in 0..tail_len {
            data.push("0".to_string());
        }
        data[tail_start + 98] = if sparse { "1" } else { "0" }.to_string();
        let post_start = data.len();
        for _ in 0..post_len {
            data.push("0".to_string());
        }
        if post_len > 23 {
            data[post_start + 23] = n.to_string();
        }
        if rev == "75" && post_len >= 8 {
            let tail_end = data.len() - 8;
            for i in 0..8 {
                data[tail_end + i] = "{3,4,{0}}".to_string();
            }
            if let Some((idx, val)) = v75_tail_override {
                data[tail_end + idx] = val.to_string();
            }
        }
        data
    }

    fn build_valid_front_tail(is_1x1_gauge: bool, show: bool, vs_format: &str) -> Vec<String> {
        let mut t = vec!["0".to_string(); 100];
        if is_1x1_gauge {
            t[0] = "0".to_string();
            t[1] = "0".to_string();
            t[2] = "38".to_string();
        } else {
            t[0] = "-1".to_string();
            t[1] = "0".to_string();
            t[2] = "6".to_string();
        }
        t[4] = "\", \"".to_string();
        t[5] = "4".to_string();
        t[6] = "{1,0}".to_string();
        t[7] = "{1,0}".to_string();
        t[8] = "{3,3,{-3}}".to_string();
        t[11] = "{1,0}".to_string();
        t[12] = if show { "1" } else { "0" }.to_string();
        t[13] = if show { "1" } else { "0" }.to_string();
        t[14] = BORDER_WITHOUT.to_string();
        t[15] = "{3,3,{-22}}".to_string();
        t[16] = BORDER_WITHOUT.to_string();
        t[17] = "{3,3,{-22}}".to_string();
        t[18] = BORDER_WITHOUT.to_string();
        t[19] = "{3,3,{-22}}".to_string();
        for slot in [21, 23, 25, 27, 28, 29, 30] {
            t[slot] = "{3,4,{0}}".to_string();
        }
        t[31] = AUTO_FONT.to_string();
        t[32] = AUTO_FONT.to_string();
        t[33] = AUTO_FONT.to_string();
        t[39] = vs_format.to_string();
        t[41] = SOLID_LINE_1.to_string();
        t[42] = "{3,0,{11119017}}".to_string();
        t[47] = "30".to_string();
        t[48] = "1".to_string();
        t[53] = "1".to_string();
        t[58] = "1".to_string();
        t[59] = "1".to_string();
        t[60] = "2".to_string();
        t[61] = "{1,0}".to_string();
        t[62] = "1".to_string();
        t[66] = "{3,0,{169}}".to_string();
        t[69] = "{1,0,0,0}".to_string();
        t[71] = "180".to_string();
        t[72] = "2".to_string();
        t[73] = "1".to_string();
        t[75] = "5".to_string();
        t[76] = "{3,0,{11119017}}".to_string();
        t[81] = "1".to_string();
        t[95] = "{3,3,{-22}}".to_string();
        t[96] = BORDER_WITHOUT.to_string();
        t[97] = "\"\"".to_string();
        t[98] = "0".to_string();
        t[99] = "1".to_string();
        t
    }

    fn build_valid_series(id: usize, color: &str, text: &str) -> Vec<String> {
        vec![
            color.to_string(),
            SOLID_LINE_2.to_string(),
            "3".to_string(),
            text.to_string(),
            "1".to_string(),
            "0".to_string(),
            "0".to_string(),
            id.to_string(),
            "{\"U\"}".to_string(),
            "{\"U\"}".to_string(),
            "0".to_string(),
        ]
    }

    fn build_valid_point(id: usize, color: &str) -> Vec<String> {
        vec![
            "{1,0}".to_string(),
            "1".to_string(),
            id.to_string(),
            color.to_string(),
            SOLID_LINE_1.to_string(),
            "3".to_string(),
            "0".to_string(),
            "0".to_string(),
            "{\"U\"}".to_string(),
            "{\"U\"}".to_string(),
            "0".to_string(),
        ]
    }

    fn build_q_prefix(q0: &str, q1: &str, trio: &str, rebuild: &str) -> Vec<String> {
        vec![
            q0.to_string(),
            q1.to_string(),
            AUTO_FONT.to_string(),
            "1".to_string(),
            "{3,4,{0}}".to_string(),
            BORDER_SINGLE.to_string(),
            "{3,4,{0}}".to_string(),
            trio.to_string(),
            trio.to_string(),
            trio.to_string(),
            "0".to_string(),
            "0".to_string(),
            "95".to_string(),
            "1e-1".to_string(),
            "1e-1".to_string(),
            "3e-2".to_string(),
            SOLID_LINE_1.to_string(),
            "{3,0,{0}}".to_string(),
            "2".to_string(),
            "255".to_string(),
            "0".to_string(),
            rebuild.to_string(),
            NIL_UUID.to_string(),
        ]
    }

    fn build_synthetic_v71(n: usize, cache_val: &str, rect_right: &str, nil_uuid_values: bool) -> Vec<String> {
        let mut data = vec![
            "71".to_string(),
            "1".to_string(),
            "0".to_string(),
            "1".to_string(),
            "0".to_string(),
        ];
        data.extend(build_valid_series(1, "{3,0,{11837108}}", "{1,1,{\"ru\",\"Сводная\"}}"));
        data.extend(["1".to_string(), "0".to_string()]);
        data.extend(build_valid_front_tail(false, true, "{1,0}"));
        data.extend(build_q_prefix("14", "2", "1", "0"));
        data.push(n.to_string());
        for _ in 0..n {
            data.push("{0,1,0}".to_string());
        }
        data.push("{0,0}".to_string());
        data.push("0".to_string());
        // axes + 10 literals + 3 scales + 5 trailing
        data.push(AXIS_EMPTY.to_string());
        data.push(AXIS_EMPTY.to_string());
        data.extend(["0", "0", "2", "-2", "1", "10", "1", "20", "0", "0"].map(str::to_string));
        data.push(SCALE_REV1_CANONICAL.to_string());
        data.push(
            if nil_uuid_values {
                SCALE_REV1_NIL_UUID_SHOW
            } else {
                SCALE_REV1_CANONICAL
            }
            .to_string(),
        );
        data.push(SCALE_REV1_CANONICAL.to_string());
        data.extend(["0", "0", "{3,4,{0}}", "{3,4,{0}}", "0"].map(str::to_string));
        // L0: extra legend 2-tuple
        data.push("{{3,4,{0}},4}".to_string());
        // 12 cache numbers
        for _ in 0..12 {
            data.push(cache_val.to_string());
        }
        // placements 1,5,1
        data.extend(["1", "5", "1"].map(str::to_string));
        // 12 actual rectangle coordinates (left, top, right, bottom)
        let mut rects = vec!["0".to_string(); 12];
        rects[2] = rect_right.to_string();
        data.extend(rects);
        for _ in 0..4 {
            data.push("{0,0}".to_string());
        }
        data.push(build_palette_record("14"));
        data.push(build_palette_record("1"));
        data.extend([
            "0".to_string(),
            "0".to_string(),
            "{0,0,0,0,0}".to_string(),
            "{0,0,0,0}".to_string(),
            "0".to_string(),
            String::new(),
            "60".to_string(),
        ]);
        data
    }

    fn build_synthetic_v64(show: bool) -> Vec<String> {
        let mut data = vec![
            "64".to_string(),
            "1".to_string(),
            "0".to_string(),
            "1".to_string(),
            "0".to_string(),
        ];
        data.extend(build_valid_series(1, "{3,0,{4163021}}", "{1,1,{\"ru\",\"Сводная\"}}"));
        data.extend(["1".to_string(), "0".to_string()]);
        let mut tail = build_valid_front_tail(false, show, "{1,0}");
        tail[84] = "1".to_string();
        tail[93] = "1".to_string();
        data.extend(tail);
        data.extend(build_q_prefix("0", "0", "0", "0"));
        data.push("0".to_string()); // N=0
        data.push("{0,0}".to_string());
        data.push("0".to_string());
        data.push(AXIS_EMPTY.to_string());
        data.push(AXIS_EMPTY.to_string());
        data.extend(["0", "0", "2", "-2", "1", "10", "1", "20", "0", "0"].map(str::to_string));
        for _ in 0..3 {
            data.push(SCALE_REV0_CANONICAL.to_string());
        }
        data.extend(["0", "0", "{3,4,{0}}", "{3,4,{0}}", "0"].map(str::to_string));
        data.push("{{3,0,{4163021}},3}".to_string());
        data
    }

    fn build_synthetic_v61(is_1x1: bool, rebuild: &str) -> Vec<String> {
        let mut data = if is_1x1 {
            vec![
                "61".to_string(),
                "21".to_string(),
                "19".to_string(),
                "1".to_string(),
                "1".to_string(),
            ]
        } else {
            vec![
                "61".to_string(),
                "1".to_string(),
                "0".to_string(),
                "1".to_string(),
                "0".to_string(),
            ]
        };
        if is_1x1 {
            data.extend(build_valid_series(2, "{3,0,{4737096}}", "{1,0}"));
        }
        data.extend(build_valid_series(1, "{3,0,{1644953}}", "{1,1,{\"ru\",\"Сводная\"}}"));
        data.push("1".to_string());
        data.push(if is_1x1 { "1" } else { "0" }.to_string());
        if is_1x1 {
            data.extend(build_valid_point(1, "{3,0,{3484368}}"));
        }
        let mut tail = build_valid_front_tail(
            is_1x1,
            !is_1x1,
            if is_1x1 {
                "{1,1,{\"ru\",\"ЧС=2; ЧН=\"}}"
            } else {
                "{1,0}"
            },
        );
        tail[86] = "0.8318042813455654".to_string();
        tail[87] = "0.1266666666666667".to_string();
        tail[90] = "0.8318042813455654".to_string();
        tail[93] = "0.8733333333333333".to_string();
        data.extend(tail);
        if is_1x1 {
            data.extend(["{\"N\",5.48}".to_string(), "{\"U\"}".to_string(), "\"\"".to_string()]);
        }
        data.extend(build_q_prefix("14", "2", "1", rebuild));
        data.push("0".to_string()); // N=0 even for 1x1
        for _ in 0..=(if is_1x1 { 1 } else { 0 }) {
            data.push("{0,0}".to_string());
        }
        data.push("0".to_string());
        data.push(AXIS_EMPTY.to_string());
        data.push(AXIS_EMPTY.to_string());
        data.extend(["0", "0", "2", "-2", "1", "10", "1", "20", "0", "0"].map(str::to_string));
        for _ in 0..3 {
            data.push(SCALE_REV0_CANONICAL.to_string());
        }
        data.extend(["0", "0", "{3,4,{0}}", "{3,4,{0}}", "0"].map(str::to_string));
        data
    }

    fn build_synthetic_v53_and_v54_short() -> (Vec<String>, Vec<String>) {
        let mut base_prefix = vec![
            "53".to_string(),
            "1".to_string(),
            "0".to_string(),
            "1".to_string(),
            "0".to_string(),
        ];
        base_prefix.extend(build_valid_series(1, "{3,0,{4163021}}", "{1,1,{\"ru\",\"Сводная\"}}"));
        base_prefix.extend(["1".to_string(), "0".to_string()]);
        let tail94 = build_valid_front_tail(false, false, "{1,0}")[..94].to_vec();
        base_prefix.extend(tail94);

        let q20 = build_q_prefix("0", "0", "0", "0")[..20].to_vec();

        let mut v53 = base_prefix.clone();
        v53.extend([
            "1".to_string(),
            "{0}".to_string(),
            "{3,3,{-22}}".to_string(),
            LEGACY_53_54_BORDER_CANONICAL.to_string(),
            "\"\"".to_string(),
            "0".to_string(),
            "1".to_string(),
        ]);
        v53.extend(q20.clone());

        let mut v54_short = base_prefix;
        v54_short[0] = "54".to_string();
        v54_short.extend([
            "0".to_string(),
            "{3,3,{-22}}".to_string(),
            LEGACY_53_54_BORDER_CANONICAL.to_string(),
            "\"\"".to_string(),
            "0".to_string(),
            "1".to_string(),
        ]);
        v54_short.extend(q20);
        v54_short.extend(["0".to_string(), "0".to_string(), NIL_UUID.to_string()]);

        (v53, v54_short)
    }

    #[test]
    fn normalizes_v53_and_v54_short_to_identical_legacy_54_long_and_rejects_bad_sentinels() {
        let (v53, v54_short) = build_synthetic_v53_and_v54_short();
        assert_eq!(v53.len(), 139);
        assert_eq!(v54_short.len(), 141);

        let refs53: Vec<&str> = v53.iter().map(String::as_str).collect();
        let refs54s: Vec<&str> = v54_short.iter().map(String::as_str).collect();

        let out53 = match dispatch_legacy_47_54(&refs53) {
            LegacyChartDispatch::Legacy(view) => view.into_owned(),
            other => panic!("expected Legacy for 53, got {other:?}"),
        };
        let out54s = match dispatch_legacy_47_54(&refs54s) {
            LegacyChartDispatch::Legacy(view) => view.into_owned(),
            other => panic!("expected Legacy for 54-short, got {other:?}"),
        };
        assert_eq!(out53.len(), 142);
        assert_eq!(out53, out54s);

        // +-1 length on 53 fails closed.
        let mut short53 = v53.clone();
        short53.pop();
        let refs: Vec<&str> = short53.iter().map(String::as_str).collect();
        assert!(matches!(dispatch_legacy_47_54(&refs), LegacyChartDispatch::Invalid));

        let mut long53 = v53.clone();
        long53.push("0".to_string());
        let refs: Vec<&str> = long53.iter().map(String::as_str).collect();
        assert!(matches!(dispatch_legacy_47_54(&refs), LegacyChartDispatch::Invalid));

        // Bad sentinel or non-nil q22 on 54-short fails closed.
        let mut bad_sentinel = v54_short.clone();
        bad_sentinel[18 + 94] = "1".to_string();
        let refs: Vec<&str> = bad_sentinel.iter().map(String::as_str).collect();
        assert!(matches!(dispatch_legacy_47_54(&refs), LegacyChartDispatch::Invalid));

        let mut non_nil_q22 = v54_short.clone();
        *non_nil_q22.last_mut().unwrap() = "48312c09-257f-4b29-b280-284dd89efc1e".to_string();
        let refs: Vec<&str> = non_nil_q22.iter().map(String::as_str).collect();
        assert!(matches!(dispatch_legacy_47_54(&refs), LegacyChartDispatch::Invalid));

        // Valid 54-long (142 tokens) with non-nil q22 is forwarded untouched (borrowed).
        let mut long54: Vec<String> = out54s.iter().map(|s| (*s).to_string()).collect();
        *long54.last_mut().unwrap() = "48312c09-257f-4b29-b280-284dd89efc1e".to_string();
        let refs: Vec<&str> = long54.iter().map(String::as_str).collect();
        assert!(matches!(
            dispatch_legacy_47_54(&refs),
            LegacyChartDispatch::Legacy(Cow::Borrowed(_))
        ));
    }

    #[test]
    fn normalizes_v71_with_metamorphic_cache_vs_rect_and_rejects_mutations() {
        for (n, nil_uuid) in [(0usize, false), (1usize, true)] {
            let owned = build_synthetic_v71(n, "0.166666666666666666666666667", "0.166666666666667", nil_uuid);
            let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
            let sections = split_chart_sections(&refs).expect("split 71");
            let mut storage = Vec::new();
            let canon = normalize_moxel_chart_to_canonical_v74(sections, &mut storage).expect("norm 71");
            assert_eq!(canon.scale_id_count, n);
            assert_eq!(canon.post.len(), 96 + n);
            assert_eq!(canon.axes_position, 26 + n);
            assert_eq!(canon.legend_start, 46 + n);
            assert_eq!(canon.rectangle_start, 62 + n);
            assert_eq!(canon.post[canon.rectangle_start + 2], "0.166666666666667");
        }

        // Metamorphic test: changing only cache leaves rendered XML identical;
        // changing R changes only the corresponding coordinate.
        let base_v71 = build_synthetic_v71(0, "0.111111111111111111", "0.166666666666667", false);
        let cache_v71 = build_synthetic_v71(0, "0.999999999999999999", "0.166666666666667", false);
        let rect_v71 = build_synthetic_v71(0, "0.111111111111111111", "0.25", false);

        let wrap = |tokens: &[String]| format!("{{{{11}},{{{}}}}}", tokens.join(","));
        let xml_base = super::super::parse_and_render_moxel_chart_for_test(&wrap(&base_v71))
            .expect("render base 71");
        let xml_cache = super::super::parse_and_render_moxel_chart_for_test(&wrap(&cache_v71))
            .expect("render cache 71");
        let xml_rect = super::super::parse_and_render_moxel_chart_for_test(&wrap(&rect_v71))
            .expect("render rect 71");
        assert_eq!(xml_base, xml_cache);
        assert_ne!(xml_base, xml_rect);
        assert!(xml_base.contains("<d3p1:right>0.166666666666667</d3p1:right>"));
        assert!(xml_rect.contains("<d3p1:right>0.25</d3p1:right>"));

        // Negative: +-1 length, wrong scale rev (f0!=1), bad f8!=0.
        let mut short = base_v71.clone();
        short.pop();
        let refs: Vec<&str> = short.iter().map(String::as_str).collect();
        let mut storage = Vec::new();
        assert!(
            normalize_moxel_chart_to_canonical_v74(split_chart_sections(&refs).unwrap(), &mut storage)
                .is_none()
        );

        let mut bad_scale_rev = base_v71.clone();
        let scale_idx = 18 + 100 + 26 + 12;
        bad_scale_rev[scale_idx] = SCALE_REV1_CANONICAL.replacen("{1,", "{2,", 1);
        let refs: Vec<&str> = bad_scale_rev.iter().map(String::as_str).collect();
        assert!(
            normalize_moxel_chart_to_canonical_v74(split_chart_sections(&refs).unwrap(), &mut storage)
                .is_none()
        );
    }

    #[test]
    fn normalizes_v64_and_v61_and_rejects_unproven_profiles() {
        let wrap = |tokens: &[String]| format!("{{{{11}},{{{}}}}}", tokens.join(","));

        // Rev 64: show=11 -> UseCoordinates; show=00 -> None; Palette8 + Horizontal + #A9A9A9.
        let v64_show = build_synthetic_v64(true);
        let xml64_show = super::super::parse_and_render_moxel_chart_for_test(&wrap(&v64_show))
            .expect("render 64 show=11");
        assert!(xml64_show.contains("<d3p1:scaleColor>#A9A9A9</d3p1:scaleColor>"));
        assert!(xml64_show.contains("<d3p1:colorPalette>Palette8</d3p1:colorPalette>"));
        assert!(xml64_show.contains("<d3p1:labelOrientation>Horizontal</d3p1:labelOrientation>"));
        assert!(xml64_show.contains("<d3p1:legendPlacement>UseCoordinates</d3p1:legendPlacement>"));

        let v64_hide = build_synthetic_v64(false);
        let xml64_hide = super::super::parse_and_render_moxel_chart_for_test(&wrap(&v64_hide))
            .expect("render 64 show=00");
        assert!(xml64_hide.contains("<d3p1:legendPlacement>None</d3p1:legendPlacement>"));
        assert!(xml64_hide.contains("<d3p1:titleAreaPlacement>None</d3p1:titleAreaPlacement>"));

        // Negative rev 64: mismatched show flags, bad scale0 rev, non-numeric geometry.
        let mut bad_show = v64_show.clone();
        bad_show[18 + 12] = "0".to_string();
        assert!(super::super::parse_and_render_moxel_chart_for_test(&wrap(&bad_show)).is_none());

        let mut bad_geom = v64_show.clone();
        bad_geom[18 + 84] = "NaN".to_string();
        assert!(super::super::parse_and_render_moxel_chart_for_test(&wrap(&bad_geom)).is_none());

        let mut bad_scale0 = v64_show.clone();
        bad_scale0[18 + 100 + 26 + 12] = SCALE_REV0_CANONICAL.replacen("{0,0,0,2", "{1,0,0,2", 1);
        assert!(super::super::parse_and_render_moxel_chart_for_test(&wrap(&bad_scale0)).is_none());

        // Rev 61 0x0 and 1x1 (rebuild 1128906422 -> 8906422, valuesScale.labelFormat from t39).
        let v61_0x0 = build_synthetic_v61(false, "0");
        let xml61_0 = super::super::parse_and_render_moxel_chart_for_test(&wrap(&v61_0x0))
            .expect("render 61 0x0");
        assert!(xml61_0.contains("<d3p1:rebuildTime>0</d3p1:rebuildTime>"));
        assert!(!xml61_0.contains("<d3p1:valuesScale>"));

        let v61_1x1 = build_synthetic_v61(true, "1128906422");
        let xml61_1 = super::super::parse_and_render_moxel_chart_for_test(&wrap(&v61_1x1))
            .expect("render 61 1x1");
        assert!(xml61_1.contains("<d3p1:rebuildTime>8906422</d3p1:rebuildTime>"));
        assert!(xml61_1.contains("<d3p1:valuesScale>"));
        assert!(xml61_1.contains("<v8:content>ЧС=2; ЧН=</v8:content>"));
        assert!(xml61_1.contains("<d3p1:left>0.831804281345565</d3p1:left>"));
        assert!(xml61_1.contains("<d3p1:color>#484848</d3p1:color>"));
        assert!(xml61_1.contains("<d3p1:color>#D02A35</d3p1:color>"));

        // Negative rev 61: q21 overflow, unproven high prefix, extra trailing legend token, point[1]=0.
        let v61_overflow = build_synthetic_v61(true, "99999999999999999999999999");
        assert!(super::super::parse_and_render_moxel_chart_for_test(&wrap(&v61_overflow)).is_none());

        let v61_bad_hi = build_synthetic_v61(true, "108906422");
        assert!(super::super::parse_and_render_moxel_chart_for_test(&wrap(&v61_bad_hi)).is_none());

        let mut v61_extra_legend = v61_0x0.clone();
        v61_extra_legend.push("{{3,0,{1644953}},3}".to_string());
        assert!(super::super::parse_and_render_moxel_chart_for_test(&wrap(&v61_extra_legend)).is_none());

        let mut v61_point_unchanged = v61_1x1.clone();
        // point starts at 5 + 2*11 + 2 = 29; point[1] is at 30.
        v61_point_unchanged[30] = "0".to_string();
        assert!(super::super::parse_and_render_moxel_chart_for_test(&wrap(&v61_point_unchanged)).is_none());
    }

    #[test]
    fn normalizes_v73_to_v74_across_dimensions_and_omitted_scale_id() {
        for (s, p, n) in [
            (0, 0, 1),
            (0, 0, 0),
            (0, 1, 1),
            (1, 0, 2),
            (1, 1, 2),
            (75, 5, 76),
        ] {
            let post_len = 90 + 2 * s + p + n + s * p;
            let owned = synthetic_chart_data("73", s, p, false, n, post_len, None);
            let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
            let sections = split_chart_sections(&refs).expect("split 73");
            let mut storage = Vec::new();
            let canon = normalize_moxel_chart_to_canonical_v74(sections, &mut storage).expect("norm 73");
            assert_eq!(canon.scale_id_count, n);
            assert_eq!(canon.post.len(), 96 + 2 * s + p + n + s * p);
            assert_eq!(&canon.post[canon.post.len() - 6..], &["0"; 6]);
            assert_eq!(canon.axes_position, 26 + s + n);
            assert_eq!(canon.legend_start, canon.axes_position + 20);
            assert_eq!(canon.rectangle_start, canon.axes_position + 36 + s + p);
        }

        // Inline N=0 with S>0 on rev 73/74/75 must remain rejected.
        for rev in ["73", "74", "75"] {
            let base = match rev {
                "73" => 90,
                "74" => 96,
                "75" => 104,
                _ => unreachable!(),
            };
            let post_len = base + 2 + 1 + 0 + 1;
            let owned = synthetic_chart_data(rev, 1, 1, false, 0, post_len, None);
            let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
            let sections = split_chart_sections(&refs).expect("split");
            let mut storage = Vec::new();
            assert!(
                normalize_moxel_chart_to_canonical_v74(sections, &mut storage).is_none(),
                "inline N=0 S=1 on rev {rev} must fail closed"
            );
        }

        // +-1 length on rev 73 must fail closed.
        for delta in [-1isize, 1isize] {
            let post_len = (91isize + delta) as usize;
            let owned = synthetic_chart_data("73", 0, 0, false, 1, post_len, None);
            let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
            let sections = split_chart_sections(&refs).expect("split");
            let mut storage = Vec::new();
            assert!(normalize_moxel_chart_to_canonical_v74(sections, &mut storage).is_none());
        }
    }

    #[test]
    fn normalizes_sparse_v73_and_v74_bound_and_unbound_profiles() {
        // ERP ba96c856 profile: rev 73, 4x2, N=0, physical post=100 -> canonical 106, A=30, L0=50, R=72.
        let erp = synthetic_chart_data("73", 4, 2, true, 0, 100, None);
        let refs: Vec<&str> = erp.iter().map(String::as_str).collect();
        let mut storage = Vec::new();
        let canon =
            normalize_moxel_chart_to_canonical_v74(split_chart_sections(&refs).unwrap(), &mut storage)
                .expect("ERP sparse 73");
        assert_eq!(canon.raw.tail_kind, ChartTailKind::Sparse);
        assert_eq!(canon.post.len(), 106);
        assert_eq!(canon.axes_position, 30);
        assert_eq!(canon.legend_start, 50);
        assert_eq!(canon.rectangle_start, 72);

        // БИТ.Строительство 072 profile: rev 74, 75x5, N=0, physical post=251, A=101, L0=121, R=217.
        let sparse_74 = synthetic_chart_data("74", 75, 5, true, 0, 251, None);
        let refs: Vec<&str> = sparse_74.iter().map(String::as_str).collect();
        let mut storage = Vec::new();
        let canon =
            normalize_moxel_chart_to_canonical_v74(split_chart_sections(&refs).unwrap(), &mut storage)
                .expect("БИТ.Строительство sparse 74");
        assert_eq!(canon.post.len(), 251);
        assert_eq!(canon.axes_position, 101);
        assert_eq!(canon.legend_start, 121);
        assert_eq!(canon.rectangle_start, 217);

        // Unbound G..J/L profile: rev 74, 1x1, N=2, physical post=101, A=29, L0=49, R=67.
        let unbound = synthetic_chart_data("74", 1, 1, true, 2, 101, None);
        let refs: Vec<&str> = unbound.iter().map(String::as_str).collect();
        let mut storage = Vec::new();
        let canon =
            normalize_moxel_chart_to_canonical_v74(split_chart_sections(&refs).unwrap(), &mut storage)
                .expect("unbound sparse 74");
        assert_eq!(canon.scale_id_count, 2);
        assert_eq!(canon.axes_position, 29);
        assert_eq!(canon.legend_start, 49);
        assert_eq!(canon.rectangle_start, 67);

        // Invalid N (neither 0 nor S+1) and rev 75 sparse fail closed.
        let bad_n = synthetic_chart_data("74", 4, 2, true, 2, 108, None);
        let refs: Vec<&str> = bad_n.iter().map(String::as_str).collect();
        let mut storage = Vec::new();
        assert!(
            normalize_moxel_chart_to_canonical_v74(split_chart_sections(&refs).unwrap(), &mut storage)
                .is_none()
        );

        let sparse75 = synthetic_chart_data("75", 1, 1, true, 2, 109, None);
        let refs: Vec<&str> = sparse75.iter().map(String::as_str).collect();
        assert!(split_chart_sections(&refs).is_none());
    }

    #[test]
    fn normalizes_v75_only_when_all_eight_trailing_colors_are_auto() {
        let post_len = 105 + 3 + 1 + 1;
        let owned = synthetic_chart_data("75", 1, 1, false, 2, post_len, None);
        let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
        let sections = split_chart_sections(&refs).expect("split 75");
        let mut storage = Vec::new();
        let canon = normalize_moxel_chart_to_canonical_v74(sections, &mut storage).expect("norm 75");
        assert_eq!(canon.post.len(), 97 + 3 + 1 + 1);

        // One non-auto color in any of the 8 trailing slots must fail closed.
        for bad_slot in 0..8 {
            let owned = synthetic_chart_data(
                "75",
                1,
                1,
                false,
                2,
                post_len,
                Some((bad_slot, "{3,0,{255}}")),
            );
            let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
            let sections = split_chart_sections(&refs).expect("split");
            let mut storage = Vec::new();
            assert!(
                normalize_moxel_chart_to_canonical_v74(sections, &mut storage).is_none(),
                "slot {bad_slot} non-auto color must fail closed"
            );
        }

        // 7 or 9 trailing colors (wrong post length) must fail closed.
        for bad_len in [post_len - 1, post_len + 1] {
            let owned = synthetic_chart_data("75", 1, 1, false, 2, bad_len, None);
            let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
            let sections = split_chart_sections(&refs).expect("split");
            let mut storage = Vec::new();
            assert!(normalize_moxel_chart_to_canonical_v74(sections, &mut storage).is_none());
        }
    }

    #[test]
    fn rejects_non_canonical_rev_spellings_and_unimplemented_revs() {
        for rev in ["073", "52", "55", "60", "62", "65", "70", "72", "76"] {
            let owned = synthetic_chart_data(rev, 0, 0, false, 1, 97, None);
            let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
            assert!(split_chart_sections(&refs).is_none(), "rev {rev} must fail closed");
        }
    }
}
