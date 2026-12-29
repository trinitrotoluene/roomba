//! For tests: an API on this computer. It gives the answers it was told to give, one after the other, and remembers what
//! it was asked.

use std::sync::{Arc, Mutex};

use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Notify;
use url::Url;

use super::{Client, Endpoints};

pub struct FakeApi {
    address: Url,
    asked: Arc<Mutex<Vec<Asked>>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Asked {
    /// Its name, or the query itself if it came without one.
    pub operation: String,
    pub variables: Value,
    /// Whether it came with somebody's access token.
    pub signed: bool,
}

pub enum Respond {
    /// This whole body.
    With(Value),
    /// The same, but only once it is allowed.
    Once(Arc<Notify>, Value),
    /// The connection ends without an answer. So does every one after the last of the answers.
    Nothing,
}

impl FakeApi {
    pub async fn start(answers: impl IntoIterator<Item = Respond>) -> Self {
        let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", server.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let answers: Vec<_> = answers.into_iter().collect();
        let list = asked.clone();
        tokio::spawn(async move {
            let mut answers = answers.into_iter();
            while let Ok((stream, _)) = server.accept().await {
                let mut stream = BufReader::new(stream);
                let question = read(&mut stream).await;
                list.lock().unwrap().push(question);
                let body = match answers.next() {
                    Some(Respond::With(body)) => body,
                    Some(Respond::Once(allowed, body)) => {
                        allowed.notified().await;
                        body
                    }
                    Some(Respond::Nothing) | None => continue,
                };
                write(&mut stream, &body.to_string()).await;
            }
        });
        Self {
            address: Url::parse(&address).unwrap(),
            asked,
        }
    }

    pub fn client(&self) -> Arc<Client> {
        let client = Client::new(Endpoints {
            graphql: self.address.clone(),
            socket: self.address.clone(),
            login: self.address.clone(),
            icon_index: self.address.clone(),
            is_local: true,
        });
        Arc::new(client.unwrap())
    }

    pub fn asked(&self) -> Vec<Asked> {
        self.asked.lock().unwrap().clone()
    }
}

async fn read(stream: &mut BufReader<TcpStream>) -> Asked {
    let mut length = 0;
    let mut signed = false;
    loop {
        let mut line = String::new();
        stream.read_line(&mut line).await.unwrap();
        let line = line.trim_end().to_ascii_lowercase();
        if line.is_empty() {
            break;
        }
        if let Some(value) = line.strip_prefix("content-length:") {
            length = value.trim().parse().unwrap();
        }
        signed |= line.starts_with("authorization:");
    }
    let mut body = vec![0; length];
    stream.read_exact(&mut body).await.unwrap();
    let mut body: Value = serde_json::from_slice(&body).unwrap();
    let operation = body["operationName"].as_str().or(body["query"].as_str());
    Asked {
        operation: operation.unwrap().to_owned(),
        variables: body["variables"].take(),
        signed,
    }
}

async fn write(stream: &mut BufReader<TcpStream>, body: &str) {
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    // Fails when whoever asked is gone.
    let _ = stream.write_all((head + body).as_bytes()).await;
}
