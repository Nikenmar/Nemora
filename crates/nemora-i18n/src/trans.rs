//! `<Trans>` as react-i18next 15.4.1 lays a string out, for a view that has no HTML: the translation
//! is parsed the way `html-parse-stringify` 3 parses it, and laid out into text, the call's components
//! and the basic elements react-i18next keeps on its own (`br`, `strong`, `i`, `p`), following its
//! `renderNodes` rule by rule.
//!
//! A component of the call either carries children of its own (`<span>{fileType}</span>`) or not. The
//! translation decides which children show: its own content, unless the tag is self-closing
//! (`<span/>`), or empty while the component's own children are elements. The view's strings have no
//! numbered tags (`<1>`) and no attributes; a numbered tag gives the text of its first child, and
//! attributes are ignored.

use crate::catalog::{Catalog, Options, Value};
use crate::js;

/// What a component of a `<Trans>` call carries itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Own {
    /// Nothing: `<span className="…" />`.
    Nothing,
    /// Text: `<span>{fileType}</span>`.
    Text,
    /// Elements: `<span>{artistComponents}</span>`.
    Elements,
}

/// A component passed in `components`, by its name in the translation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Component<'a> {
    pub name: &'a str,
    pub own: Own,
}

impl Piece {
    /// All the words in it.
    pub fn words(&self) -> String {
        match self {
            Self::Text(words) => words.clone(),
            Self::Component { children, .. } | Self::Element { children, .. } => {
                children.iter().flatten().map(Self::words).collect()
            }
        }
    }
}

/// A piece of a laid-out translation.
#[derive(Debug, Clone, PartialEq)]
pub enum Piece {
    Text(String),
    /// A component of the call, with the translation's content in it, or `None` for the children it
    /// carries itself.
    Component {
        name: String,
        children: Option<Vec<Piece>>,
    },
    /// A basic element kept without a component; `None` children for a void one (`<br/>`).
    Element {
        name: String,
        children: Option<Vec<Piece>>,
    },
}

/// A parsed node.
#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    Text(String),
    Tag { name: String, void: bool, children: Vec<Node> },
    Comment,
}

const VOID: [&str; 14] =
    ["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source", "track", "wbr"];
const KEEP: [&str; 4] = ["br", "strong", "i", "p"];

/// The next tag from byte `from`: `/<[a-zA-Z0-9\-\!\/](?:"[^"]*"|'[^']*'|[^'">])*>/`.
fn next_tag(html: &str, from: usize) -> Option<(usize, usize)> {
    let bytes = html.as_bytes();
    let mut start = from;
    'search: while let Some(offset) = html[start..].find('<') {
        let at = start + offset;
        let &first = bytes.get(at + 1)?;
        if !(first.is_ascii_alphanumeric() || matches!(first, b'-' | b'!' | b'/')) {
            start = at + 1;
            continue;
        }
        let mut i = at + 2;
        while i < bytes.len() {
            match bytes[i] {
                b'>' => return Some((at, i + 1)),
                quote @ (b'"' | b'\'') => match html[i + 1..].find(char::from(quote)) {
                    Some(close) => i += close + 2,
                    None => {
                        start = at + 1;
                        continue 'search;
                    }
                },
                _ => i += 1,
            }
        }
        start = at + 1;
    }
    None
}

/// `tag.match(/<\/?([^\s]+?)[/\s>]/)[1]`.
fn tag_name(tag: &str) -> String {
    let body = tag.strip_prefix("</").or_else(|| tag.strip_prefix('<')).unwrap_or(tag);
    let mut name = String::new();
    for (i, c) in body.char_indices() {
        if i > 0 && (c == '/' || c == '>' || js::is_js_space(c)) {
            return name;
        }
        if js::is_js_space(c) {
            return name;
        }
        name.push(c);
    }
    name
}

enum Slot {
    Text(String),
    Tag { name: String, void: bool, children: Vec<usize> },
    Comment,
}

/// `HTML.parse` from html-parse-stringify, with its quirks: text after a tag runs to the next `<`,
/// whitespace-only text between tags becomes one space, and a closing tag that does not match the
/// open one is skipped.
pub fn parse(html: &str) -> Vec<Node> {
    let mut slots: Vec<Slot> = Vec::new();
    let mut result: Vec<usize> = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    // The `current` of the JavaScript: a tag, or the top-level list (`None`).
    let mut current: Option<usize> = None;
    let mut level: i64 = -1;
    let push = |slots: &mut Vec<Slot>, slot: Slot| {
        slots.push(slot);
        slots.len() - 1
    };
    let text_until_tag = |from: usize| -> (String, Option<usize>) {
        match html[from..].find('<') {
            Some(at) => (html[from..from + at].to_owned(), Some(from + at)),
            None => (html[from..].to_owned(), None),
        }
    };
    if !html.starts_with('<') {
        let (text, _) = text_until_tag(0);
        let id = push(&mut slots, Slot::Text(text));
        result.push(id);
    }
    let mut from = 0;
    while let Some((start, end)) = next_tag(html, from) {
        from = end;
        let tag = &html[start..end];
        let is_open = !tag[1..].starts_with('/');
        let next_char = html[end..].chars().next();
        if tag.starts_with("<!--") {
            let id = push(&mut slots, Slot::Comment);
            if level < 0 {
                result.push(id);
            } else if let Slot::Tag { children, .. } = &mut slots[open[level as usize]] {
                children.push(id);
            }
            continue;
        }
        if is_open {
            level += 1;
            let name = tag_name(tag);
            let void = VOID.contains(&name.as_str()) || tag[..tag.len() - 1].ends_with('/');
            let id = push(&mut slots, Slot::Tag { name, void, children: Vec::new() });
            current = Some(id);
            if !void && next_char.is_some_and(|c| c != '<') {
                // `html.slice(start, html.indexOf('<', start))`: with no `<` left, all but the last
                // character.
                let text = match html[end..].find('<') {
                    Some(at) => html[end..end + at].to_owned(),
                    None => {
                        let rest = &html[end..];
                        rest[..rest.char_indices().last().map_or(0, |(i, _)| i)].to_owned()
                    }
                };
                let text_id = push(&mut slots, Slot::Text(text));
                if let Slot::Tag { children, .. } = &mut slots[id] {
                    children.push(text_id);
                }
            }
            if level == 0 {
                result.push(id);
            }
            if level >= 1
                && let Some(&parent) = open.get(level as usize - 1)
                && let Slot::Tag { children, .. } = &mut slots[parent]
            {
                children.push(id);
            }
            if open.len() <= level as usize {
                open.resize(level as usize + 1, 0);
            }
            open[level as usize] = id;
        }
        let current_void = matches!(current.map(|id| &slots[id]), Some(Slot::Tag { void: true, .. }));
        if !is_open || current_void {
            let closes = match current.map(|id| &slots[id]) {
                Some(Slot::Tag { void: true, .. }) => true,
                Some(Slot::Tag { name, .. }) => *name == tag[2..tag.len() - 1],
                _ => false,
            };
            if level > -1 && closes {
                level -= 1;
                current = if level == -1 { None } else { Some(open[level as usize]) };
            }
            if next_char.is_some_and(|c| c != '<') {
                let (mut text, next_tag_at) = text_until_tag(end);
                if text.chars().all(js::is_js_space) {
                    text = " ".to_owned();
                }
                let parent_len = if level == -1 {
                    result.len()
                } else {
                    match &slots[open[level as usize]] {
                        Slot::Tag { children, .. } => children.len(),
                        _ => 0,
                    }
                };
                if (next_tag_at.is_some() && level + parent_len as i64 >= 0) || text != " " {
                    let id = push(&mut slots, Slot::Text(text));
                    if level == -1 {
                        result.push(id);
                    } else if let Slot::Tag { children, .. } = &mut slots[open[level as usize]] {
                        children.push(id);
                    }
                }
            }
        }
    }
    fn build(slots: &[Slot], id: usize) -> Node {
        match &slots[id] {
            Slot::Text(text) => Node::Text(text.clone()),
            Slot::Comment => Node::Comment,
            Slot::Tag { name, void, children } => Node::Tag {
                name: name.clone(),
                void: *void,
                children: children.iter().map(|&c| build(slots, c)).collect(),
            },
        }
    }
    result.iter().map(|&id| build(&slots, id)).collect()
}

/// What a position of react-i18next's `reactNodes` holds.
#[derive(Clone, Copy)]
enum React {
    /// The root, holding the components (or nothing).
    Root,
    /// The `components` object itself.
    Map,
    /// A component, by its index in the call.
    Component(usize),
    /// A component's own text.
    OwnText,
    /// One of a component's own elements.
    OwnElement,
    Nothing,
}

struct Layout<'a> {
    catalog: &'a Catalog,
    components: Option<&'a [Component<'a>]>,
    /// Components react-i18next wraps so that their own children show (`<name/>` in the translation).
    wrapped: Vec<bool>,
    options: Options,
}

impl Layout<'_> {
    fn component(&self, name: &str) -> Option<usize> {
        self.components?.iter().position(|c| c.name == name)
    }

    fn has_children(&self, node: React) -> bool {
        match node {
            React::Root => true,
            React::Component(i) => self.components.is_some_and(|c| c[i].own != Own::Nothing) && !self.wrapped[i],
            _ => false,
        }
    }

    fn is_element(node: React) -> bool {
        matches!(node, React::Component(_) | React::OwnElement)
    }

    /// `getAsArray(getChildren(node))`, and whether that is an array of elements only.
    fn children_of(&self, node: React) -> (Vec<React>, bool) {
        match node {
            React::Root => match self.components {
                Some(_) => (vec![React::Map], false),
                None => (Vec::new(), true),
            },
            React::Component(i) if !self.wrapped[i] => match self.components.map(|c| c[i].own) {
                Some(Own::Text) => (vec![React::OwnText], false),
                Some(Own::Elements) => (vec![React::OwnElement], true),
                _ => (vec![React::Nothing], false),
            },
            _ => (vec![React::Nothing], false),
        }
    }

    /// renderInner: the translation's content, or `None` when the node's own children stay.
    fn render_inner(&self, node: React, ast: &[Node], root: &[React]) -> Option<Vec<Piece>> {
        let (children, all_elements) = self.children_of(node);
        let mapped = self.map(&children, ast, root);
        if all_elements && mapped.is_empty() && !matches!(node, React::Root) { None } else { Some(mapped) }
    }

    fn interpolate(&self, text: &str) -> String {
        self.catalog.interpolate_text(text, &self.options)
    }

    fn map(&self, react: &[React], ast: &[Node], root: &[React]) -> Vec<Piece> {
        let mut out = Vec::new();
        for node in ast {
            match node {
                Node::Text(text) => out.push(Piece::Text(self.interpolate(text))),
                Node::Comment => {}
                Node::Tag { name, void, children } => {
                    let index = leading_integer(name);
                    let mut child = index.and_then(|i| react.get(i).copied()).unwrap_or(React::Nothing);
                    if matches!(child, React::Nothing) && root.len() == 1 {
                        child = self.component(name).map_or(React::Nothing, React::Component);
                    }
                    let first_text = match children.first() {
                        Some(Node::Text(text)) => Some(self.interpolate(text)),
                        _ => None,
                    };
                    let with_translation = Self::is_element(child) && !children.is_empty() && !void;
                    if self.has_children(child) || with_translation {
                        let inner = self.render_inner(child, children, root);
                        match child {
                            React::Root => out.extend(inner.unwrap_or_default()),
                            React::Component(i) => out.push(Piece::Component {
                                name: self.components.map(|c| c[i].name).unwrap_or_default().to_owned(),
                                children: if self.wrapped[i] { None } else { inner },
                            }),
                            _ => {}
                        }
                    } else if index.is_none() {
                        if let Some(i) = self.component(name) {
                            out.push(Piece::Component {
                                name: name.clone(),
                                children: if self.wrapped[i] { None } else { Some(Vec::new()) },
                            });
                        } else if KEEP.contains(&name.as_str()) {
                            out.push(Piece::Element {
                                name: name.clone(),
                                children: if *void { None } else { Some(self.map(react, children, root)) },
                            });
                        } else if *void {
                            out.push(Piece::Text(format!("<{name} />")));
                        } else {
                            let inner = self.map(react, children, root);
                            out.push(Piece::Text(format!("<{name}>{}</{name}>", join_as_text(&inner))));
                        }
                    } else if let Some(text) = first_text.filter(|t| !t.is_empty()) {
                        out.push(Piece::Text(text));
                    }
                }
            }
        }
        out
    }
}

/// `parseInt(name, 10)` when it is a number.
fn leading_integer(name: &str) -> Option<usize> {
    let trimmed = name.trim_start_matches(js::is_js_space);
    let digits: String = trimmed.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() { None } else { digits.parse().ok() }
}

/// `${array}`: the pieces joined with commas, an element printing as `[object Object]`.
fn join_as_text(pieces: &[Piece]) -> String {
    pieces
        .iter()
        .map(|piece| match piece {
            Piece::Text(text) => text.clone(),
            _ => "[object Object]".to_owned(),
        })
        .collect::<Vec<_>>()
        .join(",")
}

impl Catalog {
    /// `<Trans i18nKey={key} values={values} components={components} />`, laid out; `components`
    /// `None` for a call without them.
    pub fn trans(&self, key: &str, values: &Options, components: Option<&[Component]>) -> Vec<Piece> {
        let mut options = Options::new().with("context", Value::Unset).with("count", Value::Unset);
        options = options.merged_with(values);
        options.set("defaultValue", Value::Text(key.to_owned()));
        options.set("ns", Value::List(vec!["translation".to_owned()]));
        let translation = self.t(key, &options);
        if translation.is_empty() {
            return Vec::new();
        }
        let needs_html = ["<br", "<strong", "<i", "<p"].iter().any(|tag| translation.contains(tag));
        if components.is_none() && !needs_html {
            return vec![Piece::Text(translation)];
        }
        let wrapped = components
            .unwrap_or_default()
            .iter()
            .map(|c| {
                c.own != Own::Nothing
                    && (translation.contains(&format!("{}/>", c.name))
                        || translation.contains(&format!("{} />", c.name)))
            })
            .collect();
        let mut data = Options::new();
        for component in components.unwrap_or_default() {
            data.set(component.name, Value::Object);
        }
        let layout = Layout { catalog: self, components, wrapped, options: data.merged_with(&options) };
        let ast = parse(&format!("<0>{translation}</0>"));
        let root: Vec<React> = if components.is_some() { vec![React::Map] } else { Vec::new() };
        layout.map(&[React::Root], &ast, &root)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_as_html_parse_stringify() {
        let nodes = parse("<0>a <span>b</span><br/> c</0>");
        let Node::Tag { children, .. } = &nodes[0] else { panic!() };
        assert_eq!(children.len(), 4);
        assert_eq!(children[0], Node::Text("a ".into()));
        assert!(matches!(&children[2], Node::Tag { name, void: true, .. } if name == "br"));
        assert_eq!(children[3], Node::Text(" c".into()));
    }

    #[test]
    fn own_children_show_for_a_self_closing_tag() {
        let mut catalog = Catalog::new("en");
        catalog.add_bundle("en", r#"{"k":"Type <span/> only","m":"Type <span>{{x}}</span>"}"#).unwrap();
        let span = [Component { name: "span", own: Own::Text }];
        assert_eq!(
            catalog.trans("k", &Options::new(), Some(&span)),
            vec![
                Piece::Text("Type ".into()),
                Piece::Component { name: "span".into(), children: None },
                Piece::Text(" only".into())
            ]
        );
        assert_eq!(
            catalog.trans("m", &Options::new().text("x", "X"), Some(&span)),
            vec![
                Piece::Text("Type ".into()),
                Piece::Component { name: "span".into(), children: Some(vec![Piece::Text("X".into())]) }
            ]
        );
    }
}
