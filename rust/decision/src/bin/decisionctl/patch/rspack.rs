//! Follow the selected Rspack runtime's chunk IDs. File sizes do not identify
//! JavaScript components. They only limit the amount we will inspect.
use super::{entry, tokens::Tokens, *};

const ASYNC: &str = "webview/assets/async";

fn id(value: &str) -> Option<&str> {
    let value = unquote(value).unwrap_or(value);
    ((1..=10).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_digit())).then_some(value)
}

fn unquote(token: &str) -> Option<&str> {
    matches!(*token.as_bytes().first()?, b'"' | b'\'').then_some(())?;
    token.get(1..token.len() - 1)
}

#[path = "loader.rs"]
mod loader;
pub(super) use loader::chunks;

pub(super) struct Candidate {
    pub(super) path: String,
    id: String,
}

fn header<'a>(text: &'a str, expected: &str) -> Option<Tokens<'a>> {
    let mut t = Tokens::new(text);
    t.expect(&["export", "const", "__rspack_esm_ids", "=", "["])?;
    if id(t.next()?)? != expected {
        return None;
    }
    t.expect(&["]", ";", "export", "const", "__webpack_modules__", "=", "{"])?;
    Some(t)
}

impl Candidate {
    pub(super) fn matches(&self, text: &str) -> bool {
        header(text, &self.id).is_some()
    }

    pub(super) fn data_only(&self, text: &str) -> bool {
        text.len() > 1024 * 1024 && data_module(text, &self.id)
    }
}

// A JSON prefix cannot exclude a second module. Check the entire export,
// including the closing braces, before exempting a large data-only chunk.
fn data_module(text: &str, expected: &str) -> bool {
    fn parse(text: &str, expected: &str) -> Option<()> {
        let mut t = header(text, expected)?;
        t.ident()?;
        t.expect(&["("])?;
        let param = t.ident()?;
        t.expect(&[
            ")", "{", param, ".", "exports", "=", "JSON", ".", "parse", "(",
        ])?;
        let data = unquote(t.next()?)?;
        if !data.starts_with('{') || !data.ends_with('}') {
            return None;
        }
        t.expect(&[")"])?;
        t.eat(";");
        t.expect(&["}"])?;
        t.eat(",");
        t.expect(&["}"])?;
        t.eat(";");
        t.finished().then_some(())
    }
    parse(text, expected).is_some()
}

pub(super) fn candidates(
    source: &Path,
    chunks: &BTreeMap<String, String>,
) -> Option<Vec<Candidate>> {
    let dir = source.join(ASYNC);
    locking::reject_links(&dir).ok()?;
    let mut files = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for (count, entry) in fs::read_dir(dir).ok()?.enumerate() {
        if count >= 40_000 {
            return None;
        }
        let entry = entry.ok()?;
        let name = entry.file_name();
        let Some(name) = name.to_str().filter(|n| entry::filename(n)) else {
            continue;
        };
        let Some(key) = chunks.get(name) else {
            continue;
        };
        if !seen.insert(key) || !entry.file_type().ok()?.is_file() {
            return None;
        }
        let path = format!("{ASYNC}/{name}");
        files.push(Candidate {
            path,
            id: key.clone(),
        });
    }
    // A missing active module may be the real router. Never substitute a
    // stale filename with a similar prefix, separator, extension or hash.
    (seen.len() == chunks.len()).then_some(files)
}
