use crate::{Result, Runtime};
use serde_json::{Value, json};
use std::{io::Read, time::Duration};

// An owned request lets the desktop release the runtime lock before waiting
// on a remote node. The controller secret and test target stay in Rust.
pub struct NodeProbe(ureq::Request);

impl Runtime {
    pub fn node_probe(&mut self, id: u32, name: &str) -> Result<NodeProbe> {
        let kernel = self.kernel.as_mut().ok_or("Start Mihomo first")?;
        kernel.alive()?;
        if self.sources.active != Some(id) {
            return Err("The active subscription changed".into());
        }
        let segment = crate::api::segment(name)?;
        let profile = self
            .sources
            .profiles
            .iter()
            .find(|p| p.id == id)
            .ok_or("The active subscription changed")?;
        let provider = crate::api::segment(&profile.node_provider(name))?;
        let path = format!("/providers/proxies/{provider}/{segment}/healthcheck");
        Ok(NodeProbe(kernel.request("GET", &path)))
    }
}

impl NodeProbe {
    pub fn run(self) -> Result<Value> {
        self.measure(crate::api::TEST_URL, 5000)
    }

    fn measure(self, url: &str, timeout_ms: u16) -> Result<Value> {
        let response = self
            .0
            .query("url", url)
            .query("timeout", &timeout_ms.to_string())
            .query("expected", "204")
            .timeout(Duration::from_millis(u64::from(timeout_ms) + 1500))
            .call();
        let response = match response {
            Ok(response) => response,
            Err(ureq::Error::Status(504, _)) => return Ok(json!("timeout")),
            Err(ureq::Error::Status(503, _)) => return Ok(json!("unavailable")),
            Err(ureq::Error::Status(404, _)) => {
                return Err("Node not found. Update the subscription.".into());
            }
            Err(_) => {
                return Err("Unable to complete the latency test. Check the core status.".into());
            }
        };
        #[derive(serde::Deserialize)]
        struct Measurement {
            delay: u16,
        }
        let measurement: Measurement =
            serde_json::from_reader(response.into_reader().take(4096))
                .map_err(|_| "The core returned an invalid latency result")?;
        Ok(if measurement.delay > 0 {
            json!(measurement.delay)
        } else {
            json!("unavailable")
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Write, net::TcpListener, path::Path, thread};

    #[test]
    #[ignore = "set MIHOMO_BIN to the prepared binary"]
    fn provider_probe_uses_one_encoded_segment_and_preserves_selection() {
        let path = std::env::var("MIHOMO_BIN").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let mut runtime = Runtime::open(dir.path()).unwrap();
        let cache = uuid::Uuid::new_v4().to_string();
        let name = "香港 / 测试 #1 + 50% ?";
        let nodes = json!({"proxies":[
            {"type":"direct","name":"selected"},
            {"type":"direct","name":name}
        ]});
        std::fs::write(
            runtime.storage.home.join(format!("{cache}.yaml")),
            nodes.to_string(),
        )
        .unwrap();
        runtime.sources = serde_json::from_value(json!({
            "active":1, "profiles":[{"id":1,"name":"test","cache":cache,
                "url":"http://127.0.0.1:1/unused","selected":"selected"}]
        }))
        .unwrap();
        assert!(runtime.node_probe(1, name).is_err());
        runtime.sources.settings.mixed_port = crate::tests::free_port();
        runtime.start(Path::new(&path)).unwrap();
        assert!(runtime.node_probe(2, name).is_err());
        assert!(runtime.node_probe(1, "..").is_err());
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/generate_204", server.local_addr().unwrap());
        let responder = thread::spawn(move || {
            for delay in [35, 600] {
                let (mut stream, _) = server.accept().unwrap();
                let mut buf = [0; 2048];
                let n = stream.read(&mut buf).unwrap();
                assert!(String::from_utf8_lossy(&buf[..n]).contains("/generate_204"));
                thread::sleep(Duration::from_millis(delay));
                let _ = stream.write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n");
            }
        });
        let probe = runtime.node_probe(1, name).unwrap();
        let task = thread::spawn(move || probe.measure(&url, 2000).map(|result| (result, url)));
        runtime.kernel.as_ref().unwrap().poll().unwrap();
        let (result, url) = task.join().unwrap().unwrap();
        assert!(result.as_u64().is_some_and(|ms| ms > 0), "{result}");
        assert_eq!(
            runtime
                .node_probe(1, name)
                .unwrap()
                .measure(&url, 200)
                .unwrap(),
            "timeout"
        );
        responder.join().unwrap();
        assert_eq!(
            runtime
                .node_probe(1, name)
                .unwrap()
                .measure(&url, 1000)
                .unwrap(),
            "unavailable"
        );
        let state = runtime
            .sources
            .snapshot(runtime.kernel.as_ref().unwrap())
            .unwrap();
        assert_eq!(state["selected"], "selected");
        assert_eq!(state["mode"], "rule");
    }
}
