use super::*;

const PORT: u16 = 50123;
const SITE: &str = "https://rumbagh.app";
const CODE: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJ-_01234";

fn expected() -> Expected {
    Expected {
        challenge: Challenge::of(&Secret::new("secret".to_owned())),
        port: PORT,
        origin: SITE.to_owned(),
    }
}

/// As Chromium sends it, with a cookie of another program that is no text.
fn form() -> Vec<u8> {
    let path = expected().challenge;
    let mut request = format!(
        "POST /{} HTTP/1.1\r\nHost: 127.0.0.1:{PORT}\r\nConnection: keep-alive\r\n\
         Content-Length: 48\r\nCache-Control: max-age=0\r\nOrigin: {SITE}\r\n\
         Content-Type: application/x-www-form-urlencoded\r\nUpgrade-Insecure-Requests: 1\r\nCookie: other=",
        path.as_str()
    )
    .into_bytes();
    request.push(0xE9);
    request.extend(format!("\r\n\r\ncode={CODE}").bytes());
    request
}

/// `request` with every `from` as `to`.
fn with(request: &[u8], from: &str, to: &str) -> Vec<u8> {
    let (from, to) = (from.as_bytes(), to.as_bytes());
    let mut changed = Vec::new();
    let mut rest = request;
    while let Some((first, after)) = rest.split_first() {
        if let Some(after) = rest.strip_prefix(from) {
            changed.extend(to);
            rest = after;
        } else {
            changed.push(*first);
            rest = after;
        }
    }
    assert_ne!(changed, request, "{from:?} isn't there");
    changed
}

/// Packets split anywhere: a browser may send head and body apart.
#[test]
fn a_right_request_gives_its_code_when_its_last_byte_is_there_and_not_before() {
    let request = form();
    for end in 0..request.len() {
        assert_eq!(read(&request[..end], &expected()), Reading::More, "{end}");
    }
    let code = Reading::Code(Secret::new(CODE.to_owned()));
    assert_eq!(read(&request, &expected()), code);
}

#[test]
fn a_hostile_form_is_refused_for_what_is_wrong_with_it() {
    let form = form();
    let path = expected().challenge.as_str().to_owned();
    let origin = "Origin: https://rumbagh.app";
    let twice = format!("code={CODE}POST /{path} HTTP/1.1\r\n\r\n");
    let huge = format!("Cookie: {}", "x".repeat(LARGEST));
    for (from, to, reason) in [
        // A name that an attacker's DNS server leads here.
        ("Host: 127.0.0.1", "Host: attacker.example", "another host"),
        ("Host: 127.0.0.1", "Host: localhost", "another host"),
        (":50123", ":50124", "another host"),
        (":50123", "", "another host"),
        ("Host:", "Hostess:", "another host"),
        (
            "Cookie: ",
            "host: 127.0.0.1:50123\r\nCookie: ",
            "a header twice",
        ),
        // Another sign-in's challenge, a guess, and other ways to write the same path.
        (path.as_str(), &"0".repeat(64), "another method or path"),
        (
            path.as_str(),
            &path.to_ascii_uppercase(),
            "another method or path",
        ),
        (path.as_str(), "", "another method or path"),
        ("POST /", "POST //", "another method or path"),
        (
            "POST /",
            "POST http://127.0.0.1:50123/",
            "another method or path",
        ),
        (" HTTP/1.1", "?code=x HTTP/1.1", "another method or path"),
        (" HTTP/1.1", "\u{e9} HTTP/1.1", "another method or path"),
        ("HTTP/1.1", "HTTP/1.0", "another method or path"),
        ("POST ", "GET ", "another method or path"),
        ("POST ", "OPTIONS ", "another method or path"),
        ("POST ", "post ", "another method or path"),
        ("POST ", "\r\nPOST ", "not a header"),
        // Another site that knows the port and the challenge brings a code of the attacker's own account.
        (origin, "Origin: https://attacker.example", "another origin"),
        (origin, "Origin: null", "another origin"),
        (origin, "Origin:", "another origin"),
        (origin, "Origin: http://rumbagh.app", "another origin"),
        (origin, "Origin: https://rumbagh.app/", "another origin"),
        (origin, "Origin: https://rumbagh.app:443", "another origin"),
        (origin, "Origin: https://rumbagh.app.", "another origin"),
        (origin, "Origin: https://RUMBAGH.app", "another origin"),
        (origin, "Origin: https://cdn.rumbagh.app", "another origin"),
        (
            origin,
            "Origin: https://rumbagh.app https://attacker.example",
            "another origin",
        ),
        (
            origin,
            "Referer: https://rumbagh.app/overlay/sign-in",
            "another origin",
        ),
        (
            "Cookie: ",
            "origin: https://rumbagh.app\r\nCookie: ",
            "a header twice",
        ),
        // Two readers could disagree on where the request ends.
        (
            "Cookie: ",
            "Content-Length: 48\r\nCookie: ",
            "a header twice",
        ),
        (
            "Cookie: ",
            "Transfer-Encoding: chunked\r\nCookie: ",
            "a body in pieces",
        ),
        ("Length: 48", "Length: +48", "another length"),
        ("Length: 48", "Length: 048", "another length"),
        ("Length: 48", "Length: 47", "another length"),
        ("Content-Length: 48\r\n", "", "another length"),
        ("Cookie: ", "Cookie : ", "not a header"),
        ("Cookie: ", " folded: ", "not a header"),
        ("Cookie: ", "Cookie: a\nHost: b", "not a header"),
        ("Cookie: ", "Cookie: a\rHost: b", "not a header"),
        ("Cookie: ", "Cookie: \0", "not a header"),
        // What a page can send elsewhere with no question asked of us.
        (
            "application/x-www-form-urlencoded",
            "text/plain",
            "not a form",
        ),
        (CODE, &CODE.replace('_', "%"), "not a code"),
        (
            CODE,
            &CODE.replace("__", "").replace("zA", "\u{e9}"),
            "not a code",
        ),
        (CODE, &CODE.replace("zA", "\r\n"), "not a code"),
        ("code=", "Code=", "not a code"),
        // A second request behind the first.
        (&format!("code={CODE}"), &twice, "not a code"),
        ("Cookie: ", &huge, "too large"),
    ] {
        let request = with(&form, from, to);
        let reading = read(&request, &expected());
        assert_eq!(reading, Reading::Refused(reason), "{from:?} as {to:?}");
    }
}

/// It is refused before its end, or it would fill the memory.
#[test]
fn a_request_without_an_end_is_refused_at_the_limit() {
    let endless = vec![b'x'; LARGEST + 1];
    assert_eq!(read(&endless[..LARGEST], &expected()), Reading::More);
    let reading = read(&endless, &expected());
    assert_eq!(reading, Reading::Refused("too large"));
}
