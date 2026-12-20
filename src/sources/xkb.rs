//! Short keyboard-layout names ("fi", "en") from the xkb registry, the way
//! status bars show them. Compositors report only the long description.

use std::collections::HashMap;
use std::fs;
use std::sync::OnceLock;

const REGISTRIES: [&str; 2] = [
    "/usr/share/X11/xkb/rules/evdev.xml",
    "/usr/share/xkeyboard-config-2/rules/evdev.xml",
];

/// Description to short name, for every layout and variant in the registry.
fn registry() -> &'static HashMap<String, String> {
    static REGISTRY: OnceLock<HashMap<String, String>> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        REGISTRIES
            .iter()
            .find_map(|path| fs::read_to_string(path).ok())
            .map(|xml| parse(&xml))
            .unwrap_or_default()
    })
}

/// The short name for a layout description, e.g. `Finnish` gives `fi`.
pub fn short_name(description: &str) -> String {
    if let Some(short) = registry().get(description) {
        return short.clone();
    }
    // Not in the registry: the first word, shortened, beats nothing.
    description
        .split(|c: char| !c.is_alphanumeric())
        .find(|w| !w.is_empty())
        .map(|w| w.chars().take(2).collect::<String>().to_lowercase())
        .unwrap_or_default()
}

/// Reads `<layout>` entries. A variant without its own short description
/// takes its layout's; a layout without one takes its name (`us`).
fn parse(xml: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for layout in blocks(xml, "layout") {
        let (head, variants) = match layout.find("<variantList>") {
            Some(i) => (&layout[..i], &layout[i..]),
            None => (layout, ""),
        };
        let short = tag(head, "shortDescription").or_else(|| tag(head, "name"));
        let Some(short) = short else { continue };
        if let Some(desc) = tag(head, "description") {
            map.insert(desc, short.clone());
        }
        for variant in blocks(variants, "variant") {
            if let Some(desc) = tag(variant, "description") {
                let own = tag(variant, "shortDescription");
                map.insert(desc, own.unwrap_or_else(|| short.clone()));
            }
        }
    }
    map
}

/// The contents of every `<name>…</name>` block in `xml`, outermost only.
fn blocks<'a>(xml: &'a str, name: &str) -> Vec<&'a str> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find(&open) {
        let body = &rest[start + open.len()..];
        let Some(end) = body.find(&close) else { break };
        out.push(&body[..end]);
        rest = &body[end + close.len()..];
    }
    out
}

/// The text of the first `<name>` element, entities decoded.
fn tag(xml: &str, name: &str) -> Option<String> {
    blocks(xml, name).first().map(|t| unescape(t.trim()))
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::{parse, short_name};

    const SAMPLE: &str = r"
    <layoutList>
      <layout>
        <configItem>
          <name>us</name>
          <shortDescription>en</shortDescription>
          <description>English (US)</description>
        </configItem>
        <variantList>
          <variant>
            <configItem>
              <name>altgr-intl</name>
              <description>English (intl., with AltGr dead keys)</description>
            </configItem>
          </variant>
        </variantList>
      </layout>
      <layout>
        <configItem>
          <name>fi</name>
          <shortDescription>fi</shortDescription>
          <description>Finnish</description>
        </configItem>
      </layout>
      <layout>
        <configItem>
          <name>xx</name>
          <description>Made &amp; Up</description>
        </configItem>
      </layout>
    </layoutList>";

    #[test]
    fn parses_layouts_and_variants() {
        let map = parse(SAMPLE);
        assert_eq!(
            map.get("English (US)").map(String::as_str),
            Some("en"),
            "layout"
        );
        assert_eq!(
            map.get("English (intl., with AltGr dead keys)")
                .map(String::as_str),
            Some("en"),
            "variant inherits the layout's short name"
        );
        assert_eq!(
            map.get("Finnish").map(String::as_str),
            Some("fi"),
            "second layout"
        );
        assert_eq!(
            map.get("Made & Up").map(String::as_str),
            Some("xx"),
            "name fallback"
        );
    }

    #[test]
    fn unknown_layouts_fall_back_to_a_prefix() {
        assert_eq!(short_name("Klingon (pIqaD)"), "kl", "fallback");
    }
}
