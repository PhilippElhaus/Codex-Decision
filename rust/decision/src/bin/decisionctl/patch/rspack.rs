//! Bound discovery to numbered JavaScript chunks selected by the active entry.
use super::*;
use std::collections::BTreeMap;

const PREFIX: &str = r#"<script type="module" src="./assets/"#;
const SUFFIX: &str = r#""></script>"#;
const ASYNC: &str = "webview/assets/async";

fn numeric(id: &str) -> bool {
    (1..=8).contains(&id.len()) && id.bytes().all(|c| c.is_ascii_digit())
}

fn digest(s: &str) -> bool {
    s.len() == 10 && s.bytes().all(|c| c.is_ascii_hexdigit())
}

pub(super) fn scripts(index: &str) -> Option<(String, String)> {
    if index.len() > 512 * 1024
        || index.contains("decision-")
        || index.matches("id=\"root\"").count() != 1
        || index.matches("<!-- PROD_CSP_TAG_HERE -->").count() != 1
    {
        return None;
    }
    let (head, mut tail) = index.split_at(index.find("<script")?);
    if head.contains("</body>") {
        return None;
    }
    let mut names = Vec::new();
    while tail.starts_with(PREFIX) {
        let (file, rest) = tail.strip_prefix(PREFIX)?.split_once(SUFFIX)?;
        let (id, hash) = file.strip_suffix(".js")?.split_once('.')?;
        if !numeric(id) || !digest(hash) || names.contains(&id) || names.len() >= 64 {
            return None;
        }
        names.push(id);
        tail = rest.trim_start();
        if tail.starts_with("</body>") {
            if names.len() < 2 || tail.strip_prefix("</body>")?.trim() != "</html>" {
                return None;
            }
            let (entry, _) = index[head.len()..].split_once(SUFFIX)?;
            return Some((format!("{entry}{SUFFIX}"), format!("webview/assets/{file}")));
        }
    }
    None
}

pub(super) fn chunks(runtime: &str) -> Option<BTreeMap<&str, &str>> {
    if runtime.len() > 4 * 1024 * 1024
        || !runtime.contains("__rspack_esm_ids")
        || !runtime.contains("__webpack_modules__")
    {
        return None;
    }
    let mut chunks = BTreeMap::new();
    for pair in runtime.split([',', '{']) {
        if let Some((id, rest)) = pair.split_once(":\"") {
            if let Some((hash, _)) = rest.split_once('"') {
                if numeric(id)
                    && digest(hash)
                    && (chunks.len() >= 32_768 || chunks.insert(id, hash).is_some())
                {
                    return None;
                }
            }
        }
    }
    Some(chunks)
}

pub(super) struct Candidate {
    pub(super) path: String,
    pub(super) router: bool,
    pub(super) image: bool,
    id: String,
}

impl Candidate {
    pub(super) fn matches(&self, text: &str) -> bool {
        let body = if text.starts_with("/*! LICENSE: ") {
            let Some((_, body)) = text.split_once("*/") else {
                return false;
            };
            body.trim_start()
        } else {
            text
        };
        body.starts_with(&format!(
            "export const __rspack_esm_ids=[{}];export const __webpack_modules__={{",
            self.id
        ))
    }
}

// Rspack also emits multi-megabyte JSON data modules in this size range.
// Read just their module declaration before charging the full scan budget.
fn data_module(path: &Path, id: &str) -> Option<bool> {
    use std::io::Read;
    locking::reject_links(path).ok()?;
    let file = codex_decision::open_read_nofollow(path).ok()?;
    let info = file.metadata().ok()?;
    if !info.is_file() || codex_decision::is_link(&info) {
        return None;
    }
    let mut prefix = Vec::new();
    file.take(256).read_to_end(&mut prefix).ok()?;
    let header =
        format!("export const __rspack_esm_ids=[{id}];export const __webpack_modules__={{");
    let text = String::from_utf8_lossy(&prefix);
    let Some((module, args)) = text.strip_prefix(&header).and_then(|s| s.split_once('(')) else {
        return Some(false);
    };
    let Some((param, body)) = args.split_once("){") else {
        return Some(false);
    };
    Some(
        !module.is_empty()
            && module
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_$".contains(&c))
            && param.len() == 1
            && body.starts_with(&format!("{param}.exports=JSON.parse('{{")),
    )
}

// Directory metadata narrows the search when the bundler renumbers a chunk.
// Rechecks use only the saved originals. No path is taken from the manifest.
pub(super) fn candidates(
    source: &Path,
    chunks: &BTreeMap<&str, &str>,
    need_image: bool,
) -> Option<Vec<Candidate>> {
    let dir = source.join(ASYNC);
    locking::reject_links(&dir).ok()?;
    let mut budget = 96 * 1024 * 1024u64;
    let mut files = Vec::new();
    for (count, entry) in fs::read_dir(dir).ok()?.enumerate() {
        if count >= 40_000 {
            return None;
        }
        let entry = entry.ok()?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        let Some((id, hash)) = name.strip_suffix(".js").and_then(|n| n.split_once('.')) else {
            continue;
        };
        if chunks.get(id) != Some(&hash) {
            continue;
        }
        let size = entry.metadata().ok()?.len();
        let router = matches!(id, "261412" | "253394") || (90_000..=230_000).contains(&size);
        let image = need_image
            && (matches!(id, "386956" | "381003" | "545142")
                || (4_000_000..=7_000_000).contains(&size));
        if router || image {
            if files.len() >= 768 || !entry.file_type().ok()?.is_file() {
                return None;
            }
            if image
                && !matches!(id, "386956" | "381003" | "545142")
                && data_module(&entry.path(), id)?
            {
                continue;
            }
            budget = budget.checked_sub(size)?;
            files.push(Candidate {
                path: format!("{ASYNC}/{name}"),
                router,
                image,
                id: id.into(),
            });
        }
    }
    Some(files)
}
