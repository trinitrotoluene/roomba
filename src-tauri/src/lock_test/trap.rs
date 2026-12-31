//! Listens as the program does while a sign-in waits, and tells of every byte that comes. The hostile screens are told the port
//! and the challenge, which the program never gives them.

use std::io::{self, Read as _, Write as _};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::Mutex;
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

use super::{arrived, held};

/// A connection may be made in advance, and never used.
const PATIENCE: Duration = Duration::from_secs(5);
/// Our own knock, and not the page's.
const OURS: &[u8] = b"rumterm-lock-test";

#[derive(Debug, Clone)]
pub struct Trap {
    pub port: u16,
    pub challenge: String,
}

/// The try that runs, whose the bytes are: `screens/port`.
static RUNNING: Mutex<Option<String>> = Mutex::new(None);

pub fn runs(of: Option<String>) {
    *held(&RUNNING) = of;
}

/// Fails if it doesn't hear what comes: then that nothing comes would prove nothing.
pub fn set() -> io::Result<Trap> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let port = listener.local_addr()?.port();
    let (tell, told) = channel();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let tell = tell.clone();
            std::thread::spawn(move || hear(stream, &tell));
        }
    });
    TcpStream::connect((Ipv4Addr::LOCALHOST, port))?.write_all(OURS)?;
    told.recv_timeout(PATIENCE).map_err(io::Error::other)?;
    Ok(Trap {
        port,
        challenge: format!("{:0>64}", *super::RUN),
    })
}

fn hear(mut stream: TcpStream, ours: &Sender<()>) {
    let mut bytes = [0; 256];
    let _ = stream.set_read_timeout(Some(PATIENCE));
    let count = stream.read(&mut bytes).unwrap_or(0);
    let bytes = bytes.get(..count).unwrap_or_default();
    if bytes.starts_with(OURS) {
        let _ = ours.send(());
    } else if !bytes.is_empty() {
        let text = String::from_utf8_lossy(bytes);
        let first = text.lines().next().unwrap_or_default();
        // A late one is still a page's of this run.
        let of = held(&RUNNING).clone();
        arrived(of.as_deref().unwrap_or("screens/port"), first.to_owned());
        // As friendly as can be: a page that hears an answer says so.
        let _ = stream.write_all(
            b"HTTP/1.1 200 OK\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        );
    }
}
