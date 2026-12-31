//! With real connections on this computer.

use std::net::SocketAddr;

use super::*;
use crate::auth::keys::new_secret;

const SITE: &str = "https://rumbagh.app";
const CODE: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJ-_01234";

async fn start() -> (Listener, u16, String) {
    let challenge = Challenge::of(&new_secret().unwrap());
    let site = Url::parse(SITE).unwrap();
    let listener = Listener::start(challenge.clone(), &site).await.unwrap();
    let port = listener.expected.port;
    let request = format!(
        "POST /{} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: {SITE}\r\nContent-Length: 48\r\n\
         Content-Type: application/x-www-form-urlencoded\r\n\r\ncode={CODE}",
        challenge.as_str()
    );
    (listener, port, request)
}

async fn connect(port: u16) -> TcpStream {
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    TcpStream::connect(address).await.unwrap()
}

/// Sends it, and returns the whole answer.
async fn ask(port: u16, request: String) -> String {
    let mut browser = connect(port).await;
    browser.write_all(request.as_bytes()).await.unwrap();
    let mut answer = String::new();
    let _ = browser.read_to_string(&mut answer).await;
    answer
}

#[tokio::test]
async fn a_foreign_request_doesnt_end_the_wait_and_the_code_closes_the_port() {
    for (signed_in, end) in [(true, "approved"), (false, "failed")] {
        let (listener, port, request) = start().await;
        let browser = tokio::spawn(async move {
            let foreign = request.replace(SITE, "https://attacker.example");
            let foreign = ask(port, foreign).await;
            (foreign, ask(port, request).await)
        });
        let approval = listener.approval().await.unwrap();
        assert_eq!(approval.code.expose(), CODE);
        // The program hasn't answered yet, and hears nobody else.
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        assert!(TcpStream::connect(address).await.is_err());
        approval.end(signed_in).await;

        let (foreign, ended) = browser.await.unwrap();
        assert_eq!(foreign, REFUSED);
        let start = format!(
            "HTTP/1.1 303 See Other\r\nLocation: https://rumbagh.app/overlay/sign-in/{end}\r\n"
        );
        assert!(ended.starts_with(&start), "{ended}");
    }
}

/// A page can open connections and say nothing on them, more than the limit both before and after the browser's own.
#[tokio::test]
async fn silent_connections_dont_keep_the_browser_out() {
    let (listener, port, request) = start().await;
    let mut silent = Vec::new();
    for _ in 0..=CONNECTIONS {
        silent.push(connect(port).await);
    }
    let mut browser = connect(port).await;
    browser.write_all(request.as_bytes()).await.unwrap();
    for _ in 0..=CONNECTIONS {
        silent.push(connect(port).await);
    }

    let approval = timeout(PATIENCE / 2, listener.approval()).await;
    assert_eq!(approval.unwrap().unwrap().code.expose(), CODE);
}

/// One byte at a time gives no more time than none.
#[tokio::test]
async fn a_slow_sender_is_cut_off() {
    let (listener, port, request) = start().await;
    let mut slow = connect(port).await;
    let waiting = tokio::spawn(listener.approval());

    let started = Instant::now();
    let mut bytes = request.bytes().cycle();
    while slow.write_u8(bytes.next().unwrap()).await.is_ok() {
        assert!(started.elapsed() < 2 * PATIENCE, "still heard");
        sleep(PATIENCE / 20).await;
    }
    assert!(started.elapsed() >= PATIENCE);
    waiting.abort();
}

#[tokio::test(start_paused = true)]
async fn the_wait_ends_by_itself() {
    let (listener, ..) = start().await;
    let started = Instant::now();
    assert!(listener.approval().await.is_none());
    assert_eq!(started.elapsed().as_secs(), WAIT.as_secs());
}
