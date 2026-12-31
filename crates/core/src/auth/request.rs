//! Reads the one request that ends a sign-in. Anything can send bytes to an open port, a web page too, so this knows one
//! form of request and refuses all else. It is no web server.

use super::Secret;
use super::keys::Challenge;

/// Cookies count too: those that other programs set for `127.0.0.1` come to every port.
pub const LARGEST: usize = 64 * 1024;
/// 32 bytes as base64 text for addresses.
const CODE_LENGTH: usize = 43;
const FIELD: &str = "code=";
const FORM: &str = "application/x-www-form-urlencoded";
const HEAD_END: &[u8] = b"\r\n\r\n";

/// What the request must say.
#[derive(Clone)]
pub struct Expected {
    pub challenge: Challenge,
    pub port: u16,
    /// Of the page that brings the code. A browser says whose page it is, and no page can have it say another. So another
    /// site that knows the port and the challenge still can't sign the program in, as somebody else.
    pub origin: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Reading {
    /// Right so far.
    More,
    Code(Secret),
    /// The reason is for the log alone.
    Refused(&'static str),
}

/// `bytes` is all that came so far.
pub fn read(bytes: &[u8], expected: &Expected) -> Reading {
    match parse(bytes, expected) {
        Ok(Some(code)) => Reading::Code(code),
        Ok(None) => Reading::More,
        Err(reason) => Reading::Refused(reason),
    }
}

fn parse(bytes: &[u8], expected: &Expected) -> Result<Option<Secret>, &'static str> {
    if bytes.len() > LARGEST {
        return Err("too large");
    }
    let end = bytes
        .windows(HEAD_END.len())
        .position(|four| four == HEAD_END);
    let Some((head, rest)) = end.and_then(|end| bytes.split_at_checked(end)) else {
        return Ok(None);
    };
    let body = rest.strip_prefix(HEAD_END).unwrap_or_default();

    // Another program's cookie may hold bytes that are no text. What they become equals nothing that is asked for below.
    let head = String::from_utf8_lossy(head);
    let mut lines = head.split("\r\n");
    let first = lines.next().unwrap_or_default();
    let headers = headers(lines)?;

    if headers.host != Some(format!("127.0.0.1:{}", expected.port).as_str()) {
        return Err("another host");
    }
    if first != format!("POST /{} HTTP/1.1", expected.challenge.as_str()) {
        return Err("another method or path");
    }
    if headers.origin != Some(expected.origin.as_str()) {
        return Err("another origin");
    }
    let length = FIELD.len() + CODE_LENGTH;
    if headers.length != Some(length.to_string().as_str()) {
        return Err("another length");
    }
    if headers.kind != Some(FORM) {
        return Err("not a form");
    }
    if body.len() < length {
        return Ok(None);
    }
    let code = str::from_utf8(body)
        .unwrap_or_default()
        .strip_prefix(FIELD)
        .filter(|code| code.len() == CODE_LENGTH && code.bytes().all(is_plain))
        .ok_or("not a code")?;
    Ok(Some(Secret::new(code.to_owned())))
}

/// The letters of a code, and of a header's name.
fn is_plain(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')
}

/// Those that matter. The rest must only be well formed.
#[derive(Default)]
struct Headers<'a> {
    host: Option<&'a str>,
    origin: Option<&'a str>,
    length: Option<&'a str>,
    kind: Option<&'a str>,
}

fn headers<'a>(lines: impl Iterator<Item = &'a str>) -> Result<Headers<'a>, &'static str> {
    let mut headers = Headers::default();
    for line in lines {
        let (name, value) = line.split_once(':').ok_or("not a header")?;
        // A lone line break, or a value that goes on in the next line, is read differently by different programs.
        if name.is_empty() || !name.bytes().all(is_plain) || value.contains(char::is_control) {
            return Err("not a header");
        }
        let place = match name.to_ascii_lowercase().as_str() {
            "host" => &mut headers.host,
            "origin" => &mut headers.origin,
            "content-length" => &mut headers.length,
            "content-type" => &mut headers.kind,
            "transfer-encoding" => return Err("a body in pieces"),
            _ => continue,
        };
        if place.replace(value.trim_matches(' ')).is_some() {
            return Err("a header twice");
        }
    }
    Ok(headers)
}

#[cfg(test)]
#[path = "request_tests.rs"]
mod tests;
