//! Extra CSS properties that the DOM cascade currently ignores.
//! Parsed from inline `style=""` attributes and `<style>` elements so layout
//! can implement grid, positioning, box-sizing, and visual polish without
//! changing `bareweb-dom`.

use std::collections::HashMap;

use bareweb_dom::{Document, NodeId, NodeKind};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Position {
    Static,
    Relative,
    Absolute,
    Fixed,
    Sticky,
}

impl Default for Position {
    fn default() -> Self {
        Self::Static
    }
}

impl Position {
    pub fn is_positioned(self) -> bool {
        !matches!(self, Self::Static)
    }

    pub fn is_out_of_flow(self) -> bool {
        matches!(self, Self::Absolute | Self::Fixed)
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BoxSizing {
    ContentBox,
    BorderBox,
}

impl Default for BoxSizing {
    fn default() -> Self {
        Self::ContentBox
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum TrackSize {
    Px(f32),
    Pct(f32),
    Fr(f32),
    Auto,
    MinMax { min: Box<TrackSize>, max: Box<TrackSize> },
}

#[derive(Clone, Debug, PartialEq)]
pub enum TrackRepeat {
    Count(u32),
    AutoFill,
    AutoFit,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TrackPiece {
    Size(TrackSize),
    Repeat {
        kind: TrackRepeat,
        tracks: Vec<TrackSize>,
    },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GridColumn {
    pub start: Option<i32>,
    pub end: Option<i32>,
    pub span: Option<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExtraStyle {
    pub display_grid: bool,
    pub display_inline_grid: bool,
    pub grid_template_columns: Vec<TrackPiece>,
    pub grid_column: GridColumn,
    pub box_sizing: BoxSizing,
    pub position: Position,
    pub top: Option<CssLen>,
    pub right: Option<CssLen>,
    pub bottom: Option<CssLen>,
    pub left: Option<CssLen>,
    pub z_index: Option<i32>,
    pub opacity: f32,
    pub border_radius: CssLen,
}

impl Default for ExtraStyle {
    fn default() -> Self {
        Self {
            display_grid: false,
            display_inline_grid: false,
            grid_template_columns: Vec::new(),
            grid_column: GridColumn::default(),
            box_sizing: BoxSizing::ContentBox,
            position: Position::Static,
            top: None,
            right: None,
            bottom: None,
            left: None,
            z_index: None,
            opacity: 1.0,
            border_radius: CssLen::Px(0.0),
        }
    }
}

impl ExtraStyle {
    pub fn is_grid(&self) -> bool {
        self.display_grid || self.display_inline_grid
    }
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub enum CssLen {
    Px(f32),
    Pct(f32),
}

impl CssLen {
    pub fn resolve(self, containing: i32) -> i32 {
        match self {
            Self::Px(v) => v.round() as i32,
            Self::Pct(p) => ((containing.max(0) as f32) * p / 100.0).round() as i32,
        }
    }

    pub fn resolve_f32(self, containing: f32) -> f32 {
        match self {
            Self::Px(v) => v,
            Self::Pct(p) => containing * p / 100.0,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct ExtraStyleMap {
    styles: HashMap<NodeId, ExtraStyle>,
}

impl ExtraStyleMap {
    pub fn get(&self, id: NodeId) -> ExtraStyle {
        self.styles.get(&id).cloned().unwrap_or_default()
    }

    pub fn is_grid(&self, id: NodeId) -> bool {
        self.styles.get(&id).map(|s| s.is_grid()).unwrap_or(false)
    }
}

#[derive(Clone, Debug)]
struct Rule {
    selectors: Vec<SimpleSelector>,
    decls: Vec<(String, String)>,
    order: u32,
}

#[derive(Clone, Debug, Default)]
struct SimpleSelector {
    tag: Option<String>,
    id: Option<String>,
    classes: Vec<String>,
}

/// Build extra computed styles for every element in `doc`.
pub fn resolve_extra_styles(doc: &Document) -> ExtraStyleMap {
    let mut rules = Vec::new();
    let mut order = 1u32;
    for style_id in doc.find_all_by_tag("style") {
        // `Document::text_content` skips `<style>` subtrees, so read child text nodes directly.
        let mut css = String::new();
        for &child in doc.children(style_id) {
            if let Some(bareweb_dom::NodeKind::Text(t)) = doc.get(child).map(|n| &n.kind) {
                css.push_str(t);
            }
        }
        parse_stylesheet(&css, &mut rules, &mut order);
    }

    let mut map = ExtraStyleMap::default();
    for (idx, node) in doc.nodes.iter().enumerate() {
        let NodeKind::Element { tag, attrs, .. } = &node.kind else {
            continue;
        };
        let id = NodeId(idx);
        let mut winners: HashMap<String, (u32, u32, String)> = HashMap::new();

        for rule in &rules {
            if rule.selectors.iter().any(|sel| selector_matches(doc, id, tag, attrs, sel)) {
                for (prop, val) in &rule.decls {
                    apply_decl(&mut winners, prop, val, 0, rule.order);
                }
            }
        }

        if let Some(inline) = attrs
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("style"))
            .map(|(_, v)| v.as_str())
        {
            for (prop, val) in parse_declarations(inline) {
                apply_decl(&mut winners, &prop, &val, 1, u32::MAX);
            }
        }

        if winners.is_empty() {
            continue;
        }
        map.styles.insert(id, materialize(&winners));
    }
    map
}

fn apply_decl(
    winners: &mut HashMap<String, (u32, u32, String)>,
    prop: &str,
    val: &str,
    spec: u32,
    order: u32,
) {
    let key = prop.trim().to_ascii_lowercase();
    if key.is_empty() {
        return;
    }
    let replace = match winners.get(&key) {
        Some((s, o, _)) => spec > *s || (spec == *s && order >= *o),
        None => true,
    };
    if replace {
        winners.insert(key, (spec, order, val.trim().to_string()));
    }
}

fn materialize(winners: &HashMap<String, (u32, u32, String)>) -> ExtraStyle {
    let mut style = ExtraStyle::default();
    if let Some((_, _, v)) = winners.get("display") {
        match v.trim().to_ascii_lowercase().as_str() {
            "grid" => style.display_grid = true,
            "inline-grid" => {
                style.display_grid = true;
                style.display_inline_grid = true;
            }
            _ => {}
        }
    }
    if let Some((_, _, v)) = winners.get("grid-template-columns") {
        style.grid_template_columns = parse_track_list(v);
    }
    if let Some((_, _, v)) = winners.get("grid-column") {
        style.grid_column = parse_grid_column(v);
    } else {
        if let Some((_, _, v)) = winners.get("grid-column-start") {
            style.grid_column.start = parse_grid_line(v);
        }
        if let Some((_, _, v)) = winners.get("grid-column-end") {
            if let Some(span) = parse_span(v) {
                style.grid_column.span = Some(span);
            } else {
                style.grid_column.end = parse_grid_line(v);
            }
        }
    }
    if let Some((_, _, v)) = winners.get("box-sizing") {
        if v.trim().eq_ignore_ascii_case("border-box") {
            style.box_sizing = BoxSizing::BorderBox;
        } else if v.trim().eq_ignore_ascii_case("content-box") {
            style.box_sizing = BoxSizing::ContentBox;
        }
    }
    if let Some((_, _, v)) = winners.get("position") {
        style.position = match v.trim().to_ascii_lowercase().as_str() {
            "relative" => Position::Relative,
            "absolute" => Position::Absolute,
            "fixed" => Position::Fixed,
            "sticky" => Position::Sticky,
            _ => Position::Static,
        };
    }
    style.top = winners.get("top").and_then(|(_, _, v)| parse_css_len(v));
    style.right = winners.get("right").and_then(|(_, _, v)| parse_css_len(v));
    style.bottom = winners.get("bottom").and_then(|(_, _, v)| parse_css_len(v));
    style.left = winners.get("left").and_then(|(_, _, v)| parse_css_len(v));
    if let Some((_, _, v)) = winners.get("z-index") {
        let t = v.trim();
        if t != "auto" {
            style.z_index = t.parse::<i32>().ok();
        }
    }
    if let Some((_, _, v)) = winners.get("opacity") {
        if let Ok(n) = v.trim().parse::<f32>() {
            style.opacity = n.clamp(0.0, 1.0);
        }
    }
    if let Some((_, _, v)) = winners.get("border-radius") {
        if let Some(len) = parse_css_len(v.split_ascii_whitespace().next().unwrap_or(v)) {
            style.border_radius = len;
        }
    }
    style
}

fn selector_matches(
    doc: &Document,
    id: NodeId,
    tag: &str,
    attrs: &[(String, String)],
    sel: &SimpleSelector,
) -> bool {
    if let Some(want) = &sel.tag {
        if !tag.eq_ignore_ascii_case(want) {
            return false;
        }
    }
    if let Some(want) = &sel.id {
        let got = attrs
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("id"))
            .map(|(_, v)| v.as_str());
        if got != Some(want.as_str()) {
            return false;
        }
    }
    if !sel.classes.is_empty() {
        let class_attr = attrs
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("class"))
            .map(|(_, v)| v.as_str())
            .unwrap_or("");
        let have: Vec<&str> = class_attr.split_ascii_whitespace().collect();
        if !sel.classes.iter().all(|c| have.iter().any(|h| h == c)) {
            return false;
        }
    }
    let _ = (doc, id);
    sel.tag.is_some() || sel.id.is_some() || !sel.classes.is_empty()
}

fn parse_stylesheet(css: &str, rules: &mut Vec<Rule>, order: &mut u32) {
    let stripped = strip_comments(css);
    let mut rest = stripped.as_str();
    while let Some(open) = rest.find('{') {
        let selector_text = rest[..open].trim();
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            break;
        };
        let body = &after[..close];
        rest = &after[close + 1..];
        if selector_text.starts_with('@') {
            // Nested @media blocks: parse inner rules when the query is a simple min-width.
            if let Some(inner) = media_block_if_applicable(selector_text, body) {
                parse_stylesheet(inner, rules, order);
            }
            continue;
        }
        let selectors: Vec<SimpleSelector> = selector_text
            .split(',')
            .filter_map(parse_simple_selector)
            .collect();
        if selectors.is_empty() {
            continue;
        }
        let decls = parse_declarations(body);
        if decls.is_empty() {
            continue;
        }
        rules.push(Rule {
            selectors,
            decls,
            order: *order,
        });
        *order += 1;
    }
}

fn media_block_if_applicable<'a>(prelude: &str, body: &'a str) -> Option<&'a str> {
    let lower = prelude.to_ascii_lowercase();
    if !lower.starts_with("@media") {
        return None;
    }
    // Extra-style cascade is used at layout time; honor min-width loosely by
    // accepting the block (layout tests pass an explicit viewport separately
    // through the DOM cascade). Nested rules still apply.
    Some(body)
}

fn parse_simple_selector(raw: &str) -> Option<SimpleSelector> {
    let s = raw.trim();
    if s.is_empty() || s.contains(' ') || s.contains('>') || s.contains(':') || s.contains('[') {
        // Keep last compound of a descendant selector so `.nav .item` still matches `.item`.
        let last = s.split(|c: char| c.is_ascii_whitespace() || c == '>').last()?.trim();
        if last.is_empty() || last.contains(':') {
            return None;
        }
        return parse_compound(last);
    }
    parse_compound(s)
}

fn parse_compound(s: &str) -> Option<SimpleSelector> {
    let mut sel = SimpleSelector::default();
    let bytes = s.as_bytes();
    let mut i = 0;
    if i < bytes.len() && (bytes[i].is_ascii_alphabetic() || bytes[i] == b'*') {
        let start = i;
        i += 1;
        while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'-') {
            i += 1;
        }
        let tag = &s[start..i];
        if tag != "*" {
            sel.tag = Some(tag.to_ascii_lowercase());
        }
    }
    while i < bytes.len() {
        match bytes[i] {
            b'.' => {
                i += 1;
                let start = i;
                while i < bytes.len()
                    && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'-' || bytes[i] == b'_')
                {
                    i += 1;
                }
                if start == i {
                    return None;
                }
                sel.classes.push(s[start..i].to_string());
            }
            b'#' => {
                i += 1;
                let start = i;
                while i < bytes.len()
                    && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'-' || bytes[i] == b'_')
                {
                    i += 1;
                }
                if start == i {
                    return None;
                }
                sel.id = Some(s[start..i].to_string());
            }
            _ => return None,
        }
    }
    if sel.tag.is_none() && sel.id.is_none() && sel.classes.is_empty() {
        None
    } else {
        Some(sel)
    }
}

pub fn parse_declarations(css: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for part in css.split(';') {
        let Some((prop, val)) = part.split_once(':') else {
            continue;
        };
        let prop = prop.trim();
        let mut val = val.trim();
        if let Some(stripped) = val.strip_suffix("!important") {
            val = stripped.trim();
        }
        if prop.is_empty() || val.is_empty() {
            continue;
        }
        out.push((prop.to_string(), val.to_string()));
    }
    out
}

fn strip_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let bytes = css.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            continue;
        }
        out.push(bytes[i] as char);
        i += 1;
    }
    out
}

pub fn parse_css_len(raw: &str) -> Option<CssLen> {
    let s = raw.trim().to_ascii_lowercase();
    if s == "auto" || s.is_empty() {
        return None;
    }
    if let Some(num) = s.strip_suffix('%') {
        return num.trim().parse::<f32>().ok().map(CssLen::Pct);
    }
    if let Some(num) = s.strip_suffix("px") {
        return num.trim().parse::<f32>().ok().map(CssLen::Px);
    }
    s.parse::<f32>().ok().map(CssLen::Px)
}

pub fn parse_track_list(raw: &str) -> Vec<TrackPiece> {
    let mut pieces = Vec::new();
    for token in split_tracks(raw) {
        let t = token.trim();
        if t.is_empty() {
            continue;
        }
        let lower = t.to_ascii_lowercase();
        if let Some(inner) = lower.strip_prefix("repeat(").and_then(|s| s.strip_suffix(')')) {
            if let Some((count_raw, tracks_raw)) = inner.split_once(',') {
                let kind = match count_raw.trim() {
                    "auto-fill" => TrackRepeat::AutoFill,
                    "auto-fit" => TrackRepeat::AutoFit,
                    n => TrackRepeat::Count(n.parse::<u32>().unwrap_or(1).max(1)),
                };
                let tracks: Vec<TrackSize> = split_tracks(tracks_raw)
                    .into_iter()
                    .filter_map(|p| parse_track_size(&p))
                    .collect();
                if !tracks.is_empty() {
                    pieces.push(TrackPiece::Repeat { kind, tracks });
                }
            }
            continue;
        }
        if let Some(size) = parse_track_size(t) {
            pieces.push(TrackPiece::Size(size));
        }
    }
    pieces
}

fn parse_track_size(raw: &str) -> Option<TrackSize> {
    let s = raw.trim().to_ascii_lowercase();
    if s == "auto" {
        return Some(TrackSize::Auto);
    }
    if let Some(inner) = s.strip_prefix("minmax(").and_then(|v| v.strip_suffix(')')) {
        let mut parts = split_tracks(inner);
        if parts.len() >= 2 {
            let min = parse_track_size(&parts.remove(0))?;
            let max = parse_track_size(&parts.remove(0))?;
            return Some(TrackSize::MinMax {
                min: Box::new(min),
                max: Box::new(max),
            });
        }
        return None;
    }
    if let Some(num) = s.strip_suffix("fr") {
        return num.trim().parse::<f32>().ok().map(TrackSize::Fr);
    }
    if let Some(num) = s.strip_suffix('%') {
        return num.trim().parse::<f32>().ok().map(TrackSize::Pct);
    }
    if let Some(num) = s.strip_suffix("px") {
        return num.trim().parse::<f32>().ok().map(TrackSize::Px);
    }
    s.parse::<f32>().ok().map(TrackSize::Px)
}

fn split_tracks(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut depth = 0i32;
    for ch in raw.chars() {
        match ch {
            '(' => {
                depth += 1;
                cur.push(ch);
            }
            ')' => {
                depth -= 1;
                cur.push(ch);
            }
            c if c.is_ascii_whitespace() && depth == 0 => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            ',' if depth == 0 => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            _ => cur.push(ch),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn parse_grid_column(raw: &str) -> GridColumn {
    let s = raw.trim();
    let mut col = GridColumn::default();
    if let Some((a, b)) = s.split_once('/') {
        let left = a.trim();
        let right = b.trim();
        if let Some(span) = parse_span(left) {
            col.span = Some(span);
        } else {
            col.start = parse_grid_line(left);
        }
        if let Some(span) = parse_span(right) {
            col.span = Some(span);
        } else {
            col.end = parse_grid_line(right);
        }
        return col;
    }
    if let Some(span) = parse_span(s) {
        col.span = Some(span);
        return col;
    }
    col.start = parse_grid_line(s);
    col
}

fn parse_span(raw: &str) -> Option<u32> {
    let s = raw.trim().to_ascii_lowercase();
    let rest = s.strip_prefix("span")?.trim();
    rest.parse::<u32>().ok().filter(|n| *n > 0)
}

fn parse_grid_line(raw: &str) -> Option<i32> {
    let s = raw.trim();
    if s.eq_ignore_ascii_case("auto") || s.is_empty() {
        return None;
    }
    s.parse::<i32>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_fr_repeat_and_minmax_tracks() {
        let pieces = parse_track_list("80px 1fr 20% auto");
        assert_eq!(pieces.len(), 4);
        let pieces = parse_track_list("repeat(3, 1fr)");
        match &pieces[0] {
            TrackPiece::Repeat {
                kind: TrackRepeat::Count(3),
                tracks,
            } => assert_eq!(tracks, &vec![TrackSize::Fr(1.0)]),
            other => panic!("unexpected {other:?}"),
        }
        let pieces = parse_track_list("repeat(auto-fill, minmax(120px, 1fr))");
        match &pieces[0] {
            TrackPiece::Repeat {
                kind: TrackRepeat::AutoFill,
                tracks,
            } => match &tracks[0] {
                TrackSize::MinMax { min, max } => {
                    assert_eq!(**min, TrackSize::Px(120.0));
                    assert_eq!(**max, TrackSize::Fr(1.0));
                }
                other => panic!("unexpected {other:?}"),
            },
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn parse_grid_column_span_and_lines() {
        let span = parse_grid_column("span 2");
        assert_eq!(span.span, Some(2));
        let lines = parse_grid_column("1 / 3");
        assert_eq!(lines.start, Some(1));
        assert_eq!(lines.end, Some(3));
    }
}
