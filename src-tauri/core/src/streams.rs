use crate::{Kernel, LogLevel, Result};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    io::{BufRead, BufReader, Read},
    net::TcpStream,
    sync::{Arc, Mutex, Weak},
    thread,
    time::{Duration, Instant},
};
use tungstenite::client::IntoClientRequest;

type Latest = Option<(Instant, Value)>;
#[derive(Default)]
struct Frames {
    logs: VecDeque<Value>,
    traffic: Latest,
    memory: Latest,
    connections: Latest,
}

#[derive(Default)]
pub(crate) struct Streams(Arc<Mutex<Frames>>);

impl Streams {
    pub fn start(controller: &str, secret: &str, ws: bool, level: LogLevel) -> Self {
        let streams = Self::default();
        let level = match level {
            LogLevel::Debug => "debug",
            LogLevel::Info => "info",
            LogLevel::Warning => "warning",
            LogLevel::Error => "error",
            LogLevel::Silent => "silent",
        };
        for path in ["/traffic", "/memory", "/connections?interval=1000", "/logs"] {
            if (!ws && path.starts_with("/connections")) || (path == "/logs" && level == "silent") {
                continue;
            }
            let endpoint = if path == "/logs" {
                format!("/logs?level={level}&format=structured")
            } else {
                path.to_owned()
            };
            let dest = Arc::downgrade(&streams.0);
            let controller = controller.to_owned();
            let auth = format!("Bearer {secret}");
            thread::spawn(move || {
                while dest.strong_count() != 0 {
                    let receive = |bytes: &[u8]| receive(&dest, path, bytes);
                    if ws {
                        let _ = websocket(&controller, &endpoint, &auth, receive);
                    } else {
                        let _ = http(&controller, &endpoint, &auth, receive);
                    }
                    thread::sleep(Duration::from_secs(1));
                }
            });
        }
        streams
    }

    pub fn poll(&self, kernel: &Kernel) -> Result<Value> {
        let (traffic, memory, connections, logs) = {
            let mut f = self
                .0
                .lock()
                .map_err(|_| "Unable to read monitoring data")?;
            let recent = |v: &mut Latest| {
                v.take()
                    .filter(|(stamp, _)| stamp.elapsed() < Duration::from_secs(3))
                    .map(|(_, v)| v)
            };
            (
                recent(&mut f.traffic),
                recent(&mut f.memory),
                recent(&mut f.connections),
                f.logs.drain(..).collect::<Vec<_>>(),
            )
        };
        // A plain snapshot also covers the first tick and stream reconnection.
        let websocket = connections.is_some();
        let data = match connections {
            Some(v) => v,
            None => kernel.get("/connections")?,
        };
        Ok(
            json!({"fromWebSocket":websocket,"traffic":data,"rates":traffic,"memory":memory,"logs":logs}),
        )
    }
}

fn receive(dest: &Weak<Mutex<Frames>>, path: &str, bytes: &[u8]) -> Option<()> {
    let dest = dest.upgrade()?;
    let value: Value = serde_json::from_slice(bytes).ok()?;
    let mut frames = dest.lock().ok()?;
    if path == "/logs" {
        let msg = value["message"].as_str()?;
        if !msg.contains("://") && !msg.to_ascii_lowercase().contains("provider") {
            if frames.logs.len() >= 500 {
                frames.logs.pop_front();
            }
            frames.logs.push_back(json!({"time":value["time"],"level":value["level"],"message":msg.chars().take(2048).collect::<String>()}));
        }
    } else {
        let slot = match path {
            "/traffic" => &mut frames.traffic,
            "/memory" => &mut frames.memory,
            _ => &mut frames.connections,
        };
        *slot = Some((Instant::now(), value));
    }
    Some(())
}

fn websocket(
    controller: &str,
    path: &str,
    auth: &str,
    receive: impl Fn(&[u8]) -> Option<()>,
) -> Option<()> {
    let mut req = format!("ws://{controller}{path}")
        .into_client_request()
        .ok()?;
    req.headers_mut()
        .insert("Authorization", auth.parse().ok()?);
    let tcp = TcpStream::connect_timeout(&controller.parse().ok()?, Duration::from_secs(2)).ok()?;
    tcp.set_read_timeout(Some(Duration::from_secs(30))).ok()?;
    tcp.set_write_timeout(Some(Duration::from_secs(2))).ok()?;
    let (mut socket, _) = tungstenite::client(req, tcp).ok()?;
    loop {
        let frame = socket.read().ok()?;
        if frame.is_close() {
            return None;
        }
        if frame.is_text() || frame.is_binary() {
            receive(&frame.into_data())?;
        }
    }
}

fn http(
    controller: &str,
    path: &str,
    auth: &str,
    receive: impl Fn(&[u8]) -> Option<()>,
) -> Option<()> {
    let agent = ureq::AgentBuilder::new()
        .try_proxy_from_env(false)
        .redirects(0)
        .timeout_connect(Duration::from_secs(2))
        .timeout_read(Duration::from_secs(30))
        .build();
    let response = agent
        .get(&format!("http://{controller}{path}"))
        .set("Authorization", auth)
        .call()
        .ok()?;
    let mut reader = BufReader::new(response.into_reader());
    let mut buf = Vec::new();
    loop {
        buf.clear();
        if reader
            .by_ref()
            .take(1 << 20)
            .read_until(b'\n', &mut buf)
            .ok()?
            == 0
        {
            return None;
        }
        receive(&buf)?;
    }
}
