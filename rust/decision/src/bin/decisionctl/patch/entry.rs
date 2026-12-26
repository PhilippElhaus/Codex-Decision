//! Only explicit local module tags in the production body are entry points.
use super::*;
use std::collections::BTreeSet;

pub(super) fn filename(name: &str) -> bool {
    let Some(stem) = name
        .strip_suffix(".js")
        .or_else(|| name.strip_suffix(".mjs"))
    else {
        return false;
    };
    if stem.is_empty()
        || stem.len() > 156
        || stem.starts_with('.')
        || stem.ends_with('.')
        || stem.contains("..")
        || !stem
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-$".contains(&b))
    {
        return false;
    }
    let base = stem.split('.').next().unwrap().to_ascii_lowercase();
    !matches!(base.as_str(), "con" | "prn" | "aux" | "nul")
        && !(base.len() == 4
            && (base.starts_with("com") || base.starts_with("lpt"))
            && base.as_bytes()[3].is_ascii_digit())
}

fn attribute(text: &str) -> Option<(&str, &str)> {
    let value = text.trim_start().strip_prefix('=')?.trim_start();
    let quote = value.chars().next()?;
    matches!(quote, '\'' | '"').then_some(())?;
    let (value, rest) = value[1..].split_once(quote)?;
    (rest.is_empty() || rest.starts_with(char::is_whitespace)).then_some((value, rest))
}

fn module(mut attrs: &str) -> Option<&str> {
    let mut seen = BTreeSet::new();
    let mut file = None;
    while !attrs.trim().is_empty() {
        let start = attrs.trim_start();
        let (key, rest) = start.split_at(
            start
                .find(|c: char| !c.is_ascii_alphabetic())
                .unwrap_or(start.len()),
        );
        if !seen.insert(key) {
            return None;
        }
        attrs = rest;
        match key {
            "type" | "src" => {
                let (value, rest) = attribute(attrs)?;
                attrs = rest;
                if key == "type" {
                    if value != "module" {
                        return None;
                    }
                } else {
                    let name = value
                        .strip_prefix("./assets/")
                        .or_else(|| value.strip_prefix("assets/"))?;
                    if !filename(name) {
                        return None;
                    }
                    file = Some(name);
                }
            }
            "crossorigin" if attrs.trim_start().starts_with('=') => {
                let (value, rest) = attribute(attrs)?;
                if !matches!(value, "" | "anonymous") {
                    return None;
                }
                attrs = rest;
            }
            "crossorigin" | "defer" => (),
            _ => return None,
        }
    }
    seen.contains("type").then_some(file)?
}

pub(super) fn scripts(index: &str, root: &Path) -> Option<(String, String, Vec<u8>)> {
    if index.len() > 512 * 1024
        || index.contains("decision-")
        || index.matches("<!-- PROD_CSP_TAG_HERE -->").count() != 1
    {
        return None;
    }
    let (head, mut tail) = index.split_at(index.find("<script")?);
    let compact: String = head.chars().filter(|c| !c.is_ascii_whitespace()).collect();
    if head.contains("</body>")
        || !head.contains("<body")
        || head.rfind("<!--") > head.rfind("-->")
        || compact.matches("id=\"root\"").count() + compact.matches("id='root'").count() != 1
    {
        return None;
    }
    let mut seen = BTreeSet::new();
    let mut entry = None;
    let mut runtime = None;
    let mut budget = 32 * 1024 * 1024usize;
    while let Some(open) = tail.strip_prefix("<script") {
        if !open.starts_with(char::is_whitespace) {
            return None;
        }
        let (attrs, rest) = open.split_once('>')?;
        let file = module(attrs)?;
        let stem = file.split('.').next()?;
        let key = if stem.bytes().all(|b| b.is_ascii_digit()) {
            stem
        } else {
            file
        };
        if seen.len() >= 64 || !seen.insert(key.to_ascii_lowercase()) {
            return None;
        }
        let rest = rest.trim_start().strip_prefix("</script>")?;
        entry.get_or_insert_with(|| tail[..tail.len() - rest.len()].to_owned());
        let path = format!("webview/assets/{file}");
        let bytes = exact(root, &path).ok()?;
        budget = budget.checked_sub(bytes.len())?;
        let text = as_text(&bytes).ok()?;
        if text.contains("__rspack_esm_ids") && text.contains("__webpack_modules__") {
            // Count possible runtimes before parsing. An unsupported loader
            // beside a recognizable one makes the active graph ambiguous.
            if runtime.replace((path, bytes)).is_some() {
                return None;
            }
        }
        tail = rest.trim_start();
    }
    if tail.strip_prefix("</body>")?.trim() != "</html>" {
        return None;
    }
    let (path, bytes) = runtime?;
    Some((entry?, path, bytes))
}
