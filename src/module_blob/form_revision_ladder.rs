//! Grammar-aware revision migration ladder for historical managed form bodies
//! (`outer 2/3/4`, `root 28..49` -> canonical `outer 4`, `root 50`).
//!
//! Design invariants (see `docs/architecture/format-router-v2.md`):
//! - Strictly grammar-driven: containers are walked by declared count-prefixes,
//!   never by `exact_len` tables or blind recursive tag/len matchers.
//! - Item family comes solely from the parent's class UUID or named grammatical
//!   slot (`AutoCommandBar`, `ContextMenu`, `ExtendedTooltip`, `Addition`).
//! - Monotonic step-by-step ladders (`rev N -> N+1`); no build-identity checks.
//! - Root `>= 59` (8.5.1 V76) is NEVER downgraded here.
//! - Unknown `(family, rev)` or structurally inconsistent records return a hard
//!   error with exact path coordinates rather than silently corrupting the tree.

use anyhow::{Result, bail};

const MANAGED_ITEM_CLASS_UUID: &str = "02023637-7868-4a5f-8576-835a76e0c9ba";
const GROUP_CLASS_UUID: &str = "cd5394d0-7dda-4b56-8927-93ccbe967a01";
const FIELD_CLASS_UUID: &str = "77ffcc29-7f2d-4223-b22f-19666e7250ba";
const BUTTON_CLASS_UUID: &str = "a9f3b1ac-f51b-431e-b102-55a69acdecad";
const DECORATION_CLASS_UUID: &str = "3d3cb80c-508b-41fa-8a18-680cdf5f1712";
const TABLE_CLASS_UUID: &str = "143c00f7-a42d-4cd7-9189-88e4467dc768";
const ADDITION_CLASS_UUID: &str = "c5259a1d-518a-4afd-b98d-0176027e4feb";

const DEFAULT_VISIBLE_TUPLE: &str = r#"{0,{0,{"B",1},0}}"#;
const AUTO_FONT_V7: &str = "{7,3,0,1,100}";
const AUTO_COLOR: &str = "{3,4,{0}}";
const DEFAULT_BORDER: &str = "{3,0,{0},0,1,0,48312c09-257f-4b29-b280-284dd89efc1e}";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ItemFamily {
    Group,
    Field,
    Button,
    Decoration,
    Table,
    Addition,
}

impl ItemFamily {
    fn from_class_uuid(uuid: &str) -> Result<Self> {
        match uuid.trim() {
            GROUP_CLASS_UUID => Ok(Self::Group),
            FIELD_CLASS_UUID => Ok(Self::Field),
            BUTTON_CLASS_UUID => Ok(Self::Button),
            DECORATION_CLASS_UUID => Ok(Self::Decoration),
            TABLE_CLASS_UUID => Ok(Self::Table),
            ADDITION_CLASS_UUID => Ok(Self::Addition),
            other => bail!("unknown managed form item class UUID `{other}`"),
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Group => "Group",
            Self::Field => "Field",
            Self::Button => "Button",
            Self::Decoration => "Decoration",
            Self::Table => "Table",
            Self::Addition => "Addition",
        }
    }
}

/// Minimal brace-tree node preserving exact leaf tokens and quoted strings.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Node {
    Leaf(String),
    List(Vec<Node>),
}

impl Node {
    fn leaf(value: impl Into<String>) -> Self {
        Self::Leaf(value.into())
    }

    fn as_leaf(&self) -> Option<&str> {
        match self {
            Self::Leaf(v) => Some(v.as_str()),
            Self::List(_) => None,
        }
    }

    fn as_list(&self) -> Option<&[Node]> {
        match self {
            Self::List(v) => Some(v.as_slice()),
            Self::Leaf(_) => None,
        }
    }

    fn as_list_mut(&mut self) -> Option<&mut Vec<Node>> {
        match self {
            Self::List(v) => Some(v),
            Self::Leaf(_) => None,
        }
    }

    fn is(&self, expected: &str) -> bool {
        self.as_leaf() == Some(expected)
    }

    fn parse_usize(&self) -> Option<usize> {
        self.as_leaf()?.parse::<usize>().ok()
    }

    fn parse_i64(&self) -> Option<i64> {
        self.as_leaf()?.parse::<i64>().ok()
    }

    fn render(&self, out: &mut String) {
        match self {
            Self::Leaf(v) => out.push_str(v),
            Self::List(items) => {
                out.push('{');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    item.render(out);
                }
                out.push('}');
            }
        }
    }

    fn rendered(&self) -> String {
        let mut out = String::new();
        self.render(&mut out);
        out
    }
}

fn parse_node(text: &str, start: usize) -> Option<(Node, usize)> {
    let bytes = text.as_bytes();
    if bytes.get(start) != Some(&b'{') {
        return None;
    }
    let mut items = Vec::new();
    let mut current: Option<String> = Some(String::new());
    let mut index = start + 1;
    let mut quoted = false;
    while index < bytes.len() {
        let ch = text[index..].chars().next()?;
        let width = ch.len_utf8();
        if quoted {
            current.get_or_insert_with(String::new).push(ch);
            if ch == '"' {
                if bytes.get(index + 1) == Some(&b'"') {
                    current.get_or_insert_with(String::new).push('"');
                    index += 1;
                } else {
                    quoted = false;
                }
            }
        } else {
            match ch {
                '"' => {
                    quoted = true;
                    current.get_or_insert_with(String::new).push(ch);
                }
                '{' => {
                    let (node, next) = parse_node(text, index)?;
                    items.push(node);
                    current = None;
                    index = next;
                    continue;
                }
                ',' | '}' => {
                    if let Some(value) = current.take() {
                        items.push(Node::Leaf(value.trim().to_owned()));
                    }
                    if ch == '}' {
                        return Some((Node::List(items), index + 1));
                    }
                    current = Some(String::new());
                }
                '\r' | '\n' => {}
                _ => current.get_or_insert_with(String::new).push(ch),
            }
        }
        index += width;
    }
    None
}

fn parse_literal(value: &str) -> Node {
    if value.starts_with('{') {
        parse_node(value, 0)
            .map(|(n, _)| n)
            .unwrap_or_else(|| Node::leaf(value))
    } else {
        Node::leaf(value)
    }
}

fn unquote_1c_string(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
        trimmed[1..trimmed.len() - 1].replace("\"\"", "\"")
    } else {
        trimmed.to_owned()
    }
}

fn quote_1c_string(value: &str) -> String {
    format!("\"{}\"", value.replace('"', "\"\""))
}

fn is_uuid(value: &str) -> bool {
    value.len() == 36 && uuid::Uuid::parse_str(value).is_ok()
}

fn is_managed_item_node(node: &Node) -> bool {
    let Some(items) = node.as_list() else {
        return false;
    };
    items.len() >= 6
        && items[1]
            .as_list()
            .is_some_and(|id| id.len() == 2 && id[1].is(MANAGED_ITEM_CLASS_UUID))
}

struct IdAllocator {
    next_id: i64,
}

impl IdAllocator {
    fn from_form_body(body: &Node) -> Self {
        let mut max_id = 0i64;
        Self::scan_max_id(body, &mut max_id);
        Self {
            next_id: max_id + 1,
        }
    }

    fn scan_max_id(node: &Node, max_id: &mut i64) {
        let Some(items) = node.as_list() else {
            return;
        };
        if is_managed_item_node(node)
            && let Some(id_list) = items[1].as_list()
            && let Some(id) = id_list[0].parse_i64()
        {
            if id > *max_id {
                *max_id = id;
            }
        }
        for child in items {
            Self::scan_max_id(child, max_id);
        }
    }

    fn alloc(&mut self) -> i64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }
}

/// Synthesizes a standard canonical `ExtendedTooltip` (Decoration rev 12, kind 0)
/// when migrating older revisions (e.g. root 28 Button 19 / Field 30) that predate
/// extended tooltips.
fn synthesize_extended_tooltip(id: i64, owner_name: &str) -> Node {
    let tip_name = quote_1c_string(&format!("{owner_name}РасширеннаяПодсказка"));
    parse_literal(&format!(
        "{{12,{{{id},{MANAGED_ITEM_CLASS_UUID}}},0,0,0,0,{tip_name},{{1,0}},{{1,0}},1,0,0,2,2,\
         {AUTO_COLOR},{AUTO_FONT_V7},{{0,0,0}},1,\
         {{5,0,0,3,0,{{0,1,0}},{AUTO_COLOR},{AUTO_COLOR},{DEFAULT_BORDER}}},\
         0,1,2,{{1,0,0}},0,0,1,0,0,1,0,3,3,0,0}}"
    ))
}

/// Synthesizes a canonical empty `ContextMenu` (Group rev 22, kind 8) for
/// newly materialized table additions (Table rev 44 -> 47).
fn synthesize_context_menu(id: i64, owner_name: &str) -> Node {
    let menu_name = quote_1c_string(&format!("{owner_name}КонтекстноеМеню"));
    parse_literal(&format!(
        "{{22,{{{id},{MANAGED_ITEM_CLASS_UUID}}},0,0,0,8,{menu_name},{{1,0}},{{1,0}},0,1,0,0,0,2,2,\
         {AUTO_COLOR},{AUTO_FONT_V7},{{0,0,0}},1,{{1,1}},0,1,0,0,0,3,3,0}}"
    ))
}

/// Synthesizes one of the three canonical table `Addition` items (rev 5, kind 0/1/2)
/// when migrating Table rev 44 -> 47.
fn synthesize_table_addition(
    alloc: &mut IdAllocator,
    table_id: i64,
    table_name: &str,
    kind: u8,
) -> Node {
    let add_id = alloc.alloc();
    let cm_id = alloc.alloc();
    let tip_id = alloc.alloc();
    let suffix = match kind {
        0 => "СтрокаПоиска",
        1 => "СостояниеПросмотра",
        2 => "УправлениеПоиском",
        _ => unreachable!(),
    };
    let add_name_str = format!("{table_name}{suffix}");
    let add_name = quote_1c_string(&add_name_str);
    let cm = synthesize_context_menu(cm_id, &add_name_str).rendered();
    let tip = synthesize_extended_tooltip(tip_id, &add_name_str).rendered();
    let bag = match kind {
        0 => format!(
            "{{1,0,2,{AUTO_COLOR},{AUTO_COLOR},{AUTO_COLOR},{AUTO_FONT_V7},{{0,1,0}},1,0,0}}"
        ),
        1 => format!(
            "{{1,0,2,{AUTO_COLOR},{AUTO_COLOR},{AUTO_COLOR},{AUTO_COLOR},{AUTO_COLOR},\
             {AUTO_FONT_V7},{AUTO_FONT_V7},{DEFAULT_BORDER},3,{{0,1,0}},1,0,0}}"
        ),
        2 => format!(
            "{{1,0,{AUTO_COLOR},{AUTO_COLOR},{AUTO_COLOR},{AUTO_FONT_V7},{{0,1,0}},1,0,0,2}}"
        ),
        _ => unreachable!(),
    };
    parse_literal(&format!(
        "{{5,{{{add_id},{MANAGED_ITEM_CLASS_UUID}}},0,0,0,{kind},{add_name},{{1,0}},{{1,0}},\
         1,1,0,1,{bag},1,{cm},1,{tip},2,{{{table_id},{kind}}},0,3,3,0}}"
    ))
}

// ---------------------------------------------------------------------------
// Atomic slot normalizers (invoked ONLY at grammatically known slot positions)
// ---------------------------------------------------------------------------

/// Strips default visibility `{0,{0,{"B",1},0}}` at `flag_slot` and returns
/// `vis_offset` (`1` if a non-default visibility tuple remains, `0` otherwise).
fn normalize_visibility_slot(items: &mut Vec<Node>, flag_slot: usize) -> usize {
    if items.len() <= flag_slot + 1 {
        return 0;
    }
    if items[flag_slot].is("1") && items[flag_slot + 1].as_list().is_some() {
        if items[flag_slot + 1].rendered() == DEFAULT_VISIBLE_TUPLE {
            items[flag_slot] = Node::leaf("0");
            items.remove(flag_slot + 1);
            0
        } else {
            1
        }
    } else {
        0
    }
}

/// Upgrades an event list from legacy short (`{N, (uuid,name)*N}`) or legacy
/// closed (`{N, (uuid,name)*N, 0, 0}`) to canonical `{N, (uuid,name)*N, 1, 0, (uuid,0,1)*N}`.
fn upgrade_event_list(node: &mut Node) {
    let Some(items) = node.as_list_mut() else {
        return;
    };
    let Some(count) = items.first().and_then(Node::parse_usize) else {
        return;
    };
    let is_short = items.len() == 2 * count + 1;
    let is_legacy_closed = items.len() == 2 * count + 3
        && items[items.len() - 2].is("0")
        && items[items.len() - 1].is("0");
    if !is_short && !is_legacy_closed {
        return;
    }
    if !(0..count).all(|j| items[1 + 2 * j].as_leaf().is_some_and(is_uuid)) {
        return;
    }
    if is_short {
        items.extend([Node::leaf("0"), Node::leaf("0")]);
    }
    let handlers: Vec<Node> = (0..count).map(|j| items[1 + 2 * j].clone()).collect();
    let len = items.len();
    items[len - 2] = Node::leaf("1");
    items[len - 1] = Node::leaf("0");
    for handler in handlers {
        items.extend([handler, Node::leaf("0"), Node::leaf("1")]);
    }
}

/// Upgrades legacy font rev 6 (`{6,3,0,1}` AutoFont or 17-slot rev 6 font) to rev 7.
fn upgrade_font(node: &mut Node) {
    let Some(items) = node.as_list_mut() else {
        return;
    };
    if items.first().is_some_and(|v| v.is("6")) {
        if items.len() == 4 && items[1].is("3") && items[2].is("0") && items[3].is("1") {
            items[0] = Node::leaf("7");
            items.push(Node::leaf("100"));
        } else if items.len() >= 4 {
            items[0] = Node::leaf("7");
            items.push(Node::leaf("100"));
        }
    }
}

/// Upgrades legacy picture tuple rev 3 (8 members) -> rev 4 (9 members, trailing `""`).
fn upgrade_picture(node: &mut Node) {
    let Some(items) = node.as_list_mut() else {
        return;
    };
    if items.len() == 8 && items[0].is("3") {
        items[0] = Node::leaf("4");
        items.push(Node::leaf("\"\""));
    }
}

/// Upgrades a ChoiceList (`{1,0}` -> `{3,0}`; for `{3,N,(str,item)*N,(flag,pic)*N}`
/// upgrades any embedded legacy rev-3 picture tuples to rev-4).
fn upgrade_choice_list(node: &mut Node) {
    let Some(items) = node.as_list_mut() else {
        return;
    };
    if items.len() == 2 && items[0].is("1") && items[1].is("0") {
        items[0] = Node::leaf("3");
        return;
    }
    if items.len() >= 2
        && items[0].is("3")
        && let Some(count) = items[1].parse_usize()
    {
        let pics_start = 2 + 2 * count;
        if items.len() == pics_start + count {
            for pic_holder in &mut items[pics_start..] {
                if let Some(pair) = pic_holder.as_list_mut()
                    && pair.len() == 2
                {
                    upgrade_picture(&mut pair[1]);
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Command ladder: rev 6 -> 7 -> 8 -> 9
// ---------------------------------------------------------------------------

fn upgrade_command(node: &mut Node, path: &str) -> Result<()> {
    let Some(items) = node.as_list_mut() else {
        bail!("{path}: command record is not a brace list");
    };
    let rev = items
        .first()
        .and_then(Node::parse_usize)
        .ok_or_else(|| anyhow::anyhow!("{path}: command missing numeric revision"))?;
    if let Some(pic) = items.get_mut(7) {
        upgrade_picture(pic);
    }
    let mut cur = rev;
    while cur < 9 {
        match cur {
            6 => {
                if items.len() != 13 {
                    bail!("{path}: Command rev 6 expected 13 slots, got {}", items.len());
                }
                items[0] = Node::leaf("7");
                items.extend([Node::leaf("1"), Node::leaf("0")]);
                cur = 7;
            }
            7 => {
                if items.len() != 15 {
                    bail!("{path}: Command rev 7 expected 15 slots, got {}", items.len());
                }
                items[0] = Node::leaf("8");
                items.extend([Node::leaf("1"), Node::leaf("0"), Node::leaf("0")]);
                cur = 8;
            }
            8 => {
                if items.len() != 18 {
                    bail!("{path}: Command rev 8 expected 18 slots, got {}", items.len());
                }
                items[0] = Node::leaf("9");
                // Rev-6 commands predate CurrentRowUse (default Auto = "2"),
                // whereas rev 7/8 commands carry DontUse = "1".
                items.push(Node::leaf(if rev == 6 { "2" } else { "1" }));
                cur = 9;
            }
            other => bail!("{path}: unsupported Command revision {other}"),
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Managed Item Dispatch & Ladders
// ---------------------------------------------------------------------------

fn upgrade_managed_item(
    family: ItemFamily,
    node: &mut Node,
    alloc: &mut IdAllocator,
    path: &str,
) -> Result<()> {
    if !is_managed_item_node(node) {
        bail!("{path}: expected managed {} item", family.as_str());
    }
    match family {
        ItemFamily::Decoration => upgrade_decoration(node, alloc, path),
        ItemFamily::Addition => upgrade_addition(node, alloc, path),
        ItemFamily::Button => upgrade_button(node, alloc, path),
        ItemFamily::Group => upgrade_group(node, alloc, path),
        ItemFamily::Field => upgrade_field(node, alloc, path),
        ItemFamily::Table => upgrade_table(node, alloc, path),
    }
}

// --- 1. Decoration: rev 8 -> 10 -> 11 -> 12 ---

fn upgrade_decoration_bag(kind: &str, bag: &mut Node, path: &str) -> Result<()> {
    let Some(items) = bag.as_list_mut() else {
        bail!("{path}: Decoration bag is not a list");
    };
    let rev = items
        .first()
        .and_then(Node::parse_usize)
        .ok_or_else(|| anyhow::anyhow!("{path}: Decoration bag missing revision"))?;
    match kind {
        "0" => {
            if rev != 5 || items.len() != 9 {
                bail!(
                    "{path}: unsupported LabelDecoration bag rev {rev} len {}",
                    items.len()
                );
            }
            upgrade_event_list(&mut items[5]);
        }
        "1" => {
            if let Some(pic) = items.get_mut(1) {
                upgrade_picture(pic);
            }
            if let Some(ev) = items.get_mut(10) {
                upgrade_event_list(ev);
            }
            let mut cur = rev;
            while cur < 4 {
                match cur {
                    2 => {
                        if items.len() != 11 {
                            bail!(
                                "{path}: PictureDecoration bag rev 2 expected 11 slots, got {}",
                                items.len()
                            );
                        }
                        items[0] = Node::leaf("4");
                        items.extend([Node::leaf("0"), Node::leaf("100")]);
                        cur = 4;
                    }
                    3 => {
                        if items.len() != 12 {
                            bail!(
                                "{path}: PictureDecoration bag rev 3 expected 12 slots, got {}",
                                items.len()
                            );
                        }
                        items[0] = Node::leaf("4");
                        items.push(Node::leaf("100"));
                        cur = 4;
                    }
                    other => bail!("{path}: unsupported PictureDecoration bag rev {other}"),
                }
            }
        }
        other => bail!("{path}: unsupported Decoration kind `{other}`"),
    }
    Ok(())
}

fn upgrade_decoration(node: &mut Node, alloc: &mut IdAllocator, path: &str) -> Result<()> {
    let items = node.as_list_mut().expect("managed item is a list");
    let vis = normalize_visibility_slot(items, 4);
    let rev = items[0]
        .parse_usize()
        .ok_or_else(|| anyhow::anyhow!("{path}: Decoration missing revision"))?;
    let kind = items
        .get(5 + vis)
        .and_then(Node::as_leaf)
        .ok_or_else(|| anyhow::anyhow!("{path}: Decoration missing kind"))?
        .to_owned();
    let name = items
        .get(6 + vis)
        .and_then(Node::as_leaf)
        .map(unquote_1c_string)
        .unwrap_or_default();
    let item_path = format!("{path}/Decoration({name})");

    if let Some(font) = items.get_mut(15 + vis) {
        upgrade_font(font);
    }
    if let Some(bag) = items.get_mut(18 + vis) {
        upgrade_decoration_bag(&kind, bag, &item_path)?;
    } else {
        bail!("{item_path}: Decoration rev {rev} missing bag at {}", 18 + vis);
    }

    // Optional embedded ContextMenu (slot 19+vis) and ExtendedTooltip.
    let mut cursor = 19 + vis;
    let has_cm = items
        .get(cursor)
        .and_then(Node::as_leaf)
        .ok_or_else(|| anyhow::anyhow!("{item_path}: missing ContextMenu flag at {cursor}"))?;
    cursor += 1;
    if has_cm == "1" {
        let cm = items
            .get_mut(cursor)
            .ok_or_else(|| anyhow::anyhow!("{item_path}: missing ContextMenu item"))?;
        upgrade_managed_item(ItemFamily::Group, cm, alloc, &format!("{item_path}.ContextMenu"))?;
        cursor += 1;
    }
    // 5 fixed slots between ContextMenu and ExtendedTooltip flag:
    // [1, 2, {1,0,0}, 0, has_tip]
    if cursor + 5 > items.len() {
        bail!("{item_path}: Decoration rev {rev} truncated before ExtendedTooltip flag");
    }
    let has_tip_slot = cursor + 4;
    let has_tip = items[has_tip_slot].is("1");
    let after_tip = if has_tip {
        let tip_slot = has_tip_slot + 1;
        let tip = items
            .get_mut(tip_slot)
            .ok_or_else(|| anyhow::anyhow!("{item_path}: missing ExtendedTooltip item"))?;
        upgrade_managed_item(
            ItemFamily::Decoration,
            tip,
            alloc,
            &format!("{item_path}.ExtendedTooltip"),
        )?;
        tip_slot + 1
    } else {
        has_tip_slot + 1
    };

    let mut cur = rev;
    while cur < 12 {
        let tail_len = items.len().saturating_sub(after_tip);
        match cur {
            8 => {
                if tail_len != 0 {
                    bail!("{item_path}: Decoration rev 8 expected 0 tail slots, got {tail_len}");
                }
                items[0] = Node::leaf("10");
                items.extend(
                    ["1", "0", "0", "1", "0", "3", "3"]
                        .into_iter()
                        .map(Node::leaf),
                );
                cur = 10;
            }
            10 => {
                if tail_len != 7 {
                    bail!("{item_path}: Decoration rev 10 expected 7 tail slots, got {tail_len}");
                }
                items[0] = Node::leaf("11");
                items.push(Node::leaf("0"));
                cur = 11;
            }
            11 => {
                if tail_len != 8 {
                    bail!("{item_path}: Decoration rev 11 expected 8 tail slots, got {tail_len}");
                }
                items[0] = Node::leaf("12");
                items.push(Node::leaf("0"));
                cur = 12;
            }
            other => bail!("{item_path}: unsupported Decoration revision {other}"),
        }
    }
    Ok(())
}

// --- 2. Addition: rev 3 -> 4 -> 5 ---

fn upgrade_addition_bag(kind: &str, bag: &mut Node, path: &str) -> Result<()> {
    let Some(items) = bag.as_list_mut() else {
        bail!("{path}: Addition bag is not a list");
    };
    let rev = items
        .first()
        .and_then(Node::parse_usize)
        .ok_or_else(|| anyhow::anyhow!("{path}: Addition bag missing revision"))?;
    match (kind, rev) {
        ("0", 0) => {
            if items.len() != 8 {
                bail!("{path}: SearchStringAddition bag rev 0 expected 8 slots, got {}", items.len());
            }
            upgrade_event_list(&mut items[7]);
            items[0] = Node::leaf("1");
            items.extend(["1", "0", "0"].into_iter().map(Node::leaf));
        }
        ("0", 1) => {
            if let Some(ev) = items.get_mut(7) {
                upgrade_event_list(ev);
            }
        }
        ("1", 0) => {
            if items.len() != 13 {
                bail!("{path}: ViewStatusAddition bag rev 0 expected 13 slots, got {}", items.len());
            }
            upgrade_event_list(&mut items[12]);
            items[0] = Node::leaf("1");
            items.extend(["1", "0", "0"].into_iter().map(Node::leaf));
        }
        ("1", 1) => {
            if let Some(ev) = items.get_mut(12) {
                upgrade_event_list(ev);
            }
        }
        ("2", 0) => {
            if items.len() != 7 {
                bail!("{path}: SearchControlAddition bag rev 0 expected 7 slots, got {}", items.len());
            }
            upgrade_event_list(&mut items[6]);
            items[0] = Node::leaf("1");
            items.extend(["1", "0", "0", "2"].into_iter().map(Node::leaf));
        }
        ("2", 1) => {
            if let Some(ev) = items.get_mut(6) {
                upgrade_event_list(ev);
            }
        }
        (k, r) => bail!("{path}: unsupported Addition bag (kind={k}, rev={r})"),
    }
    Ok(())
}

fn upgrade_addition(node: &mut Node, alloc: &mut IdAllocator, path: &str) -> Result<()> {
    let items = node.as_list_mut().expect("managed item is a list");
    let vis = normalize_visibility_slot(items, 4);
    let rev = items[0]
        .parse_usize()
        .ok_or_else(|| anyhow::anyhow!("{path}: Addition missing revision"))?;
    let kind = items
        .get(5 + vis)
        .and_then(Node::as_leaf)
        .ok_or_else(|| anyhow::anyhow!("{path}: Addition missing kind"))?
        .to_owned();
    let name = items
        .get(6 + vis)
        .and_then(Node::as_leaf)
        .map(unquote_1c_string)
        .unwrap_or_default();
    let item_path = format!("{path}/Addition({name})");

    if let Some(bag) = items.get_mut(13 + vis) {
        upgrade_addition_bag(&kind, bag, &item_path)?;
    } else {
        bail!("{item_path}: Addition rev {rev} missing bag");
    }

    let mut cursor = 14 + vis;
    if items.get(cursor).is_some_and(|v| v.is("1")) {
        cursor += 1;
        let cm = items
            .get_mut(cursor)
            .ok_or_else(|| anyhow::anyhow!("{item_path}: missing ContextMenu"))?;
        upgrade_managed_item(ItemFamily::Group, cm, alloc, &format!("{item_path}.ContextMenu"))?;
        cursor += 1;
    } else {
        cursor += 1;
    }
    if items.get(cursor).is_some_and(|v| v.is("1")) {
        cursor += 1;
        let tip = items
            .get_mut(cursor)
            .ok_or_else(|| anyhow::anyhow!("{item_path}: missing ExtendedTooltip"))?;
        upgrade_managed_item(
            ItemFamily::Decoration,
            tip,
            alloc,
            &format!("{item_path}.ExtendedTooltip"),
        )?;
        cursor += 1;
    } else {
        cursor += 1;
    }
    // 3 fixed slots: [2, {table_id, kind}, 0]
    let after_fixed = cursor + 3;
    if after_fixed > items.len() {
        bail!("{item_path}: Addition rev {rev} truncated after ExtendedTooltip");
    }

    let mut cur = rev;
    while cur < 5 {
        let tail_len = items.len().saturating_sub(after_fixed);
        match cur {
            3 => {
                if tail_len != 0 {
                    bail!("{item_path}: Addition rev 3 expected 0 tail slots, got {tail_len}");
                }
                items[0] = Node::leaf("4");
                items.extend(["3", "3"].into_iter().map(Node::leaf));
                cur = 4;
            }
            4 => {
                if tail_len != 2 {
                    bail!("{item_path}: Addition rev 4 expected 2 tail slots, got {tail_len}");
                }
                items[0] = Node::leaf("5");
                items.push(Node::leaf("0"));
                cur = 5;
            }
            other => bail!("{item_path}: unsupported Addition revision {other}"),
        }
    }
    Ok(())
}

// --- 3. Button: rev 19 -> 22 -> 25 -> 28 -> 29 -> 30 -> 31 ---

fn upgrade_button(node: &mut Node, alloc: &mut IdAllocator, path: &str) -> Result<()> {
    let items = node.as_list_mut().expect("managed item is a list");
    // Button carries visibility flag at slot 3 (all other families use slot 4).
    let vis = normalize_visibility_slot(items, 3);
    let rev = items[0]
        .parse_usize()
        .ok_or_else(|| anyhow::anyhow!("{path}: Button missing revision"))?;
    let name = items
        .get(5 + vis)
        .and_then(Node::as_leaf)
        .map(unquote_1c_string)
        .unwrap_or_default();
    let item_path = format!("{path}/Button({name})");

    if let Some(font) = items.get_mut(22 + vis) {
        upgrade_font(font);
    }
    if let Some(pic) = items.get_mut(25 + vis) {
        upgrade_picture(pic);
    }

    let mut cur = rev;
    if cur == 19 {
        // Button rev 19 (root 28) stops at slot 29+vis (30+vis total); lacks
        // slot 30 (0), ExtendedTooltip (1, tip), and Parameter ({"U"}).
        if items.len() != 30 + vis {
            bail!(
                "{item_path}: Button rev 19 expected {} slots, got {}",
                30 + vis,
                items.len()
            );
        }
        let tip_id = alloc.alloc();
        let tip = synthesize_extended_tooltip(tip_id, &name);
        items[0] = Node::leaf("22");
        items.extend([Node::leaf("0"), Node::leaf("1"), tip, parse_literal(r#"{"U"}"#)]);
        cur = 22;
    }

    // From rev 22 onwards, slot 31+vis is has_tooltip (`1` -> tooltip at 32+vis, then `{"U"}`).
    let has_tip_slot = 31 + vis;
    if has_tip_slot >= items.len() {
        bail!("{item_path}: Button rev {cur} truncated before tooltip slot");
    }
    let after_param = if items[has_tip_slot].is("1") {
        let tip = items
            .get_mut(has_tip_slot + 1)
            .ok_or_else(|| anyhow::anyhow!("{item_path}: Button missing ExtendedTooltip"))?;
        upgrade_managed_item(
            ItemFamily::Decoration,
            tip,
            alloc,
            &format!("{item_path}.ExtendedTooltip"),
        )?;
        has_tip_slot + 3
    } else {
        has_tip_slot + 2
    };
    if after_param > items.len() {
        bail!("{item_path}: Button rev {cur} truncated before parameter slot");
    }

    // Button kind (`0` CommandBarButton, `1` UsualButton, `2` Hyperlink) sits at 4+vis;
    // step 25 -> 28 echoes it into the third slot of its 4-member extension.
    let button_kind = items
        .get(4 + vis)
        .and_then(Node::as_leaf)
        .unwrap_or("0")
        .to_owned();
    // Location in command bar slot (used in 29 -> 30 refinement, mirrors form_body).
    let old_location_slot = items
        .get(15 + vis)
        .and_then(Node::as_leaf)
        .unwrap_or("2")
        .to_owned();

    while cur < 31 {
        let tail_len = items.len().saturating_sub(after_param);
        match cur {
            22 => {
                if tail_len != 0 {
                    bail!("{item_path}: Button rev 22 expected 0 tail slots, got {tail_len}");
                }
                items[0] = Node::leaf("25");
                items.extend(
                    ["1", "0", "0", "1", "0", "0", "0", "3", "3", "3"]
                        .into_iter()
                        .map(Node::leaf),
                );
                cur = 25;
            }
            25 => {
                if tail_len != 10 {
                    bail!("{item_path}: Button rev 25 expected 10 tail slots, got {tail_len}");
                }
                items[0] = Node::leaf("28");
                items.extend([
                    Node::leaf("0"),
                    Node::leaf("0"),
                    Node::leaf(&button_kind),
                    Node::leaf("0"),
                ]);
                cur = 28;
            }
            28 => {
                if tail_len != 14 {
                    bail!("{item_path}: Button rev 28 expected 14 tail slots, got {tail_len}");
                }
                items[0] = Node::leaf("29");
                items.push(Node::leaf("0"));
                cur = 29;
            }
            29 => {
                if tail_len != 15 {
                    bail!("{item_path}: Button rev 29 expected 15 tail slots, got {tail_len}");
                }
                let refined_location = match old_location_slot.as_str() {
                    "0" => "1",
                    "1" => "3",
                    _ => "0",
                };
                items[0] = Node::leaf("30");
                items.extend([Node::leaf(refined_location), Node::leaf("1")]);
                cur = 30;
            }
            30 => {
                if tail_len != 17 {
                    bail!("{item_path}: Button rev 30 expected 17 tail slots, got {tail_len}");
                }
                items[0] = Node::leaf("31");
                items.push(Node::leaf("0"));
                cur = 31;
            }
            other => bail!("{item_path}: unsupported Button revision {other}"),
        }
    }
    Ok(())
}

// --- 4. Group: rev 17 -> 19 -> 21 -> 22 + kind bags ---

fn upgrade_group_bag(kind: &str, bag: &mut Node, path: &str) -> Result<()> {
    let Some(items) = bag.as_list_mut() else {
        bail!("{path}: Group bag is not a list");
    };
    let rev = items
        .first()
        .and_then(Node::parse_usize)
        .ok_or_else(|| anyhow::anyhow!("{path}: Group bag missing revision"))?;
    match kind {
        "0" | "1" | "2" | "8" | "9" => {
            // CommandBar (1), Popup (7), ColumnGroup (2), ContextMenu (1), AutoCommandBar (0)
            // are already at their canonical revisions across roots 28..50.
        }
        "3" => {
            // Pages: 1 (3) -> 3 (5) -> 4 (6)
            if let Some(ev) = items.get_mut(2) {
                upgrade_event_list(ev);
            }
            let mut cur = rev;
            while cur < 4 {
                match cur {
                    1 => {
                        if items.len() != 3 {
                            bail!("{path}: Pages bag rev 1 expected 3 slots, got {}", items.len());
                        }
                        items[0] = Node::leaf("3");
                        items.extend(["2", "0"].into_iter().map(Node::leaf));
                        cur = 3;
                    }
                    3 => {
                        if items.len() != 5 {
                            bail!("{path}: Pages bag rev 3 expected 5 slots, got {}", items.len());
                        }
                        // Slot 5 inherits PagesRepresentation from slot 1 (`0` None, `1` TabsOnTop, ...).
                        let rep = items[1].clone();
                        items[0] = Node::leaf("4");
                        items.push(rep);
                        cur = 4;
                    }
                    other => bail!("{path}: unsupported Pages bag rev {other}"),
                }
            }
        }
        "4" => {
            // Page: 11 (10) -> 16 (17) -> 17 (18) -> 18 (20)
            if let Some(pic) = items.get_mut(1) {
                upgrade_picture(pic);
            }
            if let Some(ev) = items.get_mut(4) {
                upgrade_event_list(ev);
            }
            let mut cur = rev;
            while cur < 18 {
                match cur {
                    11 => {
                        if items.len() != 10 {
                            bail!("{path}: Page bag rev 11 expected 10 slots, got {}", items.len());
                        }
                        // Slot 16 mirrors group orientation from slot 2 (`0` Vertical, `1` Horizontal).
                        let group_kind = items[2].clone();
                        items[0] = Node::leaf("16");
                        items.extend(
                            ["0", "0", "3", "3", "0", "0"]
                                .into_iter()
                                .map(Node::leaf),
                        );
                        items.push(group_kind);
                        cur = 16;
                    }
                    16 => {
                        if items.len() != 17 {
                            bail!("{path}: Page bag rev 16 expected 17 slots, got {}", items.len());
                        }
                        // Slot 17 echoes group value from slot 16 (`1` Horizontal, `2` HorizontalIfPossible, `0` Vertical).
                        let group_val = items[16].clone();
                        items[0] = Node::leaf("17");
                        items.push(group_val);
                        cur = 17;
                    }
                    17 => {
                        if items.len() != 18 {
                            bail!("{path}: Page bag rev 17 expected 18 slots, got {}", items.len());
                        }
                        items[0] = Node::leaf("18");
                        items.extend([parse_literal(AUTO_COLOR), parse_literal(AUTO_FONT_V7)]);
                        cur = 18;
                    }
                    other => bail!("{path}: unsupported Page bag rev {other}"),
                }
            }
        }
        "5" => {
            // UsualGroup: 12 (9) -> 17 (15) -> 23 (23) -> 28 (28) -> 29 (29)
            if let Some(ev) = items.get_mut(5) {
                upgrade_event_list(ev);
            }
            let mut cur = rev;
            while cur < 29 {
                match cur {
                    12 => {
                        if items.len() != 9 {
                            bail!(
                                "{path}: UsualGroup bag rev 12 expected 9 slots, got {}",
                                items.len()
                            );
                        }
                        items[0] = Node::leaf("17");
                        items.extend([
                            parse_literal(AUTO_COLOR),
                            Node::leaf("0"),
                            Node::leaf("0"),
                            Node::leaf("0"),
                            Node::leaf("1"),
                            parse_literal("{1,0}"),
                        ]);
                        cur = 17;
                    }
                    17 => {
                        if items.len() != 15 {
                            bail!(
                                "{path}: UsualGroup bag rev 17 expected 15 slots, got {}",
                                items.len()
                            );
                        }
                        // Slot 22 (later echoed into slot 27) carries group orientation from slot 1
                        // (`0` Vertical, `1` Horizontal).
                        let orientation = items[1].clone();
                        items[0] = Node::leaf("23");
                        items.extend(
                            ["0", "0", "3", "3", "2", "0", "1"]
                                .into_iter()
                                .map(Node::leaf),
                        );
                        items.push(orientation);
                        cur = 23;
                    }
                    23 => {
                        if items.len() != 23 {
                            bail!(
                                "{path}: UsualGroup bag rev 23 expected 23 slots, got {}",
                                items.len()
                            );
                        }
                        let slot10 = items[10].clone();
                        let slot22 = items[22].clone();
                        items[0] = Node::leaf("28");
                        items.extend([
                            parse_literal(AUTO_COLOR),
                            slot10,
                            Node::leaf("2"),
                            Node::leaf("0"),
                            slot22,
                        ]);
                        cur = 28;
                    }
                    28 => {
                        if items.len() != 28 {
                            bail!(
                                "{path}: UsualGroup bag rev 28 expected 28 slots, got {}",
                                items.len()
                            );
                        }
                        let closing = items[10].as_leaf().unwrap_or("3").to_owned();
                        items[0] = Node::leaf("29");
                        items.push(Node::leaf(closing));
                        cur = 29;
                    }
                    other => bail!("{path}: unsupported UsualGroup bag rev {other}"),
                }
            }
        }
        "6" => {
            // ButtonGroup: 1 (3) -> 2 (4)
            let mut cur = rev;
            while cur < 2 {
                match cur {
                    1 => {
                        if items.len() != 3 {
                            bail!(
                                "{path}: ButtonGroup bag rev 1 expected 3 slots, got {}",
                                items.len()
                            );
                        }
                        items[0] = Node::leaf("2");
                        items.push(Node::leaf("0"));
                        cur = 2;
                    }
                    other => bail!("{path}: unsupported ButtonGroup bag rev {other}"),
                }
            }
        }
        other => bail!("{path}: unsupported Group kind `{other}`"),
    }
    Ok(())
}

fn upgrade_group(node: &mut Node, alloc: &mut IdAllocator, path: &str) -> Result<()> {
    let items = node.as_list_mut().expect("managed item is a list");
    let vis = normalize_visibility_slot(items, 4);
    let rev = items[0]
        .parse_usize()
        .ok_or_else(|| anyhow::anyhow!("{path}: Group missing revision"))?;
    let kind = items
        .get(5 + vis)
        .and_then(Node::as_leaf)
        .ok_or_else(|| anyhow::anyhow!("{path}: Group missing kind"))?
        .to_owned();
    let name = items
        .get(6 + vis)
        .and_then(Node::as_leaf)
        .map(unquote_1c_string)
        .unwrap_or_default();
    let item_path = format!("{path}/Group({kind}:{name})");

    if let Some(font) = items.get_mut(17 + vis) {
        upgrade_font(font);
    }
    if let Some(bag) = items.get_mut(20 + vis) {
        upgrade_group_bag(&kind, bag, &item_path)?;
    } else {
        bail!("{item_path}: Group rev {rev} missing bag");
    }

    // Counted children list at slot 21+vis: N pairs of (class_uuid, item).
    let count_slot = 21 + vis;
    let child_count = items
        .get(count_slot)
        .and_then(Node::parse_usize)
        .ok_or_else(|| anyhow::anyhow!("{item_path}: Group missing child count at {count_slot}"))?;
    let children_end = count_slot + 1 + 2 * child_count;
    if children_end > items.len() {
        bail!(
            "{item_path}: Group declares {child_count} children past len {}",
            items.len()
        );
    }
    for j in 0..child_count {
        let uuid_idx = count_slot + 1 + 2 * j;
        let child_uuid = items[uuid_idx]
            .as_leaf()
            .ok_or_else(|| anyhow::anyhow!("{item_path}: child {j} class UUID is not a leaf"))?
            .to_owned();
        let child_family = ItemFamily::from_class_uuid(&child_uuid)?;
        upgrade_managed_item(
            child_family,
            &mut items[uuid_idx + 1],
            alloc,
            &format!("{item_path}[{j}]"),
        )?;
    }

    let mut cur = rev;
    if cur == 17 {
        // Group rev 17 (root 28 ContextMenu/AutoCommandBar) closes with a single `1`
        // (no extended tooltip slot yet).
        let tail_len = items.len().saturating_sub(children_end);
        if tail_len != 1 {
            bail!("{item_path}: Group rev 17 expected 1 tail slot, got {tail_len}");
        }
        items[0] = Node::leaf("19");
        items.extend([Node::leaf("0"), Node::leaf("0")]);
        cur = 19;
    }

    // From rev 19 onwards: `[1, 0, has_tip, [ExtendedTooltip]]`, followed by version tail.
    if children_end + 3 > items.len() {
        bail!("{item_path}: Group rev {cur} truncated in post-children header");
    }
    let has_tip_slot = children_end + 2;
    let after_tip = if items[has_tip_slot].is("1") {
        let tip = items
            .get_mut(has_tip_slot + 1)
            .ok_or_else(|| anyhow::anyhow!("{item_path}: Group missing ExtendedTooltip"))?;
        upgrade_managed_item(
            ItemFamily::Decoration,
            tip,
            alloc,
            &format!("{item_path}.ExtendedTooltip"),
        )?;
        has_tip_slot + 2
    } else {
        has_tip_slot + 1
    };

    while cur < 22 {
        let tail_len = items.len().saturating_sub(after_tip);
        match cur {
            19 => {
                if tail_len != 0 {
                    bail!("{item_path}: Group rev 19 expected 0 tail slots, got {tail_len}");
                }
                items[0] = Node::leaf("21");
                items.extend(["0", "3", "3"].into_iter().map(Node::leaf));
                cur = 21;
            }
            21 => {
                if tail_len != 3 {
                    bail!("{item_path}: Group rev 21 expected 3 tail slots, got {tail_len}");
                }
                items[0] = Node::leaf("22");
                items.push(Node::leaf("0"));
                cur = 22;
            }
            other => bail!("{item_path}: unsupported Group revision {other}"),
        }
    }
    Ok(())
}

// --- 5. Field: rev 30 -> 32 -> 33 -> 34 -> 35 -> 37 + kind bags ---

/// Builds a `5007` ChoiceParameterLinks mirror from a `5004`/`5006` primary list.
fn build_choice_parameter_links_mirror(primary: &[Node]) -> Option<Node> {
    if primary.len() < 2 || !matches!(primary[0].as_leaf(), Some("5004" | "5006")) {
        return None;
    }
    let count = primary[1].parse_usize()?;
    let mut out = Vec::with_capacity(primary.len() + count * 2);
    out.push(Node::leaf("5007"));
    out.push(primary[1].clone());
    let mut cursor = 2usize;
    for _ in 0..count {
        let name = primary.get(cursor)?.clone();
        cursor += 1;
        let mode = primary.get(cursor)?;
        let ref_nodes = match mode.as_leaf()? {
            "1" => 1usize,
            "2" => 2usize,
            _ => return None,
        };
        if cursor + 1 + ref_nodes >= primary.len() {
            return None;
        }
        cursor += 1;
        out.push(name);
        out.push(mode.clone());
        for _ in 0..ref_nodes {
            out.push(primary[cursor].clone());
            cursor += 1;
        }
        out.push(primary[cursor].clone());
        cursor += 1;
        out.push(Node::leaf("\"\""));
        out.push(Node::leaf("\"\""));
    }
    (cursor == primary.len()).then_some(Node::List(out))
}

fn upgrade_field_bag(kind: &str, bag: &mut Node, path: &str) -> Result<()> {
    let Some(items) = bag.as_list_mut() else {
        bail!("{path}: Field bag is not a list");
    };
    let rev = items
        .first()
        .and_then(Node::parse_usize)
        .ok_or_else(|| anyhow::anyhow!("{path}: Field bag missing revision"))?;
    match kind {
        "1" => {
            // LabelField: 10 (15) -> 11 (20)
            if let Some(font) = items.get_mut(10) {
                upgrade_font(font);
            }
            if let Some(ev) = items.get_mut(12) {
                upgrade_event_list(ev);
            }
            let mut cur = rev;
            while cur < 11 {
                match cur {
                    10 => {
                        if items.len() != 15 {
                            bail!("{path}: LabelField bag rev 10 expected 15 slots, got {}", items.len());
                        }
                        items[0] = Node::leaf("11");
                        items.extend(["1", "0", "0", "1", "0"].into_iter().map(Node::leaf));
                        cur = 11;
                    }
                    other => bail!("{path}: unsupported LabelField bag rev {other}"),
                }
            }
        }
        "2" => {
            // InputField: 26 (44) -> 30 (49) -> 31 (54) -> 32 (62) -> 36 (66)
            if let Some(cl) = items.get(1).and_then(Node::as_list)
                && cl.first().is_some_and(|v| v.is("1"))
                && !(cl.len() == 2 && cl[1].is("0"))
            {
                bail!(
                    "{path}: unsupported non-empty legacy ChoiceList rev 1 in InputField bag"
                );
            }
            if let Some(cl) = items.get_mut(1) {
                upgrade_choice_list(cl);
            }
            if let Some(pic) = items.get_mut(20) {
                upgrade_picture(pic);
            }
            if let Some(ev) = items.get_mut(36) {
                upgrade_event_list(ev);
            }
            if let Some(font) = items.get_mut(40) {
                upgrade_font(font);
            }
            let mut cur = rev;
            while cur < 36 {
                match cur {
                    26 => {
                        if items.len() != 44 {
                            bail!(
                                "{path}: InputField bag rev 26 expected 44 slots, got {}",
                                items.len()
                            );
                        }
                        items[0] = Node::leaf("30");
                        items.extend([
                            parse_literal("{1,0}"),
                            Node::leaf("2"),
                            Node::leaf("0"),
                            Node::leaf("2"),
                            Node::leaf("0"),
                        ]);
                        cur = 30;
                    }
                    30 => {
                        if items.len() != 49 {
                            bail!("{path}: InputField bag rev 30 expected 49 slots, got {}", items.len());
                        }
                        items[0] = Node::leaf("31");
                        items.extend(["1", "0", "0", "1", "0"].into_iter().map(Node::leaf));
                        cur = 31;
                    }
                    31 => {
                        if items.len() != 54 {
                            bail!("{path}: InputField bag rev 31 expected 54 slots, got {}", items.len());
                        }
                        items[0] = Node::leaf("32");
                        items.extend(["0"; 8].into_iter().map(Node::leaf));
                        cur = 32;
                    }
                    32 => {
                        if items.len() != 62 {
                            bail!("{path}: InputField bag rev 32 expected 62 slots, got {}", items.len());
                        }
                        items[0] = Node::leaf("36");
                        items.extend([
                            parse_literal("{0}"),
                            Node::leaf("0"),
                            parse_literal("{5007,0}"),
                            Node::leaf("0"),
                        ]);
                        cur = 36;
                    }
                    other => bail!("{path}: unsupported InputField bag rev {other}"),
                }
            }
            // Upgrade ChoiceParameterLinks (5004 -> 5006) and populate mirror at slot 64.
            if items.len() > 64 {
                let mirror = if let Some(links) = items[26].as_list_mut() {
                    if links.first().is_some_and(|v| v.is("5004")) {
                        links[0] = Node::leaf("5006");
                    }
                    build_choice_parameter_links_mirror(links)
                } else {
                    None
                };
                if let Some(m) = mirror {
                    items[64] = m;
                }
            }
        }
        "3" => {
            // CheckBoxField: 10 (12) -> 11 (13)
            if let Some(font) = items.get_mut(7) {
                upgrade_font(font);
            }
            let mut cur = rev;
            while cur < 11 {
                match cur {
                    10 => {
                        if items.len() != 12 {
                            bail!("{path}: CheckBoxField bag rev 10 expected 12 slots, got {}", items.len());
                        }
                        // Slot 12 in rev 11 carries the CheckBoxType that rev 10 stored at slot 4.
                        let checkbox_type = items[4].clone();
                        items[0] = Node::leaf("11");
                        items.push(checkbox_type);
                        cur = 11;
                    }
                    other => bail!("{path}: unsupported CheckBoxField bag rev {other}"),
                }
            }
        }
        "4" => {
            // PictureField: 7 (17) -> 8 (22) -> 10 (24)
            if let Some(pic) = items.get_mut(5) {
                upgrade_picture(pic);
            }
            if let Some(font) = items.get_mut(12) {
                upgrade_font(font);
            }
            if let Some(ev) = items.get_mut(16) {
                upgrade_event_list(ev);
            }
            let mut cur = rev;
            while cur < 10 {
                match cur {
                    7 => {
                        if items.len() != 17 {
                            bail!("{path}: PictureField bag rev 7 expected 17 slots, got {}", items.len());
                        }
                        items[0] = Node::leaf("8");
                        items.extend(["1", "0", "0", "1", "0"].into_iter().map(Node::leaf));
                        cur = 8;
                    }
                    8 => {
                        if items.len() != 22 {
                            bail!("{path}: PictureField bag rev 8 expected 22 slots, got {}", items.len());
                        }
                        items[0] = Node::leaf("10");
                        items.extend(["0", "100"].into_iter().map(Node::leaf));
                        cur = 10;
                    }
                    other => bail!("{path}: unsupported PictureField bag rev {other}"),
                }
            }
        }
        "5" => {
            // RadioButtonField: rev 8 (12) — upgrade ChoiceList embedded rev-3 pictures and font.
            if let Some(cl) = items.get_mut(1) {
                upgrade_choice_list(cl);
            }
            if let Some(font) = items.get_mut(4) {
                upgrade_font(font);
            }
        }
        "6" => {
            // SpreadSheetDocumentField: 8 (20) | 9 (25) -> 12 (31) -> 13 (32)
            if let Some(ev) = items.get_mut(18) {
                upgrade_event_list(ev);
            }
            let mut cur = rev;
            while cur < 13 {
                match cur {
                    8 => {
                        if items.len() != 20 {
                            bail!(
                                "{path}: SpreadSheetDocumentField bag rev 8 expected 20 slots, got {}",
                                items.len()
                            );
                        }
                        // Slots 28/29 inherit VerticalScrollBar/HorizontalScrollBar from rev-8 slots 7/8.
                        let v_scroll = items[7].clone();
                        let h_scroll = items[8].clone();
                        items[0] = Node::leaf("12");
                        items.extend(
                            ["1", "0", "0", "1", "0", "0", "0", "0"]
                                .into_iter()
                                .map(Node::leaf),
                        );
                        items.push(v_scroll);
                        items.push(h_scroll);
                        items.push(Node::leaf("1"));
                        cur = 12;
                    }
                    9 => {
                        if items.len() != 25 {
                            bail!(
                                "{path}: SpreadSheetDocumentField bag rev 9 expected 25 slots, got {}",
                                items.len()
                            );
                        }
                        // Slots 28/29 inherit VerticalScrollBar/HorizontalScrollBar from rev-9 slots 7/8.
                        let v_scroll = items[7].clone();
                        let h_scroll = items[8].clone();
                        items[0] = Node::leaf("12");
                        items.extend(["0", "0", "0"].into_iter().map(Node::leaf));
                        items.push(v_scroll);
                        items.push(h_scroll);
                        items.push(Node::leaf("1"));
                        cur = 12;
                    }
                    12 => {
                        if items.len() != 31 {
                            bail!(
                                "{path}: SpreadSheetDocumentField bag rev 12 expected 31 slots, got {}",
                                items.len()
                            );
                        }
                        items[0] = Node::leaf("13");
                        items.push(Node::leaf("2"));
                        cur = 13;
                    }
                    other => bail!("{path}: unsupported SpreadSheetDocumentField bag rev {other}"),
                }
            }
        }
        "7" => {
            // TextDocumentField: 3 (10) -> 4 (15) -> 5 (16)
            if let Some(font) = items.get_mut(9) {
                upgrade_font(font);
            }
            let mut cur = rev;
            while cur < 5 {
                match cur {
                    3 => {
                        if items.len() != 10 {
                            bail!(
                                "{path}: TextDocumentField bag rev 3 expected 10 slots, got {}",
                                items.len()
                            );
                        }
                        items[0] = Node::leaf("4");
                        items.extend(["1", "0", "0", "1", "0"].into_iter().map(Node::leaf));
                        cur = 4;
                    }
                    4 => {
                        if items.len() != 15 {
                            bail!(
                                "{path}: TextDocumentField bag rev 4 expected 15 slots, got {}",
                                items.len()
                            );
                        }
                        items[0] = Node::leaf("5");
                        items.push(parse_literal("{0,1,0}"));
                        cur = 5;
                    }
                    other => bail!("{path}: unsupported TextDocumentField bag rev {other}"),
                }
            }
        }
        "12" => {
            // ChartField: 1 (11) -> 3 (16)
            if let Some(ev) = items.get_mut(5) {
                upgrade_event_list(ev);
            }
            let mut cur = rev;
            while cur < 3 {
                match cur {
                    1 => {
                        if items.len() != 11 {
                            bail!("{path}: ChartField bag rev 1 expected 11 slots, got {}", items.len());
                        }
                        items[0] = Node::leaf("3");
                        items.extend(["0", "0", "0", "2", "2"].into_iter().map(Node::leaf));
                        cur = 3;
                    }
                    other => bail!("{path}: unsupported ChartField bag rev {other}"),
                }
            }
        }
        "15" => {
            // HTMLDocumentField: 2 (6) -> 3 (13)
            if let Some(ev) = items.get_mut(5) {
                upgrade_event_list(ev);
            }
            let mut cur = rev;
            while cur < 3 {
                match cur {
                    2 => {
                        if items.len() != 6 {
                            bail!(
                                "{path}: HTMLDocumentField bag rev 2 expected 6 slots, got {}",
                                items.len()
                            );
                        }
                        items[0] = Node::leaf("3");
                        items.extend(
                            ["1", "0", "0", "1", "0", "1", "1"]
                                .into_iter()
                                .map(Node::leaf),
                        );
                        cur = 3;
                    }
                    other => bail!("{path}: unsupported HTMLDocumentField bag rev {other}"),
                }
            }
        }
        "19" => {
            // PlannerField: 0 (8) -> 1 (11)
            if let Some(ev) = items.get_mut(7) {
                upgrade_event_list(ev);
            }
            let mut cur = rev;
            while cur < 1 {
                match cur {
                    0 => {
                        if items.len() != 8 {
                            bail!(
                                "{path}: PlannerField bag rev 0 expected 8 slots, got {}",
                                items.len()
                            );
                        }
                        items[0] = Node::leaf("1");
                        items.extend(["0", "0", "0"].into_iter().map(Node::leaf));
                        cur = 1;
                    }
                    other => bail!("{path}: unsupported PlannerField bag rev {other}"),
                }
            }
            if items.len() != 11 {
                bail!(
                    "{path}: PlannerField bag rev 1 expected 11 slots, got {}",
                    items.len()
                );
            }
        }
        // Kinds already at canonical revision across roots 28..50:
        // 8 (FormattedDoc), 9 (ProgressBar), 10 (Calendar),
        // 13 (GanttChart), 14 (Dendrogram), 16 (TrackBar), 17 (GraphicalSchema),
        // 18 (GeographicalSchema), etc.
        _ => {}
    }
    Ok(())
}

fn upgrade_field(node: &mut Node, alloc: &mut IdAllocator, path: &str) -> Result<()> {
    let items = node.as_list_mut().expect("managed item is a list");
    let vis = normalize_visibility_slot(items, 4);
    let rev = items[0]
        .parse_usize()
        .ok_or_else(|| anyhow::anyhow!("{path}: Field missing revision"))?;
    let kind = items
        .get(5 + vis)
        .and_then(Node::as_leaf)
        .ok_or_else(|| anyhow::anyhow!("{path}: Field missing kind"))?
        .to_owned();
    let name = items
        .get(6 + vis)
        .and_then(Node::as_leaf)
        .map(unquote_1c_string)
        .unwrap_or_default();
    let item_path = format!("{path}/Field({kind}:{name})");

    if let Some(font) = items.get_mut(32 + vis) {
        upgrade_font(font);
    }
    if let Some(font) = items.get_mut(36 + vis) {
        upgrade_font(font);
    }
    if let Some(bag) = items.get_mut(39 + vis) {
        upgrade_field_bag(&kind, bag, &item_path)?;
    } else {
        bail!("{item_path}: Field rev {rev} missing bag");
    }
    if let Some(ev) = items.get_mut(40 + vis) {
        upgrade_event_list(ev);
    }

    // Optional ContextMenu at 41+vis.
    let mut cursor = 41 + vis;
    let has_cm = items
        .get(cursor)
        .and_then(Node::as_leaf)
        .ok_or_else(|| anyhow::anyhow!("{item_path}: Field missing ContextMenu flag"))?;
    cursor += 1;
    if has_cm == "1" {
        let cm = items
            .get_mut(cursor)
            .ok_or_else(|| anyhow::anyhow!("{item_path}: Field missing ContextMenu"))?;
        upgrade_managed_item(ItemFamily::Group, cm, alloc, &format!("{item_path}.ContextMenu"))?;
        cursor += 1;
    }

    // 7 fixed slots after ContextMenu: [1, {"Pattern"}, {"Pattern"}, "", "", {0}, 0]
    let after_fixed = cursor + 7;
    if after_fixed > items.len() {
        bail!("{item_path}: Field rev {rev} truncated after ContextMenu");
    }

    let mut cur = rev;
    if cur == 30 {
        // Field rev 30 (root 28) stops right after slot 49 (no ExtendedTooltip yet).
        let tail_len = items.len().saturating_sub(after_fixed);
        if tail_len != 0 {
            bail!("{item_path}: Field rev 30 expected 0 tail slots, got {tail_len}");
        }
        let tip_id = alloc.alloc();
        let tip = synthesize_extended_tooltip(tip_id, &name);
        items[0] = Node::leaf("32");
        items.extend([Node::leaf("0"), Node::leaf("1"), tip]);
        cur = 32;
    }

    // From rev 32 onwards: `[0, has_tip, [ExtendedTooltip]]`, then version tail.
    let has_tip_slot = after_fixed + 1;
    if has_tip_slot >= items.len() {
        bail!("{item_path}: Field rev {cur} truncated before ExtendedTooltip flag");
    }
    let after_tip = if items[has_tip_slot].is("1") {
        let tip = items
            .get_mut(has_tip_slot + 1)
            .ok_or_else(|| anyhow::anyhow!("{item_path}: Field missing ExtendedTooltip"))?;
        upgrade_managed_item(
            ItemFamily::Decoration,
            tip,
            alloc,
            &format!("{item_path}.ExtendedTooltip"),
        )?;
        has_tip_slot + 2
    } else {
        has_tip_slot + 1
    };

    while cur < 37 {
        let tail_len = items.len().saturating_sub(after_tip);
        match cur {
            32 => {
                if tail_len != 0 {
                    bail!("{item_path}: Field rev 32 expected 0 tail slots, got {tail_len}");
                }
                items[0] = Node::leaf("33");
                items.extend(["3", "3"].into_iter().map(Node::leaf));
                cur = 33;
            }
            33 => {
                if tail_len != 2 {
                    bail!("{item_path}: Field rev 33 expected 2 tail slots, got {tail_len}");
                }
                items[0] = Node::leaf("34");
                items.push(Node::leaf("0"));
                cur = 34;
            }
            34 => {
                if tail_len != 3 {
                    bail!("{item_path}: Field rev 34 expected 3 tail slots, got {tail_len}");
                }
                items[0] = Node::leaf("35");
                items.push(Node::leaf("0"));
                cur = 35;
            }
            35 => {
                if tail_len != 4 {
                    bail!("{item_path}: Field rev 35 expected 4 tail slots, got {tail_len}");
                }
                items[0] = Node::leaf("37");
                items.extend(["0", "0"].into_iter().map(Node::leaf));
                cur = 37;
            }
            other => bail!("{item_path}: unsupported Field revision {other}"),
        }
    }
    Ok(())
}

// --- 6. Table: rev 44 -> 47 -> 48 -> 49 -> 50 -> 51 -> 53 -> 54 -> 55 ---

fn upgrade_table(node: &mut Node, alloc: &mut IdAllocator, path: &str) -> Result<()> {
    let items = node.as_list_mut().expect("managed item is a list");
    let vis = normalize_visibility_slot(items, 4);
    let rev = items[0]
        .parse_usize()
        .ok_or_else(|| anyhow::anyhow!("{path}: Table missing revision"))?;
    let table_id = items[1]
        .as_list()
        .and_then(|id| id.first())
        .and_then(Node::parse_i64)
        .unwrap_or(0);
    let name = items
        .get(5 + vis)
        .and_then(Node::as_leaf)
        .map(unquote_1c_string)
        .unwrap_or_default();
    let item_path = format!("{path}/Table({name})");

    if let Some(font) = items.get_mut(48 + vis) {
        upgrade_font(font);
    }
    if let Some(font) = items.get_mut(50 + vis) {
        upgrade_font(font);
    }

    // Keyed property bag at [52+vis]: [flag1, flag2, bag_cnt, (k, v)*bag_cnt].
    let bag_cnt_slot = 54 + vis;
    let bag_cnt = items
        .get(bag_cnt_slot)
        .and_then(Node::parse_usize)
        .ok_or_else(|| anyhow::anyhow!("{item_path}: Table missing bag count at {bag_cnt_slot}"))?;
    let mut cursor = bag_cnt_slot + 1 + 2 * bag_cnt;
    if cursor + 2 > items.len() {
        bail!("{item_path}: Table bag count {bag_cnt} overflows record len {}", items.len());
    }

    // Table events + command set.
    upgrade_event_list(&mut items[cursor]);
    cursor += 2;

    // Optional ContextMenu + AutoCommandBar.
    if items.get(cursor).is_some_and(|v| v.is("1")) {
        cursor += 1;
        let cm = items
            .get_mut(cursor)
            .ok_or_else(|| anyhow::anyhow!("{item_path}: Table missing ContextMenu"))?;
        upgrade_managed_item(ItemFamily::Group, cm, alloc, &format!("{item_path}.ContextMenu"))?;
        cursor += 1;
    } else {
        cursor += 1;
    }
    if items.get(cursor).is_some_and(|v| v.is("1")) {
        cursor += 1;
        let acb = items
            .get_mut(cursor)
            .ok_or_else(|| anyhow::anyhow!("{item_path}: Table missing AutoCommandBar"))?;
        upgrade_managed_item(
            ItemFamily::Group,
            acb,
            alloc,
            &format!("{item_path}.AutoCommandBar"),
        )?;
        cursor += 1;
    } else {
        cursor += 1;
    }

    // Counted columns: col_cnt pairs of (class_uuid, item).
    let col_cnt = items
        .get(cursor)
        .and_then(Node::parse_usize)
        .ok_or_else(|| anyhow::anyhow!("{item_path}: Table missing column count at {cursor}"))?;
    cursor += 1;
    if cursor + 2 * col_cnt > items.len() {
        bail!(
            "{item_path}: Table declares {col_cnt} columns past len {}",
            items.len()
        );
    }
    for j in 0..col_cnt {
        let uuid_idx = cursor + 2 * j;
        let child_uuid = items[uuid_idx]
            .as_leaf()
            .ok_or_else(|| anyhow::anyhow!("{item_path}: column {j} class UUID is not a leaf"))?
            .to_owned();
        let child_family = ItemFamily::from_class_uuid(&child_uuid)?;
        upgrade_managed_item(
            child_family,
            &mut items[uuid_idx + 1],
            alloc,
            &format!("{item_path}.col[{j}]"),
        )?;
    }
    cursor += 2 * col_cnt;

    // 10 fixed slots after columns, then has_tip flag + optional ExtendedTooltip.
    let has_tip_slot = cursor + 10;
    if has_tip_slot >= items.len() {
        bail!("{item_path}: Table rev {rev} truncated before ExtendedTooltip");
    }
    let after_tip = if items[has_tip_slot].is("1") {
        let tip = items
            .get_mut(has_tip_slot + 1)
            .ok_or_else(|| anyhow::anyhow!("{item_path}: Table missing ExtendedTooltip"))?;
        upgrade_managed_item(
            ItemFamily::Decoration,
            tip,
            alloc,
            &format!("{item_path}.ExtendedTooltip"),
        )?;
        has_tip_slot + 2
    } else {
        has_tip_slot + 1
    };

    let mut cur = rev;
    if cur == 44 {
        // Table rev 44 (root 36) stops right after ExtendedTooltip; rev 47 adds
        // three location flags (`1, 1, 1` = None, since rev 44 had no search
        // additions) and three synthesized Additions.
        if items.len() != after_tip {
            bail!(
                "{item_path}: Table rev 44 expected 0 slots after ExtendedTooltip, got {}",
                items.len() - after_tip
            );
        }
        let add0 = synthesize_table_addition(alloc, table_id, &name, 0);
        let add1 = synthesize_table_addition(alloc, table_id, &name, 1);
        let add2 = synthesize_table_addition(alloc, table_id, &name, 2);
        items[0] = Node::leaf("47");
        items.extend([
            Node::leaf("1"),
            Node::leaf("1"),
            Node::leaf("1"),
            Node::leaf("1"),
            add0,
            Node::leaf("1"),
            add1,
            Node::leaf("1"),
            add2,
        ]);
        cur = 47;
    }

    // From rev 47 onwards: 3 location flags + 3 optional Additions.
    let mut add_cursor = after_tip + 3;
    for kind_idx in 0..3 {
        if add_cursor >= items.len() {
            bail!("{item_path}: Table rev {cur} truncated at addition {kind_idx}");
        }
        if items[add_cursor].is("1") {
            add_cursor += 1;
            let add_item = items
                .get_mut(add_cursor)
                .ok_or_else(|| anyhow::anyhow!("{item_path}: missing Addition {kind_idx}"))?;
            upgrade_managed_item(
                ItemFamily::Addition,
                add_item,
                alloc,
                &format!("{item_path}.Addition[{kind_idx}]"),
            )?;
            add_cursor += 1;
        } else {
            add_cursor += 1;
        }
    }

    while cur < 55 {
        let tail_len = items.len().saturating_sub(add_cursor);
        match cur {
            47 => {
                if tail_len != 0 {
                    bail!("{item_path}: Table rev 47 expected 0 tail slots, got {tail_len}");
                }
                items[0] = Node::leaf("48");
                items.push(Node::leaf("0"));
                cur = 48;
            }
            48 => {
                if tail_len != 1 {
                    bail!("{item_path}: Table rev 48 expected 1 tail slot, got {tail_len}");
                }
                items[0] = Node::leaf("49");
                items.extend(
                    ["1", "0", "0", "1", "0", "3", "3"]
                        .into_iter()
                        .map(Node::leaf),
                );
                cur = 49;
            }
            49 => {
                if tail_len != 8 {
                    bail!("{item_path}: Table rev 49 expected 8 tail slots, got {tail_len}");
                }
                items[0] = Node::leaf("50");
                items.push(Node::leaf("0"));
                cur = 50;
            }
            50 => {
                if tail_len != 9 {
                    bail!("{item_path}: Table rev 50 expected 9 tail slots, got {tail_len}");
                }
                items[0] = Node::leaf("51");
                items.extend(["1", "0"].into_iter().map(Node::leaf));
                cur = 51;
            }
            51 => {
                if tail_len != 11 {
                    bail!("{item_path}: Table rev 51 expected 11 tail slots, got {tail_len}");
                }
                items[0] = Node::leaf("53");
                items.extend(["0", "0", "0"].into_iter().map(Node::leaf));
                cur = 53;
            }
            53 => {
                if tail_len != 14 {
                    bail!("{item_path}: Table rev 53 expected 14 tail slots, got {tail_len}");
                }
                items[0] = Node::leaf("54");
                items.push(Node::leaf("0"));
                cur = 54;
            }
            54 => {
                if tail_len != 15 {
                    bail!("{item_path}: Table rev 54 expected 15 tail slots, got {tail_len}");
                }
                items[0] = Node::leaf("55");
                items.push(Node::leaf("0"));
                cur = 55;
            }
            other => bail!("{item_path}: unsupported Table revision {other}"),
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// FormRoot ladder: rev 28 -> 36 -> 37/38 -> 42 -> 46 -> 48 -> 49 -> 50
// ---------------------------------------------------------------------------

fn upgrade_form_root(body: &mut Node) -> Result<()> {
    let mut alloc = IdAllocator::from_form_body(body);
    let items = body
        .as_list_mut()
        .ok_or_else(|| anyhow::anyhow!("FormRoot is not a brace list"))?;
    let root_rev = items
        .first()
        .and_then(Node::parse_usize)
        .ok_or_else(|| anyhow::anyhow!("FormRoot missing numeric revision"))?;
    if root_rev >= 59 {
        // 8.5.1 (V76) native form root: never downgrade.
        return Ok(());
    }
    if items.len() < 24 {
        bail!("FormRoot rev {root_rev} too short (len={})", items.len());
    }

    // Header: fixed [0..=16], keyed bag flag at [17], keyed bag count at [18].
    let bag_cnt = items[18]
        .parse_usize()
        .ok_or_else(|| anyhow::anyhow!("FormRoot rev {root_rev} missing keyed bag count at [18]"))?;
    let mut cursor = 19 + 2 * bag_cnt;
    if cursor + 3 > items.len() {
        bail!(
            "FormRoot rev {root_rev} bag count {bag_cnt} overflows body len {}",
            items.len()
        );
    }

    // Form events + command set.
    upgrade_event_list(&mut items[cursor]);
    cursor += 2;

    // Optional AutoCommandBar.
    if items[cursor].is("1") {
        cursor += 1;
        let acb = items
            .get_mut(cursor)
            .ok_or_else(|| anyhow::anyhow!("FormRoot rev {root_rev} missing AutoCommandBar"))?;
        upgrade_managed_item(ItemFamily::Group, acb, &mut alloc, "Form.AutoCommandBar")?;
        cursor += 1;
    } else {
        cursor += 1;
    }

    // Counted top-level ChildItems: N pairs of (class_uuid, item).
    let child_count = items
        .get(cursor)
        .and_then(Node::parse_usize)
        .ok_or_else(|| anyhow::anyhow!("FormRoot rev {root_rev} missing child count at {cursor}"))?;
    cursor += 1;
    if cursor + 2 * child_count + 3 > items.len() {
        bail!(
            "FormRoot rev {root_rev} declares {child_count} children past len {}",
            items.len()
        );
    }
    for j in 0..child_count {
        let uuid_idx = cursor + 2 * j;
        let child_uuid = items[uuid_idx]
            .as_leaf()
            .ok_or_else(|| anyhow::anyhow!("FormRoot child {j} class UUID is not a leaf"))?
            .to_owned();
        let child_family = ItemFamily::from_class_uuid(&child_uuid)?;
        upgrade_managed_item(
            child_family,
            &mut items[uuid_idx + 1],
            &mut alloc,
            &format!("Form.ChildItems[{j}]"),
        )?;
    }
    cursor += 2 * child_count;

    // Anchor: two empty strings `"", ""` followed by navigator flag + optional navigator item.
    if !items[cursor].is("\"\"") || !items[cursor + 1].is("\"\"") {
        bail!(
            "FormRoot rev {root_rev} expected \"\", \"\" anchor at {cursor}, got {:?}, {:?}",
            items[cursor],
            items[cursor + 1]
        );
    }
    let nav_slot = cursor + 2;
    let nav_skip = if items[nav_slot].is("1") && items.get(nav_slot + 1).and_then(Node::as_list).is_some() {
        2
    } else {
        1
    };
    let mut rest = items.split_off(nav_slot);
    rest.drain(..nav_skip.min(rest.len()));

    // Normalize navigator slot to `0` (no navigator item in canonical root 50).
    let root_header_group = items[11].clone();
    items.push(Node::leaf("0"));

    // Monotonic trailer ladder: 28 -> 36 -> 37/38 -> 42 -> 46 -> 48 -> 49 -> 50.
    let mut cur = root_rev;
    while cur < 50 {
        match cur {
            28 => {
                if !rest.is_empty() {
                    bail!("FormRoot rev 28 expected empty trailer, got {} slots", rest.len());
                }
                // Root 28 defaults to VerticalScroll = useIfNecessary (`2`).
                rest.extend(["1", "\"\"", "2", "0"].into_iter().map(Node::leaf));
                cur = 36;
            }
            36 | 37 | 38 => {
                if rest.len() < 4 {
                    bail!(
                        "FormRoot rev {cur} expected at least 4 trailer slots, got {}",
                        rest.len()
                    );
                }
                // Root 38 may append caption-button items behind the 4 base slots;
                // they leave on upgrade to 42. Slot `rest[11]` (trailer[14]) inherits
                // root group orientation from header slot 11, and `rest[2]` repeats at `rest[12]`.
                let repeat_scroll = rest[2].clone();
                rest.truncate(4);
                rest.extend(
                    ["0", "0", "0", "0", "3", "3", "0"]
                        .into_iter()
                        .map(Node::leaf),
                );
                rest.push(root_header_group.clone());
                rest.push(repeat_scroll);
                cur = 42;
            }
            42 => {
                if rest.len() != 13 {
                    bail!("FormRoot rev 42 expected 13 trailer slots, got {}", rest.len());
                }
                rest.extend(["100", "1", "1", "0"].into_iter().map(Node::leaf));
                cur = 46;
            }
            46 => {
                if rest.len() != 17 {
                    bail!("FormRoot rev 46 expected 17 trailer slots, got {}", rest.len());
                }
                // Slot `rest[18]` (trailer[21]) echoes root group value from `rest[11]`.
                let group_val = rest[11].clone();
                rest.push(Node::leaf("0"));
                rest.push(group_val);
                cur = 48;
            }
            48 => {
                if rest.len() != 19 {
                    bail!("FormRoot rev 48 expected 19 trailer slots, got {}", rest.len());
                }
                rest.push(parse_literal("{49,0}"));
                cur = 49;
            }
            49 => {
                if rest.len() != 20 {
                    bail!("FormRoot rev 49 expected 20 trailer slots, got {}", rest.len());
                }
                if let Some(marker) = rest[19].as_list_mut()
                    && marker.first().is_some_and(|v| v.is("49"))
                {
                    marker[0] = Node::leaf("50");
                }
                rest.push(Node::leaf("1"));
                cur = 50;
            }
            other => bail!("unsupported FormRoot revision {other}"),
        }
    }

    items[0] = Node::leaf("50");
    items.extend(rest);
    Ok(())
}

/// Normalizes a historical managed form body (`outer 2/3/4`, `root 28..49`) to
/// canonical `outer 4`, `root 50` using strict grammar-aware migration ladders.
///
/// Returns:
/// - `Ok(None)` when the body is already canonical (`outer 4`, `root 50`), is a
///   native 8.5.1 V76 body (`root >= 59`), or is not a managed form container.
/// - `Ok(Some(text))` when upgraded cleanly to `outer 4`, `root 50`.
/// - `Err(...)` when a historical form contains an unknown `(family, rev)` or
///   structurally invalid record (fail-closed, never silently truncated).
pub(crate) fn upgrade_historical_form_body(plain: &str) -> Result<Option<String>> {
    let Some(start) = plain.find('{') else {
        return Ok(None);
    };
    let Some((mut container, end)) = parse_node(plain, start) else {
        return Ok(None);
    };
    let Some(outer_items) = container.as_list_mut() else {
        return Ok(None);
    };
    let Some(outer_rev) = outer_items.first().and_then(Node::parse_usize) else {
        return Ok(None);
    };
    let Some(root_items) = outer_items.get(1).and_then(Node::as_list) else {
        return Ok(None);
    };
    let Some(root_rev) = root_items.first().and_then(Node::parse_usize) else {
        return Ok(None);
    };

    // Never touch 8.5.1 (root >= 59) or already-canonical outer 4 / root 50.
    if root_rev >= 59 || (outer_rev == 4 && root_rev == 50) {
        return Ok(None);
    }
    if !matches!(outer_rev, 2 | 3 | 4) {
        return Ok(None);
    }
    // Short stub containers (fewer than 8 outer slots) are synthetic unit-test
    // envelopes rather than full managed form containers (8 or 10 slots).
    if outer_items.len() < 8 {
        return Ok(None);
    }
    if !matches!(root_rev, 28 | 36 | 37 | 38 | 42 | 46 | 48 | 49 | 50) {
        bail!("unsupported historical FormRoot revision {root_rev} in container {outer_rev}");
    }

    // Upgrade container envelope: outer 2 (8 slots) -> 4 (10 slots), outer 3 -> 4.
    match outer_rev {
        2 => {
            if outer_items.len() != 8 {
                bail!("FormBodyContainer rev 2 expected 8 slots, got {}", outer_items.len());
            }
            outer_items[0] = Node::leaf("4");
            outer_items.extend([Node::leaf("0"), Node::leaf("0")]);
        }
        3 => {
            if outer_items.len() != 10 {
                bail!("FormBodyContainer rev 3 expected 10 slots, got {}", outer_items.len());
            }
            outer_items[0] = Node::leaf("4");
        }
        4 => {}
        _ => unreachable!(),
    }

    // Upgrade FormRoot (`outer[1]`).
    upgrade_form_root(&mut outer_items[1])?;

    // Upgrade Form Commands (`outer[5]`): `{0, count, cmd_1..cmd_N}`.
    if let Some(cmds) = outer_items.get_mut(5).and_then(Node::as_list_mut)
        && cmds.len() >= 2
        && let Some(count) = cmds[1].parse_usize()
    {
        if 2 + count > cmds.len() {
            bail!(
                "Form Commands declares {count} entries past len {}",
                cmds.len()
            );
        }
        for j in 0..count {
            upgrade_command(&mut cmds[2 + j], &format!("Form.Commands[{j}]"))?;
        }
    }

    let mut out = String::with_capacity(plain.len() + plain.len() / 8);
    out.push_str(&plain[..start]);
    container.render(&mut out);
    out.push_str(&plain[end..]);
    Ok(Some(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_list_upgrades_short_and_legacy_closed_shapes() {
        let mut closed = parse_literal(
            r#"{1,9f2e5ddb-3492-4f5d-8f0d-416b8d1d5c5b,"ПриСозданииНаСервере",0,0}"#,
        );
        upgrade_event_list(&mut closed);
        assert_eq!(
            closed.rendered(),
            r#"{1,9f2e5ddb-3492-4f5d-8f0d-416b8d1d5c5b,"ПриСозданииНаСервере",1,0,9f2e5ddb-3492-4f5d-8f0d-416b8d1d5c5b,0,1}"#
        );

        let mut short = parse_literal(
            r#"{1,9f2e5ddb-3492-4f5d-8f0d-416b8d1d5c5b,"ПриСозданииНаСервере"}"#,
        );
        upgrade_event_list(&mut short);
        assert_eq!(short.rendered(), closed.rendered());

        // Idempotent on already-canonical list.
        upgrade_event_list(&mut closed);
        assert_eq!(closed.rendered(), short.rendered());
    }

    #[test]
    fn command_ladder_steps_monotonically_from_6_to_9() {
        let mut cmd = parse_literal(
            r#"{6,{1,409b9a53-7f7e-4178-86c1-33176c7c7a7a},"КомандаОК",{1,0},{1,0},{0,{0,{"B",1},0}},{0,0,0},{3,0,{0},"",-1,-1,1,0},"КомандаОК",3,0,0,{0,0}}"#,
        );
        upgrade_command(&mut cmd, "test").unwrap();
        let list = cmd.as_list().unwrap();
        assert_eq!(list[0].as_leaf(), Some("9"));
        assert_eq!(list.len(), 19);
        assert_eq!(list[7].rendered(), r#"{4,0,{0},"",-1,-1,1,0,""}"#);
        assert_eq!(
            list[13..].iter().map(Node::rendered).collect::<Vec<_>>(),
            vec!["1", "0", "1", "0", "0", "2"]
        );
    }

    #[test]
    fn root_42_command_bar_upgrades_to_canonical_root_50() {
        let plain = concat!(
            "\u{feff}{3,{42,0,0,0,0,1,0,0,00000000-0000-0000-0000-000000000000,1,{1,0},0,0,1,1,1,0,0,0,",
            "{1,9f2e5ddb-3492-4f5d-8f0d-416b8d1d5c5b,\"ПриСозданииНаСервере\",0,0},{0},1,",
            "{21,{-1,02023637-7868-4a5f-8576-835a76e0c9ba},0,0,1,{0,{0,{\"B\",1},0}},9,\"ФормаКоманднаяПанель\",",
            "{1,0},{1,0},0,1,0,0,0,2,2,{3,4,{0}},{7,3,0,1,100},{0,0,0},1,{0,0,1},0,1,0,0,0,3,3},",
            "0,\"\",\"\",1,{21,{0},0,0,0,7,\"Navigator\",{1,0},{1,0},0,1,0,0,0,2,2,{3,4,{0}},{7,3,0,1,100},{0,0,0},1,{0,0,1},0,1,0,0,0,3,3},",
            "1,\"\",0,0,0,0,0,0,3,3,0,0,0},\"\",{0,0},{0,0},{0,0},{0,0},{0,0},0,0}"
        );
        let upgraded = upgrade_historical_form_body(plain).unwrap().unwrap();
        assert_eq!(
            upgraded,
            concat!(
                "\u{feff}{4,{50,0,0,0,0,1,0,0,00000000-0000-0000-0000-000000000000,1,{1,0},0,0,1,1,1,0,0,0,",
                "{1,9f2e5ddb-3492-4f5d-8f0d-416b8d1d5c5b,\"ПриСозданииНаСервере\",1,0,9f2e5ddb-3492-4f5d-8f0d-416b8d1d5c5b,0,1},{0},1,",
                "{22,{-1,02023637-7868-4a5f-8576-835a76e0c9ba},0,0,0,9,\"ФормаКоманднаяПанель\",",
                "{1,0},{1,0},0,1,0,0,0,2,2,{3,4,{0}},{7,3,0,1,100},{0,0,0},1,{0,0,1},0,1,0,0,0,3,3,0},",
                "0,\"\",\"\",0,1,\"\",0,0,0,0,0,0,3,3,0,0,0,100,1,1,0,0,0,{50,0},1},\"\",{0,0},{0,0},{0,0},{0,0},{0,0},0,0}"
            )
        );
    }

    #[test]
    fn canonical_root_50_and_v85_root_59_are_never_touched() {
        assert_eq!(upgrade_historical_form_body("{4,{50,0},\"\",0}").unwrap(), None);
        assert_eq!(upgrade_historical_form_body("{4,{59,0},\"\",0}").unwrap(), None);
    }

    #[test]
    fn unknown_historical_revision_fails_closed_with_error() {
        let err = upgrade_historical_form_body("{3,{31,0},\"\",0,0,0,0,0,0,0}").unwrap_err();
        assert!(err.to_string().contains("unsupported historical FormRoot revision 31"));
    }

    #[test]
    fn usual_group_bag_steps_17_to_23_to_28_to_29_preserving_behavior() {
        let mut bag = parse_literal(
            r#"{17,1,0,0,0,{0},{1,0},{"Pattern"},"",{3,4,{0}},0,0,0,1,{1,0}}"#,
        );
        upgrade_group_bag("5", &mut bag, "test").unwrap();
        let list = bag.as_list().unwrap();
        assert_eq!(list[0].as_leaf(), Some("29"));
        assert_eq!(list.len(), 29);
        assert_eq!(list[5].rendered(), "{0,1,0}");
        assert_eq!(list[10].as_leaf(), Some("0"));
        assert_eq!(list[24].as_leaf(), Some("0"));
        assert_eq!(list[28].as_leaf(), Some("0"));
    }

    #[test]
    fn page_bag_preserves_horizontal_group_across_11_to_18() {
        let mut bag = parse_literal(
            r#"{11,{4,0,{0},"",-1,-1,1,0,""},1,0,{0},{1,0},1,{"Pattern"},"",{3,4,{0}}}"#,
        );
        upgrade_group_bag("4", &mut bag, "test").unwrap();
        let list = bag.as_list().unwrap();
        assert_eq!(list[0].as_leaf(), Some("18"));
        assert_eq!(list.len(), 20);
        assert_eq!(list[2].as_leaf(), Some("1"));
        assert_eq!(list[16].as_leaf(), Some("1"));
        assert_eq!(list[17].as_leaf(), Some("1"));
    }

    #[test]
    fn spreadsheet_bag_inherits_scrollbars_from_rev_8() {
        let mut bag = parse_literal(
            r#"{8,100,10,1,1,0,0,1,1,0,0,1,0,0,1,{3,4,{0}},1,1,{0},0}"#,
        );
        upgrade_field_bag("6", &mut bag, "test").unwrap();
        let list = bag.as_list().unwrap();
        assert_eq!(list[0].as_leaf(), Some("13"));
        assert_eq!(list.len(), 32);
        assert_eq!(list[28].as_leaf(), Some("1"));
        assert_eq!(list[29].as_leaf(), Some("1"));
    }

    #[test]
    fn spreadsheet_bag_upgrades_rev_9_preserving_scrollbars_and_scaling_mode() {
        let mut bag = parse_literal(
            r#"{9,100,15,1,1,0,0,1,0,0,0,1,0,0,1,{3,4,{0}},1,1,{0},1,1,0,0,1,0}"#,
        );
        upgrade_field_bag("6", &mut bag, "test").unwrap();
        let list = bag.as_list().unwrap();
        assert_eq!(list[0].as_leaf(), Some("13"));
        assert_eq!(list.len(), 32);
        assert_eq!(list[19].as_leaf(), Some("1"));
        assert_eq!(list[28].as_leaf(), Some("1"));
        assert_eq!(list[29].as_leaf(), Some("0"));
        assert_eq!(list[30].as_leaf(), Some("1"));
        assert_eq!(list[31].as_leaf(), Some("2"));

        let mut wrong_len = parse_literal(r#"{9,100,15}"#);
        assert!(upgrade_field_bag("6", &mut wrong_len, "test").is_err());
    }

    #[test]
    fn picture_decoration_bag_upgrades_rev_3_to_4_with_default_zoom() {
        let mut bag = parse_literal(
            r#"{3,{4,1,{0,fba4d196-f561-4c8a-8b55-f1b01723c64e},"",-1,-1,0,0,""},0,0,0,{1,0},{3,4,{0}},{3,0,{0},0,1,0,48312c09-257f-4b29-b280-284dd89efc1e},0,0,{0,1,0},0}"#,
        );
        upgrade_decoration_bag("1", &mut bag, "test").unwrap();
        let list = bag.as_list().unwrap();
        assert_eq!(list[0].as_leaf(), Some("4"));
        assert_eq!(list.len(), 13);
        assert_eq!(list[11].as_leaf(), Some("0"));
        assert_eq!(list[12].as_leaf(), Some("100"));

        let mut wrong_len = parse_literal(r#"{3,{4,0,{0},"",-1,-1,0,0,""},0}"#);
        assert!(upgrade_decoration_bag("1", &mut wrong_len, "test").is_err());
    }

    #[test]
    fn planner_field_bag_upgrades_rev_0_to_1_preserving_events() {
        let mut bag = parse_literal(
            r#"{0,0,0,1,1,0,0,{1,11111111-1111-1111-1111-111111111111,"OnCreate",1,0,11111111-1111-1111-1111-111111111111,0,1}}"#,
        );
        upgrade_field_bag("19", &mut bag, "test").unwrap();
        let list = bag.as_list().unwrap();
        assert_eq!(list[0].as_leaf(), Some("1"));
        assert_eq!(list.len(), 11);
        assert_eq!(list[8].as_leaf(), Some("0"));
        assert_eq!(list[9].as_leaf(), Some("0"));
        assert_eq!(list[10].as_leaf(), Some("0"));

        // Already canonical rev 1 stays untouched.
        upgrade_field_bag("19", &mut bag, "test").unwrap();
        assert_eq!(bag.as_list().unwrap().len(), 11);

        let mut wrong_len = parse_literal(r#"{0,0,0}"#);
        assert!(upgrade_field_bag("19", &mut wrong_len, "test").is_err());
    }

    #[test]
    fn checkbox_bag_upgrades_rev_10_to_11_preserving_checkbox_type() {
        let mut tumbler = parse_literal(r#"{10,0,{3,4,{0}},{3,4,{0}},2,{0},{3,4,{0}},{7,3,0,1,100},0,0,0,2}"#);
        upgrade_field_bag("3", &mut tumbler, "test").unwrap();
        let list = tumbler.as_list().unwrap();
        assert_eq!(list[0].as_leaf(), Some("11"));
        assert_eq!(list.len(), 13);
        assert_eq!(list[12].as_leaf(), Some("2"));

        let mut checkbox = parse_literal(r#"{10,0,{3,4,{0}},{3,4,{0}},1,{0},{3,4,{0}},{7,3,0,1,100},0,0,0,2}"#);
        upgrade_field_bag("3", &mut checkbox, "test").unwrap();
        assert_eq!(checkbox.as_list().unwrap()[12].as_leaf(), Some("1"));
    }

    #[test]
    fn usual_group_bag_upgrades_rev_12_preserving_orientation_and_title_path() {
        let mut bag = parse_literal(r#"{12,1,0,0,0,{0},{1,0},{"Pattern"},""}"#);
        upgrade_group_bag("5", &mut bag, "test").unwrap();
        let list = bag.as_list().unwrap();
        assert_eq!(list[0].as_leaf(), Some("29"));
        assert_eq!(list.len(), 29);
        assert_eq!(list[1].as_leaf(), Some("1"));
        assert_eq!(list[9].rendered(), AUTO_COLOR);
        assert_eq!(list[10].as_leaf(), Some("0"));
        assert_eq!(list[13].as_leaf(), Some("1"));
        assert_eq!(list[14].rendered(), "{1,0}");
        assert_eq!(list[22].as_leaf(), Some("1"));
        assert_eq!(list[27].as_leaf(), Some("1"));
        assert_eq!(list[28].as_leaf(), Some("0"));

        // Non-empty TitleDataPath at slot 5 stays untouched.
        let mut with_path = parse_literal(r#"{12,0,0,0,1,{2,1,"Заголовок"},{1,0},{"Pattern"},""}"#);
        upgrade_group_bag("5", &mut with_path, "test").unwrap();
        assert_eq!(with_path.as_list().unwrap()[5].rendered(), r#"{2,1,"Заголовок"}"#);

        // Wrong length fails closed.
        let mut short = parse_literal(r#"{12,1,0,0,0,{0},{1,0},{"Pattern"}}"#);
        assert!(upgrade_group_bag("5", &mut short, "test").is_err());
        let mut long = parse_literal(r#"{12,1,0,0,0,{0},{1,0},{"Pattern"},"",0}"#);
        assert!(upgrade_group_bag("5", &mut long, "test").is_err());
    }

    #[test]
    fn text_document_field_bag_upgrades_rev_3_preserving_custom_font() {
        let mut bag = parse_literal(
            r#"{3,50,10,1,1,0,{3,4,{0}},{3,4,{0}},{3,4,{0}},{7,1,2,{2},140,1,100}}"#,
        );
        upgrade_field_bag("7", &mut bag, "test").unwrap();
        let list = bag.as_list().unwrap();
        assert_eq!(list[0].as_leaf(), Some("5"));
        assert_eq!(list.len(), 16);
        assert_eq!(list[9].rendered(), "{7,1,2,{2},140,1,100}");
        assert_eq!(list[10].as_leaf(), Some("1"));
        assert_eq!(list[11].as_leaf(), Some("0"));
        assert_eq!(list[12].as_leaf(), Some("0"));
        assert_eq!(list[13].as_leaf(), Some("1"));
        assert_eq!(list[14].as_leaf(), Some("0"));
        assert_eq!(list[15].rendered(), "{0,1,0}");

        // Legacy font rev 6 upgrades to rev 7.
        let mut legacy_font = parse_literal(
            r#"{3,50,10,1,1,0,{3,4,{0}},{3,4,{0}},{3,4,{0}},{6,3,0,1}}"#,
        );
        upgrade_field_bag("7", &mut legacy_font, "test").unwrap();
        assert_eq!(legacy_font.as_list().unwrap()[9].rendered(), AUTO_FONT_V7);

        let mut short = parse_literal(r#"{3,50,10,1,1,0,{3,4,{0}},{3,4,{0}},{3,4,{0}}}"#);
        assert!(upgrade_field_bag("7", &mut short, "test").is_err());
    }

    #[test]
    fn input_field_bag_upgrades_rev_26_and_rejects_unproven_27_or_nonempty_v1_choice_list() {
        let raw = r#"{26,{1,0},0,0,2,2,1,2,2,2,2,2,2,2,2,2,{"U"},{"U"},"",0,{3,0,{0},"",-1,-1,1,0},0,0,2,3,00000000-0000-0000-0000-000000000000,{5004,0},{0,0},2,{1,0},{1,0},2,1,0,{"Pattern"},1,{0},{3,4,{0}},{3,4,{0}},{3,4,{0}},{6,3,0,1},1,{3,0,0},0}"#;
        let mut bag = parse_literal(raw);
        upgrade_field_bag("2", &mut bag, "test").unwrap();
        let list = bag.as_list().unwrap();
        assert_eq!(list[0].as_leaf(), Some("36"));
        assert_eq!(list.len(), 66);
        assert_eq!(list[1].rendered(), "{3,0}");
        assert_eq!(list[20].rendered(), r#"{4,0,{0},"",-1,-1,1,0,""}"#);
        assert_eq!(list[26].rendered(), "{5006,0}");
        assert_eq!(list[36].rendered(), "{0,1,0}");
        assert_eq!(list[40].rendered(), AUTO_FONT_V7);
        assert_eq!(list[44].rendered(), "{1,0}");
        assert_eq!(list[45].as_leaf(), Some("2"));
        assert_eq!(list[46].as_leaf(), Some("0"));
        assert_eq!(list[47].as_leaf(), Some("2"));
        assert_eq!(list[48].as_leaf(), Some("0"));
        assert_eq!(list[64].rendered(), "{5007,0}");

        // Unproven intermediate revision 27 fails closed.
        let mut rev27 = parse_literal(&raw.replacen("{26,", "{27,", 1));
        assert!(upgrade_field_bag("2", &mut rev27, "test").is_err());

        // Non-empty legacy ChoiceList rev 1 fails closed.
        let mut nonempty_cl = parse_literal(&raw.replacen("{1,0},", "{1,1,\"a\"},", 1));
        assert!(upgrade_field_bag("2", &mut nonempty_cl, "test").is_err());

        // Wrong length fails closed.
        let mut short = parse_literal(r#"{26,{1,0},0}"#);
        assert!(upgrade_field_bag("2", &mut short, "test").is_err());
    }

    #[test]
    fn table_ladder_steps_49_to_50_to_51_and_preserves_rev_50_height_variant() {
        let make_table = |rev: usize, tail: &str| {
            let mut prefix: Vec<String> = vec![
                rev.to_string(),
                "{10,1}".to_string(),
                "0".to_string(),
                "0".to_string(),
                "0".to_string(),
                "\"Список\"".to_string(),
            ];
            while prefix.len() < 48 {
                prefix.push("0".to_string());
            }
            prefix.push(AUTO_FONT_V7.to_string()); // 48
            prefix.push("0".to_string()); // 49
            prefix.push(AUTO_FONT_V7.to_string()); // 50
            prefix.push("0".to_string()); // 51
            prefix.push("0".to_string()); // 52
            prefix.push("0".to_string()); // 53
            prefix.push("0".to_string()); // 54 bag_cnt
            prefix.push("{0}".to_string()); // 55 events
            prefix.push("{0}".to_string()); // 56 cmd_set
            prefix.push("0".to_string()); // 57 no ContextMenu
            prefix.push("0".to_string()); // 58 no AutoCommandBar
            prefix.push("0".to_string()); // 59 col_cnt
            for _ in 0..10 {
                prefix.push("0".to_string());
            }
            prefix.push("0".to_string()); // has_tip = 0
            // 3 location flags + 3 absent additions
            prefix.extend(["1", "1", "1", "0", "0", "0"].into_iter().map(String::from));
            let body = format!("{{{},{tail}}}", prefix.join(","));
            parse_literal(&body)
        };

        // rev 49 (8 tail slots) -> 50 -> 51 -> 55
        let mut t49 = make_table(49, "0,1,0,0,1,0,3,3");
        let mut alloc = IdAllocator { next_id: 100 };
        upgrade_table(&mut t49, &mut alloc, "test").unwrap();
        let l49 = t49.as_list().unwrap();
        assert_eq!(l49[0].as_leaf(), Some("55"));
        let tail49 = &l49[l49.len() - 16..];
        assert_eq!(tail49[8].as_leaf(), Some("0"));
        assert_eq!(tail49[9].as_leaf(), Some("1"));
        assert_eq!(tail49[10].as_leaf(), Some("0"));

        // rev 50 (9 tail slots) preserves non-zero slot 8 (HeightControlVariant=3)
        let mut t50 = make_table(50, "0,1,0,0,1,0,3,3,3");
        upgrade_table(&mut t50, &mut alloc, "test").unwrap();
        let l50 = t50.as_list().unwrap();
        assert_eq!(l50[0].as_leaf(), Some("55"));
        let tail50 = &l50[l50.len() - 16..];
        assert_eq!(tail50[8].as_leaf(), Some("3"));
        assert_eq!(tail50[9].as_leaf(), Some("1"));
        assert_eq!(tail50[10].as_leaf(), Some("0"));

        // rev 50 with wrong tail length fails closed.
        let mut t50_bad = make_table(50, "0,1,0,0,1,0,3,3");
        assert!(upgrade_table(&mut t50_bad, &mut alloc, "test").is_err());
    }
}
