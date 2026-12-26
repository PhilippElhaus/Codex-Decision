//! Recognize a single Rspack resolver actually used by the ESM chunk loader.
//! Never evaluate a runtime or treat an arbitrary numeric object as its map.
use super::{entry, id, unquote, BTreeMap, Tokens};
use std::collections::BTreeSet;

fn ident(token: &str) -> bool {
    Tokens::new(token).ident() == Some(token)
}

fn unique(mut matches: impl Iterator<Item = usize>) -> Option<usize> {
    let first = matches.next()?;
    matches.next().is_none().then_some(first)
}

// A resolver in an already closed branch or function cannot supply the
// selected import. Leave other scoping arrangements for a reviewed adapter.
fn scope(tokens: &[&str]) -> Option<usize> {
    let mut stack = Vec::new();
    for token in tokens {
        match *token {
            "{" => stack.push("}"),
            "[" => stack.push("]"),
            "(" => stack.push(")"),
            "}" | "]" | ")" if stack.pop() != Some(*token) => return None,
            _ => (),
        }
    }
    Some(stack.len())
}

fn parameter<'a>(tokens: &[&'a str]) -> Option<(&'a str, usize, bool)> {
    let (param, n, function) = match tokens {
        ["function", "(", param, ")", "{", ..] => (*param, 5, true),
        ["(", param, ")", "=>", ..] => (*param, 4, false),
        [param, "=>", ..] => (*param, 2, false),
        _ => return None,
    };
    ident(param).then_some((param, n, function))
}

// Both fields must be read from the imported chunk in its fulfillment
// handler. Identifiers in strings, comments and other functions do not count.
fn consumes(tokens: &[&str], handler: &str, import: usize) -> Option<()> {
    let at = unique((0..tokens.len()).filter(|&i| {
        matches!(&tokens[i..], ["function", name, "(", ..] if *name == handler)
            || matches!(&tokens[i..], [name, "=", ..] if *name == handler)
    }))?;
    if at > import
        || (at > 0
            && !matches!(
                tokens[at - 1],
                ";" | "," | "{" | "}" | "const" | "let" | "var"
            ))
    {
        return None;
    }
    scope(&tokens[at..import])?;
    let (arg, mut start) = match &tokens[at..] {
        ["function", _, "(", arg, ")", "{", ..] if ident(arg) => (*arg, at + 6),
        [_, "=", rest @ ..] => {
            let (arg, n, function) = parameter(rest)?;
            let body = at + 2 + n;
            if !function && tokens.get(body)? != &"{" {
                return None;
            }
            (arg, body + usize::from(!function))
        }
        _ => return None,
    };
    let (mut ids, mut modules) = (false, false);
    while let Some(&next) = tokens.get(start) {
        match next {
            "}" => break,
            "{" if matches!(tokens[start - 1], "const" | "let" | "var") => {
                let end = start + tokens[start..].iter().position(|t| *t == "}")?;
                if tokens.get(end + 1..end + 3)? == ["=", arg] {
                    for field in tokens[start + 1..end].split(|token| *token == ",") {
                        match field {
                            ["__rspack_esm_ids", ":", name] if ident(name) => ids = true,
                            ["__webpack_modules__", ":", name] if ident(name) => modules = true,
                            _ => (),
                        }
                    }
                }
                start = end;
            }
            "{" | "function" | "=>" | "return" => break,
            value if value == arg && tokens[start - 1] != "." => {
                match tokens.get(start + 1..start + 3)? {
                    ["=", _] => return None,
                    [".", "__rspack_esm_ids"] => ids = true,
                    [".", "__webpack_modules__"] => modules = true,
                    _ => (),
                }
            }
            _ => (),
        }
        start += 1;
    }
    (ids && modules).then_some(())
}

fn table<'a>(tokens: &[&'a str], start: usize) -> Option<(BTreeMap<&'a str, &'a str>, usize)> {
    let mut at = start;
    let mut result = BTreeMap::new();
    if tokens.get(at)? != &"{" {
        return None;
    }
    at += 1;
    loop {
        let [key, ":", value, ..] = &tokens[at..] else {
            return None;
        };
        let key = id(key)?;
        let value = unquote(value)?;
        if (key.len() > 1 && key.starts_with('0'))
            || result.len() >= 32_768
            || result.insert(key, value).is_some()
        {
            return None;
        }
        at += 3;
        if tokens.get(at)? == &"," {
            at += 1;
        } else if tokens.get(at)? != &"}" {
            return None;
        }
        if tokens.get(at)? == &"}" {
            return Some((result, at + 1));
        }
    }
}

fn resolve(
    tokens: &[&str],
    resolver: usize,
    import_prefix: &str,
) -> Option<BTreeMap<String, String>> {
    let (arg, n, function) = parameter(&tokens[resolver..])?;
    let mut at = resolver + n;
    let block = function || tokens.get(at)? == &"{";
    if block {
        at += usize::from(!function);
        if tokens.get(at)? != &"return" {
            return None;
        }
        at += 1;
    }
    let mut prefix = import_prefix.to_owned();
    if let [literal, "+", ..] = &tokens[at..] {
        if let Some(value) = unquote(literal) {
            prefix.push_str(value);
            at += 2;
        }
    }
    let mut separator = None;
    if let [name, "+", sep, "+", ..] = &tokens[at..] {
        if *name != arg {
            return None;
        }
        separator = Some(match unquote(sep)? {
            "." => ".",
            "-" => "-",
            _ => return None,
        });
        at += 4;
    }
    let parens = tokens.get(at)? == &"(";
    at += usize::from(parens);
    let (entries, end) = if tokens.get(at)? == &"{" {
        table(tokens, at)?
    } else {
        // Named maps must be a preceding, unaliased constant. Reject shadowed
        // names, later mutation and a second use of the same table.
        let name = *tokens.get(at)?;
        if !ident(name) || name == arg || tokens.iter().filter(|v| **v == name).count() != 2 {
            return None;
        }
        let decl = tokens[..resolver]
            .windows(3)
            .position(|w| w == ["const", name, "="])?;
        let (entries, end) = table(tokens, decl + 3)?;
        if tokens.get(end)? != &";" || scope(tokens.get(end..resolver)?).is_none() {
            return None;
        }
        (entries, at + 1)
    };
    at = end;
    if parens {
        if tokens.get(at)? != &")" {
            return None;
        }
        at += 1;
    }
    if tokens.get(at..at + 3)? != ["[", arg, "]"] {
        return None;
    }
    at += 3;
    let suffix = if separator.is_some() {
        let ["+", ext, ..] = &tokens[at..] else {
            return None;
        };
        at += 2;
        match unquote(ext)? {
            ".js" => ".js",
            ".mjs" => ".mjs",
            _ => return None,
        }
    } else {
        ""
    };
    if block {
        at += usize::from(tokens.get(at)? == &";");
        if tokens.get(at)? != &"}" {
            return None;
        }
        at += 1;
    }
    if !matches!(tokens.get(at), None | Some(&(";" | "," | "}"))) {
        return None;
    }
    let mut files = BTreeMap::new();
    let mut names = BTreeSet::new();
    for (key, value) in entries {
        let full = if let Some(sep) = separator {
            if !(6..=64).contains(&value.len())
                || !value
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
            {
                return None;
            }
            format!("{prefix}{key}{sep}{value}{suffix}")
        } else {
            format!("{prefix}{value}")
        };
        let name = full.strip_prefix("./async/")?;
        if !entry::filename(name) || !names.insert(name.to_ascii_lowercase()) {
            return None;
        }
        files.insert(name.to_owned(), key.to_owned());
    }
    Some(files)
}

// Rspack passes the chunk ID first, optionally followed by the promise
// queue. A same-named parameter can shadow the resolver or the consumer.
// Only accept a direct import or an open block in that loader function.
fn request(tokens: &[&str], loader: &str, chunk: &str, handler: &str) -> Option<()> {
    let function = tokens
        .iter()
        .rposition(|t| matches!(*t, "function" | "=>"))?;
    let start = tokens[..function].iter().rposition(|t| *t == "=")? + 1;
    let (first, queue, body) = match &tokens[start..] {
        [arg, "=>", body @ ..]
        | ["(", arg, ")", "=>", body @ ..]
        | ["function", "(", arg, ")", body @ ..] => (*arg, None, body),
        ["(", arg, ",", next, ")", "=>", body @ ..]
        | ["function", "(", arg, ",", next, ")", body @ ..] => (*arg, Some(*next), body),
        _ => return None,
    };
    let body = match body {
        [] if tokens[start] != "function" => body,
        ["{", inner @ ..] => inner,
        _ => return None,
    };
    // Exclude the opening brace so a closed loader followed by an
    // unrelated open block cannot pass as the body of this request.
    scope(body)?;
    if first != chunk
        || [loader, handler].contains(&chunk)
        || loader == handler
        || queue.is_some_and(|q| !ident(q) || [chunk, loader, handler].contains(&q))
        || body.iter().any(|t| matches!(*t, "function" | "=>"))
        || body.windows(2).any(|w| {
            [chunk, handler, loader].contains(&w[0]) && w[1] == "="
                || matches!(w[0], "const" | "let" | "var")
                    && [chunk, handler, loader].contains(&w[1])
        })
    {
        return None;
    }
    Some(())
}

pub(in super::super) fn chunks(runtime: &str) -> Option<BTreeMap<String, String>> {
    if runtime.len() > 4 * 1024 * 1024 {
        return None;
    }
    let mut tokens = Vec::new();
    let mut stream = Tokens::new(runtime);
    while !stream.finished() {
        if tokens.len() >= 512 * 1024 {
            return None;
        }
        tokens.push(stream.next()?);
    }
    if scope(&tokens)? != 0 {
        return None;
    }
    let imports = unique((0..tokens.len()).filter(|&i| tokens[i..].starts_with(&["import", "("])))?;
    let (prefix, call) = match &tokens[imports + 2..] {
        [literal, "+", rest @ ..] => (unquote(literal)?, rest),
        rest => ("", rest),
    };
    let [loader, ".", "u", "(", chunk, ")", ")", ".", "then", "(", handler, ")" | ",", ..] = call
    else {
        return None;
    };
    if !ident(loader) || !ident(chunk) || !ident(handler) || loader == chunk {
        return None;
    }
    consumes(&tokens, handler, imports)?;
    let assignment =
        unique((0..tokens.len()).filter(|&i| tokens[i..].starts_with(&[".", "u", "="])))?;
    let owner = assignment.checked_sub(1)?;
    if tokens[owner] != *loader
        || assignment >= imports
        || (owner > 0 && !matches!(tokens[owner - 1], ";" | "," | "{"))
        || scope(&tokens[owner..imports]).is_none()
        || tokens[assignment..imports]
            .windows(2)
            .any(|w| w[0] == *loader && matches!(w[1], "=" | "=>" | "["))
        || tokens
            .windows(4)
            .any(|w| w[0] == *loader && w[1] == "[" && unquote(w[2]) == Some("u") && w[3] == "]")
    {
        return None;
    }
    request(tokens.get(assignment + 3..imports)?, loader, chunk, handler)?;
    resolve(&tokens, assignment + 3, prefix)
}
