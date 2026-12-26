//! Match tokens in a few reviewed JavaScript shapes. Preserve original offsets
//! while skipping comments and quoted text. Never execute upstream assets.
#[derive(Clone, Copy)]
pub(super) struct Tokens<'a> {
    text: &'a str,
    pub(super) end: usize,
    expression: bool,
}

impl<'a> Tokens<'a> {
    pub(super) fn new(text: &'a str) -> Self {
        Self {
            text,
            end: 0,
            expression: true,
        }
    }

    pub(super) fn next(&mut self) -> Option<&'a str> {
        let bytes = self.text.as_bytes();
        loop {
            let from = self.end;
            let first = *bytes.get(from)?;
            let second = bytes.get(from + 1).copied();
            self.end += 1;
            match (first, second) {
                (b'/', Some(b'/')) => {
                    self.end += self.text[self.end..]
                        .find(['\r', '\n'])
                        .unwrap_or(bytes.len() - self.end);
                    continue;
                }
                (b'/', Some(b'*')) => {
                    self.end += 1;
                    self.end += self.text[self.end..].find("*/")? + 2;
                    continue;
                }
                (b'\'' | b'"' | b'\x60', _) => self.literal(first)?,
                (b'/', _) if self.expression => self.literal(first)?,
                (b'=' | b'!' | b'<' | b'>', Some(b'=')) => {
                    self.end += 1;
                    if matches!(first, b'=' | b'!') && bytes.get(self.end) == Some(&b'=') {
                        self.end += 1;
                    }
                }
                (b'=', Some(b'>')) => self.end += 1,
                (b, _) if b.is_ascii_whitespace() => continue,
                (b, _) if word(b) => {
                    while bytes.get(self.end).is_some_and(|&b| word(b)) {
                        self.end += 1;
                    }
                }
                _ => {}
            }
            let token = self.text.get(from..self.end)?;
            self.expression = matches!(
                token,
                "(" | "["
                    | "{"
                    | ","
                    | ";"
                    | ":"
                    | "!"
                    | "?"
                    | "="
                    | "=>"
                    | "return"
                    | "throw"
                    | "case"
                    | "&"
                    | "|"
                    | "=="
                    | "==="
                    | "!="
                    | "!=="
            );
            return Some(token);
        }
    }

    fn literal(&mut self, quote: u8) -> Option<()> {
        let mut class = false;
        while let Some(&next) = self.text.as_bytes().get(self.end) {
            self.end += 1;
            match next {
                b'\\' => self.end += 1,
                b'[' if quote == b'/' => class = true,
                b']' if quote == b'/' => class = false,
                _ if next == quote && !class => return Some(()),
                b'\n' | b'\r' if quote != b'\x60' => return None,
                _ => (),
            }
        }
        None
    }

    pub(super) fn eat(&mut self, expected: &str) -> bool {
        let mut copy = *self;
        if copy.next() == Some(expected) {
            *self = copy;
            return true;
        }
        false
    }

    // A malformed final literal or comment must not truncate a runtime into
    // a seemingly valid loader. Allow only trivia after the last token.
    pub(super) fn finished(&self) -> bool {
        let mut tail = &self.text[self.end..];
        loop {
            tail = tail.trim_start();
            if let Some(comment) = tail.strip_prefix("//") {
                tail = &comment[comment.find(['\r', '\n']).unwrap_or(comment.len())..];
            } else if let Some(comment) = tail.strip_prefix("/*") {
                let Some((_, rest)) = comment.split_once("*/") else {
                    return false;
                };
                tail = rest;
            } else {
                return tail.is_empty();
            }
        }
    }

    pub(super) fn expect(&mut self, sequence: &[&str]) -> Option<()> {
        sequence
            .iter()
            .all(|value| self.next() == Some(*value))
            .then_some(())
    }

    pub(super) fn ident(&mut self) -> Option<&'a str> {
        let token = self.next()?;
        (token.len() <= 128
            && !token.as_bytes()[0].is_ascii_digit()
            && token
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'$')))
        .then_some(token)
    }

    pub(super) fn quoted(&mut self, value: &str) -> Option<()> {
        let token = self.next()?;
        (matches!(token.as_bytes()[0], b'"' | b'\'' | b'\x60')
            && token.get(1..token.len() - 1)? == value)
            .then_some(())
    }
}

fn word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$' | 128..=255)
}
