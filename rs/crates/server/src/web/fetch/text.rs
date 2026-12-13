//! Extract visible page text and truncate at a Unicode character boundary.

use super::MAX_TEXT;
use scraper::{ElementRef, Html, Node};

fn hidden(element: ElementRef<'_>) -> bool {
    matches!(
        element.value().name(),
        "head" | "script" | "style" | "noscript" | "template" | "svg" | "nav" | "iframe"
    ) || element.attr("hidden").is_some()
        || element.attr("aria-hidden") == Some("true")
}

fn block(element: ElementRef<'_>) -> bool {
    matches!(
        element.value().name(),
        "article"
            | "aside"
            | "blockquote"
            | "br"
            | "div"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "hr"
            | "li"
            | "main"
            | "p"
            | "pre"
            | "section"
            | "td"
            | "th"
            | "tr"
    )
}

fn html_text(input: &str) -> String {
    let dom = Html::parse_document(input);
    let root = dom.root_element();
    let mut text = String::new();
    let mut node = *root;
    loop {
        let skip = ElementRef::wrap(node).is_some_and(hidden);
        if let Node::Text(value) = node.value() {
            text.push_str(value);
        }
        if ElementRef::wrap(node).is_some_and(block) && !skip {
            text.push('\n');
        }
        if !skip && let Some(child) = node.first_child() {
            node = child;
            continue;
        }
        loop {
            if node.id() == root.id() {
                return text;
            }
            if let Some(sibling) = node.next_sibling() {
                node = sibling;
                break;
            }
            let Some(parent) = node.parent() else {
                return text;
            };
            node = parent;
            if ElementRef::wrap(node).is_some_and(block) {
                text.push('\n');
            }
        }
    }
}

pub(super) fn extract(bytes: &[u8], html: bool) -> (String, bool) {
    let input = String::from_utf8_lossy(bytes);
    let raw = if html {
        html_text(&input)
    } else {
        input.into_owned()
    };
    let normalized = raw
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    let mut chars = normalized.chars().filter(|c| !c.is_control() || *c == '\n');
    let text = chars.by_ref().take(MAX_TEXT).collect();
    (text, chars.next().is_some())
}
