use super::Job;
use crate::state::{now, read_file, write_private};
use anyhow::{bail, ensure, Context, Result};
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use std::ffi::OsString;
use std::io::{self, Read};
use std::os::fd::AsRawFd;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const POLICY: &str = include_str!("../../../src/quota-only.sb");
const SIGNATURE: &str = r#"-R=anchor apple generic and identifier "cli" and certificate leaf[subject.OU] = "EQHXZ8M8AV""#;
const LIMIT: usize = 192 * 1024;
const CACHE_LIMIT: u64 = 65536;

pub(super) struct Cli {
    home: PathBuf,
    runtime: PathBuf,
    catalog_file: PathBuf,
    catalog: Value,
    catalog_started: bool,
    catalog_job: Option<Job<Result<Value>>>,
    quota_job: Option<Job<Result<Value>>>,
    items: Value,
    status: &'static str,
    seen: i64,
    finished: i64,
    retry: i64,
}

impl Cli {
    pub(super) fn new(home: &Path, cache: &Path, runtime: &Path) -> Self {
        let catalog_file = cache.join("models-catalog.json");
        let catalog: Option<Value> =
            read_file(&catalog_file, CACHE_LIMIT, true).and_then(|s| serde_json::from_str(&s).ok());
        let models: Vec<_> = catalog
            .as_ref()
            .and_then(|v| v["models"].as_array())
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter(|s| valid_model(s))
            .collect();
        Self {
            home: home.into(),
            runtime: runtime.into(),
            catalog_file,
            catalog: json!(models),
            catalog_started: false,
            catalog_job: None,
            quota_job: None,
            items: json!([]),
            status: "idle",
            seen: 0,
            finished: 0,
            retry: 0,
        }
    }

    fn start(&self, query: Query) -> Option<Job<Result<Value>>> {
        let (home, runtime) = (self.home.clone(), self.runtime.clone());
        Job::start(move |cancel| query.run(&home, &runtime, cancel)).ok()
    }

    pub(super) fn models(&mut self) -> Value {
        if !self.catalog_started {
            self.catalog_started = true;
            self.catalog_job = self.start(Query::Models);
        }
        if self.catalog_job.as_ref().is_some_and(Job::finished) {
            if let Some(Ok(list)) = self.catalog_job.take().and_then(Job::result) {
                let data = json!({"models":list, "updatedAt":Utc::now().to_rfc3339()}).to_string();
                if data.len() <= CACHE_LIMIT as usize {
                    let _ = write_private(&self.catalog_file, data.as_bytes());
                }
                self.catalog = list;
            }
        }
        self.catalog.clone()
    }

    pub(super) fn quota(
        &mut self,
        enabled: bool,
        visible: bool,
        requested: Option<&str>,
        clear: bool,
    ) -> Value {
        if clear || !enabled {
            self.quota_job.take(); // cancel + 等待本次子进程组退出
            self.items = json!([]);
            self.status = "idle";
            self.seen = 0;
            self.finished = 0;
            self.retry = 0;
        }
        let time = now();
        if self.quota_job.as_ref().is_some_and(Job::finished) {
            self.finished = time;
            if let Some(Ok(items)) = self.quota_job.take().and_then(Job::result) {
                self.items = items;
                self.seen = time;
                self.status = "ready";
            } else {
                self.status = "unavailable";
            }
        }
        let expired_bucket = self
            .items
            .as_array()
            .into_iter()
            .flatten()
            .any(|row| row["resetAt"].as_i64().is_some_and(|v| v <= time));
        let refresh =
            time >= self.retry && (self.seen == 0 || time - self.seen >= 120_000 || expired_bucket);
        let cooldown = match (requested, self.status) {
            (Some("force"), _) => 5_000,
            (_, "unavailable") => 30_000,
            _ => 15_000,
        };
        if enabled
            && visible
            && self.quota_job.is_none()
            && (requested.is_some() || refresh)
            && time - self.finished >= cooldown
        {
            self.quota_job = self.start(Query::Usage);
            self.retry = time + 60_000;
            self.status = if self.quota_job.is_some() {
                "refreshing"
            } else {
                "unavailable"
            };
        }
        let expires = if self.seen == 0 {
            0
        } else {
            self.seen + 600_000
        };
        let stale = expires > 0 && time >= expires;
        let status = if !enabled {
            "disabled"
        } else if stale && self.status == "ready" {
            "unavailable"
        } else {
            self.status
        };
        json!({"status":status,"items":self.items,"seenAt":self.seen,"expiresAt":expires,"stale":stale,"source":"cli"})
    }
}

fn valid_model(name: &str) -> bool {
    !name.trim().is_empty() && name.encode_utf16().count() <= 90
}

fn parse_models(raw: &[u8]) -> Result<Value> {
    let mut list = Vec::new();
    for line in std::str::from_utf8(raw)?.lines() {
        if let Some(name) = line
            .trim()
            .split('\t')
            .filter(|column| !column.is_empty())
            .nth(1)
        {
            let name = name.trim();
            if valid_model(name) {
                list.push(name);
            }
        }
    }
    ensure!(list.len() >= 2, "模型目录无可用列表");
    Ok(json!(list))
}

fn parse_usage(raw: &[u8]) -> Result<Value> {
    let value: Value = serde_json::from_slice(raw)?;
    ensure!(
        value["status"] == "SUCCESS"
            && value["command"]["name"] == "usage"
            && value["num_turns"].as_i64() == Some(0)
            && value["usage"]["total_tokens"].as_i64() == Some(0),
        "额度报告不可用"
    );
    let groups = value["command"]["data"]["groups"]
        .as_array()
        .context("额度报告缺少分组")?;
    let mut rows: Vec<(&str, &str, Option<Value>)> = Vec::new();
    for data in groups {
        let label = match data["name"]
            .as_str()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "gemini models" => "Gemini 模型",
            "claude and gpt models" => "Claude 与 GPT 模型",
            _ => continue,
        };
        for bucket in data["buckets"].as_array().into_iter().flatten() {
            let period = match bucket["window"].as_str() {
                Some("5h") => "five",
                Some("weekly") => "week",
                _ => continue,
            };
            let percent = bucket["remaining_fraction"]
                .as_f64()
                .filter(|x| (0.0..=1.0).contains(x))
                .map(|x| (x * 100.0 + 1e-10).floor() as u32);
            let reset = bucket["reset_time"]
                .as_str()
                .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                .map(|date| date.timestamp_millis())
                .filter(|t| *t > 0);
            let row = json!({"group":label,"period":period,"percent":percent,"resetAt":reset});
            if let Some((_, _, prev)) = rows.iter_mut().find(|r| r.0 == label && r.1 == period) {
                if prev.as_ref() != Some(&row) {
                    *prev = None;
                }
            } else {
                rows.push((label, period, Some(row)));
            }
        }
    }
    let items: Vec<_> = rows.into_iter().filter_map(|(_, _, v)| v).collect();
    ensure!(!items.is_empty(), "额度报告无匹配分组");
    Ok(json!(items))
}

#[derive(Clone, Copy)]
enum Query {
    Models,
    Usage,
}

impl Query {
    fn run(self, home: &Path, runtime: &Path, cancel: &AtomicBool) -> Result<Value> {
        let cli = std::env::var_os("ANTIGRAVITY_CLI_PATH")
            .map(PathBuf::from)
            .into_iter()
            .chain([
                home.join(".local/bin/agy"),
                "/opt/homebrew/bin/agy".into(),
                "/usr/local/bin/agy".into(),
            ])
            .filter_map(|p| p.canonicalize().ok())
            .find(|p| {
                p.metadata()
                    .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
            })
            .context("未找到官方 CLI")?;
        let checked = read_file(&runtime.join("quota-only.sb"), 16 * 1024, false)
            .context("额度沙盒策略不可用")?;
        ensure!(
            checked.replace("\r\n", "\n") == POLICY.replace("\r\n", "\n"),
            "额度沙盒策略不匹配"
        );
        let base = |program| {
            let mut cmd = Command::new(program);
            cmd.current_dir("/private/var/empty")
                .env_clear()
                .env("HOME", home)
                .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
                .env("TMPDIR", std::env::temp_dir())
                .env("LANG", "en_US.UTF-8");
            cmd
        };
        let mut verify = base("/usr/bin/codesign");
        verify.args(["--verify", "--strict", SIGNATURE]).arg(&cli);
        capture(verify, Duration::from_secs(8), cancel)?;
        let mut command = base("/usr/bin/sandbox-exec");
        for (name, path) in [
            ("QUOTA_CLI=", cli.as_path()),
            ("DOCUMENTS=", &home.join("Documents")),
            ("DESKTOP=", &home.join("Desktop")),
            ("DOWNLOADS=", &home.join("Downloads")),
        ] {
            let mut param = OsString::from(name);
            param.push(path);
            command.arg("-D").arg(param);
        }
        // 将核对过的策略直接传给 sandbox-exec，免于路径在校验与使用之间被替换。
        command.arg("-p").arg(POLICY).arg(cli);
        match self {
            Self::Models => {
                command.arg("models");
                parse_models(&capture(command, Duration::from_secs(20), cancel)?)
            }
            Self::Usage => {
                command.args([
                    "--disable-slash-commands=false",
                    "--settings",
                    r#"{"disableSlashCommands":false}"#,
                    "-p",
                    "/usage",
                    "--output-format",
                    "json",
                    "--log-file",
                    "/dev/null",
                    "--print-timeout",
                    "25s",
                ]);
                parse_usage(&capture(command, Duration::from_secs(30), cancel)?)
            }
        }
    }
}

// waitid(WNOWAIT) 保留组长的 PID，清理其子进程后再 wait，避免误伤已复用的 PID。
struct Group(Option<Child>);
impl Group {
    fn child(&mut self) -> Option<&mut Child> {
        self.0.as_mut()
    }
    fn exited(&mut self) -> io::Result<bool> {
        let Some(child) = self.child() else {
            return Ok(true);
        };
        let pid = child.id();
        // SAFETY: libc::siginfo_t 是 C POD 结构体，全零初始化符合 waitid(2) 输出参数要求。
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        // SAFETY: info 为有效可写指针，pid 为本进程派生的子进程组长 ID。
        let result = unsafe {
            libc::waitid(
                libc::P_PID,
                pid,
                &mut info,
                libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
            )
        };
        if result < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(info.si_pid != 0)
        }
    }
    fn signal(&mut self, sig: i32) {
        if let Some(child) = self.child() {
            let pgid = -(child.id() as i32);
            // SAFETY: pgid 指向由本进程创建的独立进程组（process_group(0)）。
            unsafe {
                libc::kill(pgid, sig);
            }
        }
    }
    fn finish(&mut self) -> io::Result<std::process::ExitStatus> {
        self.signal(libc::SIGKILL);
        let Some(child) = self.child() else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "query process already finished",
            ));
        };
        let status = child.wait()?;
        self.0.take();
        Ok(status)
    }
}
impl Drop for Group {
    fn drop(&mut self) {
        if self.0.is_some() {
            self.signal(libc::SIGTERM);
            let deadline = Instant::now() + Duration::from_millis(350);
            while !self.exited().unwrap_or(true) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
            let _ = self.finish();
        }
    }
}

fn capture(mut command: Command, timeout: Duration, cancel: &AtomicBool) -> Result<Vec<u8>> {
    ensure!(!cancel.load(Ordering::Acquire), "本地查询已取消");
    command
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut group = Group(Some(command.spawn()?));
    let mut output = group
        .child()
        .and_then(|c| c.stdout.take())
        .context("无法读取查询结果")?;
    let fd = output.as_raw_fd();
    // SAFETY: fd 属于当前存活的子进程 stdout 管道，F_GETFL 无指针参数。
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    // SAFETY: fd 有效且 flags 已由 F_GETFL 成功读取，仅追加 O_NONBLOCK 标志。
    let set_nonblock = flags >= 0 && unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } >= 0;
    ensure!(set_nonblock, "无法设置读取超时");
    let deadline = Instant::now() + timeout;
    let mut result = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        ensure!(
            !cancel.load(Ordering::Acquire) && Instant::now() < deadline,
            "本地查询取消或超时"
        );
        let exited = group.exited()?;
        loop {
            match output.read(&mut buf) {
                Ok(0) => break,
                Ok(count) => {
                    ensure!(count <= LIMIT - result.len(), "查询结果超过长度限制");
                    result.extend_from_slice(&buf[..count]);
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e.into()),
            }
        }
        if exited {
            if !group.finish()?.success() {
                bail!("受限查询未完成");
            }
            return Ok(result);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_usage_and_drops_conflicting_buckets() {
        let value = json!({"status":"SUCCESS","command":{"name":"usage","data":{"groups":[{"name":"Gemini Models","buckets":[
            {"window":"5h","remaining_fraction":0.34,"reset_time":"2026-12-03T01:23:00Z"},
            {"window":"weekly","remaining_fraction":0.50},{"window":"weekly","remaining_fraction":0.30}]}]}},
            "num_turns":0,"usage":{"total_tokens":0}});
        let parsed = parse_usage(&serde_json::to_vec(&value).unwrap()).unwrap();
        assert_eq!(parsed.as_array().unwrap().len(), 1);
        assert_eq!(parsed[0]["percent"], 34);
        assert!(parsed[0]["resetAt"].as_i64().is_some());
        let mut charged = value;
        charged["usage"]["total_tokens"] = json!(1);
        assert!(parse_usage(&serde_json::to_vec(&charged).unwrap()).is_err());
        assert_eq!(
            parse_models(b"Header\na\tModel A\nb\tModel B\n").unwrap(),
            json!(["Model A", "Model B"])
        );
    }

    #[test]
    fn read_limit_timeout_and_cancellation_use_only_test_utilities() {
        let cancelled = AtomicBool::new(false);
        let mut echo = Command::new("/bin/echo");
        echo.arg("ok");
        assert_eq!(
            capture(echo, Duration::from_secs(2), &cancelled).unwrap(),
            b"ok\n"
        );
        let mut sleep = Command::new("/bin/sleep");
        sleep.arg("3");
        let before = Instant::now();
        assert!(capture(sleep, Duration::from_millis(40), &cancelled).is_err());
        assert!(before.elapsed() < Duration::from_secs(2));
        assert!(capture(
            Command::new("/usr/bin/yes"),
            Duration::from_secs(2),
            &cancelled
        )
        .is_err());
        assert!(capture(
            Command::new("/bin/echo"),
            Duration::from_secs(2),
            &AtomicBool::new(true)
        )
        .is_err());
    }
}
