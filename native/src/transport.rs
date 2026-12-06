//! 工作台专用的 Electron 子进程管道，协议为 UTF-8 JSON 加 NUL 终止符。
use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(unix)]
#[path = "transport/unix.rs"]
mod platform;
#[cfg(windows)]
#[path = "transport/windows.rs"]
mod platform;

const MAX_FRAME: usize = 4 * 1024 * 1024;
const MAX_EVENTS: usize = 128;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(4);

pub(crate) struct Transport {
    child: platform::Child,
    writer: Option<mpsc::SyncSender<Vec<u8>>>,
    incoming: Option<mpsc::Receiver<Value>>,
    stopped: Arc<AtomicBool>,
    workers: Vec<thread::JoinHandle<()>>,
    interrupt: platform::Interrupt,
    sequence: u64,
    events: VecDeque<Value>,
}

impl Transport {
    /// 路径由平台启动入口完成官方身份校验，仅启动这一份本地程序。
    pub(crate) fn launch(executable: &Path) -> Result<Self> {
        if !executable.is_absolute() {
            bail!("需要已验证的应用绝对路径");
        }
        let (child, reader, writer) = platform::launch(executable)?;
        Self::connect(child, reader, writer)
    }

    fn connect(
        child: platform::Child,
        reader: platform::Pipe,
        mut writer: platform::Pipe,
    ) -> Result<Self> {
        let interrupt = platform::Interrupt::new(&reader, &writer)?;
        let stopped = Arc::new(AtomicBool::new(false));
        let (send, receive) = mpsc::sync_channel(16);
        let reader_stopped = Arc::clone(&stopped);
        let reader_thread =
            thread::Builder::new()
                .name("agw-pipe-read".into())
                .spawn(move || {
                    let _ = read_frames(reader, &reader_stopped, |message| {
                        send.send(message).is_ok()
                    });
                })?;
        let (outgoing, outgoing_rx) = mpsc::sync_channel::<Vec<u8>>(1);
        let writer_stopped = Arc::clone(&stopped);
        let mut transport = Self {
            child,
            writer: Some(outgoing),
            incoming: Some(receive),
            stopped,
            workers: vec![reader_thread],
            interrupt,
            sequence: 0,
            events: VecDeque::new(),
        };
        let writer_thread =
            thread::Builder::new()
                .name("agw-pipe-write".into())
                .spawn(move || {
                    while let Ok(frame) = outgoing_rx.recv() {
                        if writer_stopped.load(Ordering::Acquire)
                            || writer.write_all(&frame).is_err()
                        {
                            break;
                        }
                    }
                })?;
        transport.workers.push(writer_thread);
        Ok(transport)
    }

    pub(crate) fn pid(&self) -> u32 {
        self.child.pid()
    }
    pub(crate) fn try_exit(&mut self) -> Result<Option<i32>> {
        self.child.try_exit()
    }

    pub(crate) fn request(
        &mut self,
        method: &str,
        params: Value,
        session: Option<&str>,
    ) -> Result<Value> {
        match (method, session) {
            (
                "Target.setDiscoverTargets"
                | "Target.getTargets"
                | "Target.attachToTarget"
                | "Target.detachFromTarget",
                None,
            ) => {}
            ("Runtime.addBinding" | "Runtime.evaluate", Some(id)) if !id.is_empty() => {}
            _ => bail!("不支持的工作台消息"),
        }
        self.request_with_timeout(method, params, session, REQUEST_TIMEOUT)
    }

    fn request_with_timeout(
        &mut self,
        method: &str,
        params: Value,
        session: Option<&str>,
        timeout: Duration,
    ) -> Result<Value> {
        self.sequence = self.sequence.checked_add(1).context("消息序号耗尽")?;
        let id = self.sequence;
        let mut command = json!({"id": id, "method": method, "params": params});
        if let Some(session) = session {
            command["sessionId"] = Value::String(session.to_owned());
        }
        let mut frame = serde_json::to_vec(&command)?;
        if frame.len() > MAX_FRAME {
            bail!("工作台消息超过长度限制");
        }
        frame.push(0);
        self.writer
            .as_ref()
            .context("发送管道已关闭")?
            .try_send(frame)
            .map_err(|_| anyhow!("发送管道忙或已关闭"))?;
        let deadline = Instant::now() + timeout;
        loop {
            let remaining = deadline
                .checked_duration_since(Instant::now())
                .context("工作台响应超时")?;
            let packet = self
                .incoming
                .as_ref()
                .context("接收管道已关闭")?
                .recv_timeout(remaining)
                .map_err(|err| match err {
                    mpsc::RecvTimeoutError::Timeout => anyhow!("工作台响应超时"),
                    mpsc::RecvTimeoutError::Disconnected => anyhow!("接收管道已关闭"),
                })?;
            if packet["id"].as_u64() == Some(id) {
                if packet.get("error").is_some() {
                    bail!("应用未接受 {method}");
                }
                return packet.get("result").cloned().context("缺少工作台响应结果");
            }
            self.remember_event(packet);
        }
    }

    fn remember_event(&mut self, packet: Value) {
        if matches!(
            packet["method"].as_str(),
            Some(
                "Runtime.bindingCalled"
                    | "Target.targetCreated"
                    | "Target.targetInfoChanged"
                    | "Target.detachedFromTarget"
            )
        ) {
            if self.events.len() == MAX_EVENTS {
                self.events.pop_front();
            }
            self.events.push_back(packet);
        }
    }

    pub(crate) fn drain_events(&mut self) -> Vec<Value> {
        // 避免事件持续涌入时阻塞主循环。超时请求的迟到响应直接忽略。
        for _ in 0..MAX_EVENTS {
            let Some(packet) = self.incoming.as_ref().and_then(|rx| rx.try_recv().ok()) else {
                break;
            };
            self.remember_event(packet);
        }
        self.events.drain(..).collect()
    }
}

impl Drop for Transport {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
        self.writer.take();
        self.incoming.take();
        self.interrupt.finish(&self.workers);
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}

fn read_frames(
    reader: impl Read,
    stopped: &AtomicBool,
    mut accept: impl FnMut(Value) -> bool,
) -> io::Result<()> {
    let mut reader = BufReader::new(reader);
    let mut partial = Vec::new();
    while !stopped.load(Ordering::Acquire) {
        let chunk = reader.fill_buf()?;
        if chunk.is_empty() {
            break;
        }
        let end = chunk.iter().position(|byte| *byte == 0);
        let size = end.unwrap_or(chunk.len());
        if size > MAX_FRAME - partial.len() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "响应超过长度限制",
            ));
        }
        partial.extend_from_slice(&chunk[..size]);
        reader.consume(size + usize::from(end.is_some()));
        if end.is_some() {
            if let Ok(value) = serde_json::from_slice::<Value>(&partial) {
                // 大尺寸结果仅用于有 id 的响应。事件积压有独立的内存上限。
                if (value.get("id").is_some() || partial.len() <= 64 * 1024) && !accept(value) {
                    break;
                }
            }
            partial.clear();
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn directly_launched_child_exchanges_framed_messages() -> Result<()> {
        let dir = tempfile::Builder::new().prefix("agw 管道 ").tempdir()?;
        let executable = dir
            .path()
            .join(format!("进程{}", std::env::consts::EXE_SUFFIX));
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/transport/fixture.rs");
        let compiled = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
            .arg(fixture)
            .arg("-o")
            .arg(&executable)
            .status()?;
        assert!(compiled.success());
        let mut transport = Transport::launch(&executable)?;
        assert!(transport.pid() > 0);
        assert_eq!(transport.try_exit()?, None);
        assert!(transport.request("Page.navigate", json!({}), None).is_err());
        assert!(transport
            .request("Runtime.evaluate", json!({}), None)
            .is_err());
        let targets = transport.request("Target.getTargets", json!({}), None)?;
        assert_eq!(targets["name"], "桌面");
        assert_eq!(
            transport.drain_events()[0]["method"],
            "Target.targetCreated"
        );
        let expired = transport.request_with_timeout(
            "Target.getTargets",
            json!({}),
            None,
            Duration::from_millis(60),
        );
        assert!(expired.unwrap_err().to_string().contains("超时"));
        let rejected = transport.request(
            "Runtime.addBinding",
            json!({"name":"__agLocalAppearanceChanged"}),
            Some("local"),
        );
        assert!(rejected.unwrap_err().to_string().contains("未接受"));
        transport.request("Target.getTargets", json!({}), None)?;
        let deadline = Instant::now() + Duration::from_secs(3);
        while transport.try_exit()?.is_none() {
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(transport.try_exit()?, Some(23));
        Ok(())
    }

    #[test]
    fn oversized_unterminated_input_is_rejected_at_the_frame_limit() {
        let bytes = io::repeat(b'x').take(MAX_FRAME as u64 + 1);
        let delivered = AtomicBool::new(false);
        let result = read_frames(bytes, &AtomicBool::new(false), |_| {
            delivered.store(true, Ordering::Relaxed);
            true
        });
        assert!(!delivered.load(Ordering::Relaxed));
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::InvalidData);
    }
}
