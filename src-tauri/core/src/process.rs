use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc::{Receiver, sync_channel},
    thread,
    time::{Duration, Instant},
};
use uuid::Uuid;

use crate::Result;

pub struct Kernel {
    child: Child,
    controller: String,
    secret: String,
    agent: ureq::Agent,
    logs: Receiver<String>,
    pub version: String,
    pub port: u16,
}

impl Drop for Kernel {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Kernel {
    pub fn launch(binary: &Path, port: u16, home: &Path) -> Result<Self> {
        let bind = TcpListener::bind(("127.0.0.1", port))
            .map_err(|_| format!("本机代理端口 {port} 已被占用，请释放端口后重试"))?;
        let port = bind.local_addr().map_err(|_| "无法获取代理端口")?.port();
        let api = TcpListener::bind(("127.0.0.1", 0)).map_err(|_| "无法分配控制端口")?;
        let controller = api
            .local_addr()
            .map_err(|_| "无法获取控制端口")?
            .to_string();
        let mut command = Command::new(binary);
        for (key, _) in std::env::vars_os() {
            if key
                .to_string_lossy()
                .to_ascii_uppercase()
                .starts_with("CLASH_")
            {
                command.env_remove(key);
            }
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        drop((bind, api));
        let child = command
            .arg("-d")
            .arg(home)
            .args(["-f", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "无法启动 Mihomo，请检查随应用安装的内核文件和执行权限")?;
        let (tx, logs) = sync_channel(500);
        let mut kernel = Self {
            child,
            controller,
            secret: Uuid::new_v4().to_string(),
            logs,
            port,
            version: String::new(),
            agent: ureq::AgentBuilder::new()
                .try_proxy_from_env(false)
                .redirects(0)
                .timeout(Duration::from_secs(2))
                .build(),
        };
        let stdout = kernel.child.stdout.take().unwrap();
        thread::spawn(move || {
            for line in BufReader::new(stdout)
                .lines()
                .map_while(std::result::Result::ok)
            {
                // Provider errors can contain subscription URLs. Never forward them.
                if line.contains("://") || line.contains("provider") {
                    continue;
                }
                let _ = tx.try_send(line.chars().take(2048).collect());
            }
        });
        // Block forwarding until the session's sources have been restored.
        let mut config = kernel.config("rule");
        config["rules"] = json!(["MATCH,REJECT"]);
        kernel
            .child
            .stdin
            .take()
            .unwrap()
            .write_all(config.to_string().as_bytes())
            .map_err(|_| "写入内核配置失败")?;
        let until = Instant::now() + Duration::from_secs(6);
        while Instant::now() < until {
            kernel.alive()?;
            if let Ok(info) = kernel.get("/version") {
                if info["meta"] == true && TcpStream::connect(("127.0.0.1", port)).is_ok() {
                    kernel.version = info["version"].as_str().unwrap_or_default().to_owned();
                    return Ok(kernel);
                }
            }
            thread::sleep(Duration::from_millis(80));
        }
        Err("Mihomo 启动超时，请检查本机端口和内核版本".into())
    }

    pub fn config(&self, mode: &str) -> Value {
        json!({
            "external-controller": self.controller, "secret": self.secret,
            "mixed-port": self.port, "allow-lan": false, "bind-address":"127.0.0.1",
            "mode":mode,"log-level":"info","tun":{"enable":false},
            "profile":{"store-selected":false},
            "proxy-groups":[{"name":"PROXY","type":"select","proxies":["DIRECT"]}],
            "rules":["DOMAIN,localhost,DIRECT","IP-CIDR,127.0.0.0/8,DIRECT,no-resolve",
                "IP-CIDR,192.168.0.0/16,DIRECT,no-resolve","MATCH,PROXY"]
        })
    }

    pub fn alive(&mut self) -> Result<()> {
        match self.child.try_wait() {
            Ok(None) => Ok(()),
            _ => Err("Mihomo 已异常退出，请重新启动".into()),
        }
    }

    pub fn get(&self, path: &str) -> Result<Value> {
        let response = self
            .request("GET", path)
            .call()
            .map_err(|_| "无法读取 Mihomo 状态")?;
        serde_json::from_reader(response.into_reader().take(32 << 20))
            .map_err(|_| "内核响应无效".into())
    }

    fn request(&self, method: &str, path: &str) -> ureq::Request {
        self.agent
            .request(method, &format!("http://{}{path}", self.controller))
            .set("Authorization", &format!("Bearer {}", self.secret))
    }

    pub fn write(&self, method: &str, path: &str, body: Value) -> Result<()> {
        let response = self
            .request(method, path)
            .timeout(Duration::from_secs(
                if path.starts_with("/configs?") || path.starts_with("/providers/") {
                    30
                } else {
                    2
                },
            ))
            .set("Content-Type", "application/json")
            .send_string(&body.to_string())
            .map_err(|_| "内核操作失败，请检查节点或订阅是否可用")?;
        if !(200..300).contains(&response.status()) {
            return Err("内核拒绝了请求".into());
        }
        Ok(())
    }

    pub fn poll(&self) -> Result<Value> {
        let data = self.get("/connections")?;
        let logs: Vec<_> = self.logs.try_iter().take(500).collect();
        Ok(json!({"traffic":data,"logs":logs}))
    }
}
