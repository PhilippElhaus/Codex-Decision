//! Structural contracts for unlisted builds. Capture positions only from
//! verified originals. Never derive code or filesystem paths from a manifest.
use super::tokens::Tokens;
use std::ops::Range;

pub(super) const LOCATION: &str =
    "useLocation() may be used only in the context of a <Router> component.";
pub(super) const IMAGE_ERROR: &str = "Failed to inline local image";

#[derive(Clone)]
pub(super) struct Host {
    pub(super) before: usize,
    pub(super) body: usize,
    pub(super) view: String,
    pub(super) message: String,
}

fn declaration<'a>(tokens: &mut Tokens<'a>) -> Option<&'a str> {
    matches!(tokens.next()?, "let" | "const" | "var").then_some(())?;
    let name = tokens.ident()?;
    tokens.expect(&["="])?;
    Some(name)
}

fn handler(mut t: Tokens<'_>) -> Option<Host> {
    t.expect(&[".", "workerBusMessageHandler", ".", "registerWebview", "("])?;
    let view = t.ident()?;
    t.expect(&[")", ";"])?;
    let before = t.end;
    let receiver = declaration(&mut t)?;
    t.expect(&[view, ".", "onDidReceiveMessage", "("])?;
    let parens = t.eat("(");
    let message = t.ident()?;
    if parens {
        t.expect(&[")"])?;
    }
    t.expect(&["=>", "{"])?;
    let body = t.end;
    t.expect(&["if", "("])?;
    let tracker = t.ident()?;
    t.expect(&[
        ".",
        "markMessageReceived",
        "(",
        ")",
        ",",
        message,
        ".",
        "type",
        "===",
    ])?;
    t.quoted("chunked-message-ack")?;
    t.expect(&[")", "{"])?;
    let ack = declaration(&mut t)?;
    let parser = t.ident()?;
    t.expect(&[
        ".",
        "safeParse",
        "(",
        message,
        ")",
        ";",
        "if",
        "(",
        "!",
        ack,
        ".",
        "success",
        ")",
        "return",
        ";",
        "this",
        ".",
        "chunkedMessageSender",
        ".",
        "acknowledge",
        "(",
        view,
        ",",
        ack,
        ".",
        "data",
        ".",
        "transferId",
        ",",
        ack,
        ".",
        "data",
        ".",
        "sequence",
        ")",
        ";",
        "return",
    ])?;
    t.eat(";");
    t.expect(&["}", "if", "(", message, ".", "type", "==="])?;
    t.quoted("ready")?;
    t.expect(&[")"])?;
    if view == message
        || [tracker, parser, receiver]
            .iter()
            .any(|name| [message, view].contains(name))
        || [view, message, parser].contains(&ack)
    {
        return None;
    }
    Some(Host {
        before,
        body,
        view: view.into(),
        message: message.into(),
    })
}

pub(super) fn host(text: &str) -> Option<Host> {
    if text.contains("codexDecision") || text.contains("codex-decision") {
        return None;
    }
    let mut t = Tokens::new(text);
    let mut found = None;
    while let Some(token) = t.next() {
        if token == "this" {
            if let Some(target) = handler(t) {
                if found.replace(target).is_some() {
                    return None;
                }
            }
        }
    }
    found
}

fn location(mut t: Tokens<'_>) -> Option<Range<usize>> {
    let in_router = t.ident()?;
    t.expect(&["(", ")", "{", "return", "null", "!="])?;
    let react = t.ident()?;
    t.expect(&[".", "useContext", "("])?;
    let context = t.ident()?;
    t.expect(&[")"])?;
    t.eat(";");
    t.expect(&["}", "function"])?;
    let router = t.ident()?;
    t.expect(&["(", ")", "{", "return"])?;
    let assertion = t.ident()?;
    if [router, assertion].contains(&in_router) || router == assertion {
        return None;
    }
    t.expect(&["(", in_router, "(", ")", ","])?;
    t.quoted(LOCATION)?;
    t.expect(&[")", ",", react])?;
    let start = t.end - react.len();
    t.expect(&[".", "useContext", "(", context, ")", ".", "location"])?;
    let end = t.end;
    t.eat(";");
    t.expect(&["}"])?;
    declaration(&mut t)?;
    t.quoted("You should call navigate() in a React.useEffect(), not when your component is first rendered.")?;
    Some(start..end)
}

pub(super) fn router(text: &str) -> Option<Range<usize>> {
    if text.matches(LOCATION).count() != 1
        || text.contains("codexDecision")
        || text.contains("codex-decision")
    {
        return None;
    }
    let mut t = Tokens::new(text);
    while let Some(token) = t.next() {
        if token == "function" {
            if let Some(target) = location(t) {
                return Some(target);
            }
        }
    }
    None
}

#[derive(Clone)]
pub(super) struct Image {
    pub(super) insert: usize,
    pub(super) variable: String,
}

fn helper(mut t: Tokens<'_>, text: &str) -> Option<Image> {
    // The WSL bridge rewrites this binding before the original try block.
    // An immutable path would fail only when a Decision image was opened.
    matches!(t.next()?, "let" | "var").then_some(())?;
    let path = t.ident()?;
    t.expect(&["="])?;
    let indirect = t.eat("(");
    if indirect {
        t.expect(&["0", ","])?;
    }
    t.ident()?;
    t.expect(&["."])?;
    t.ident()?;
    if indirect {
        t.expect(&[")"])?;
    }
    t.expect(&["("])?;
    t.ident()?;
    t.expect(&[")", ";", "if", "("])?;
    if t.eat("null") {
        t.expect(&["==", path])?;
    } else {
        t.expect(&[path, "==", "null"])?;
    }
    t.expect(&[")", "return", "null", ";", "try"])?;
    let insert = t.end - 3;
    t.expect(&["{"])?;
    declaration(&mut t)?;
    let query = t.eat("await");
    if query {
        t.ident()?;
        t.expect(&[".", "fetchQuery", "("])?;
        t.ident()?;
        t.expect(&["("])?;
    }
    t.expect(&["{", "path", ":", path])?;
    for field in ["hostId", "conversationId", "environmentId"] {
        t.expect(&[",", field, ":"])?;
        t.ident()?;
    }
    t.expect(&["}"])?;
    if query {
        t.expect(&[","])?;
        t.ident()?;
        t.expect(&[")", ")"])?;
    }
    (text[t.end..].find(IMAGE_ERROR)? < 1024).then(|| Image {
        insert,
        variable: path.into(),
    })
}

pub(super) fn image(text: &str) -> Option<Image> {
    if text.matches(IMAGE_ERROR).count() != 1 || text.contains("plugins/codex-decision/") {
        return None;
    }
    let mut t = Tokens::new(text);
    let mut found = None;
    loop {
        let start = t;
        let Some(token) = t.next() else {
            break;
        };
        if matches!(token, "let" | "const" | "var") {
            if let Some(anchor) = helper(start, text) {
                if found.replace(anchor).is_some() {
                    return None;
                }
            }
        }
    }
    found
}
