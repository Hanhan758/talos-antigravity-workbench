use super::Job;
use crate::state::now;
use serde_json::Value;
use std::collections::VecDeque;
use std::process::{Command, Stdio};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Event {
    Completed,
    Error,
    Waiting,
    Compacting,
}

struct Session {
    id: String,
    state: String,
    started: i64,
}

#[derive(Default)]
pub(super) struct Notifier {
    sessions: VecDeque<Session>,
    workers: Vec<Job<()>>,
}

impl Notifier {
    fn transition(
        &mut self,
        id: &str,
        status: &Value,
        enabled: bool,
        visible: bool,
        timestamp: i64,
    ) -> Option<Event> {
        let next = status["state"].as_str()?;
        if id.is_empty() || !matches!(next, "ready" | "running" | "waiting" | "error") {
            return None;
        }
        let Some(prev) = self.sessions.iter_mut().find(|s| s.id == id) else {
            if self.sessions.len() == 32 {
                self.sessions.pop_front();
            }
            self.sessions.push_back(Session {
                id: id.into(),
                state: next.into(),
                started: if matches!(next, "running" | "waiting") {
                    timestamp
                } else {
                    0
                },
            });
            return None;
        };
        if prev.state == next {
            return None;
        }
        let event = match (prev.state.as_str(), next) {
            ("running" | "waiting", "ready") => {
                let elapsed = timestamp.saturating_sub(prev.started);
                let completed = prev.started > 0 && elapsed >= 8_000;
                prev.started = 0;
                (enabled && !visible && completed).then_some(Event::Completed)
            }
            (_, "error") => {
                prev.started = 0;
                enabled.then_some(Event::Error)
            }
            ("running", "waiting") if enabled && !visible => {
                Some(if status["kind"] == "compacting" {
                    Event::Compacting
                } else {
                    Event::Waiting
                })
            }
            (old, "running") if old != "waiting" => {
                prev.started = timestamp;
                None
            }
            _ => None,
        };
        prev.state = next.into();
        event
    }

    pub(super) fn observe(
        &mut self,
        id: &str,
        status: &Value,
        enabled: bool,
        visible: bool,
        lang: &str,
    ) {
        self.workers.retain(|job| !job.finished());
        let Some(event) = self.transition(id, status, enabled, visible, now()) else {
            return;
        };
        if self.workers.len() >= 8 {
            return;
        }
        let (title, message, sound) = text(event, lang == "en");
        if let Ok(job) = Job::start(move |cancelled| {
            let (mut command, timeout) = notification_command(title, message, sound);
            let Ok(mut child) = command
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            else {
                return;
            };
            let deadline = Instant::now() + timeout;
            while !cancelled.load(Ordering::Acquire) && Instant::now() < deadline {
                match child.try_wait() {
                    Ok(None) => std::thread::sleep(Duration::from_millis(80)),
                    Ok(Some(_)) => return,
                    Err(_) => break,
                }
            }
            let _ = child.kill();
            let _ = child.wait();
        }) {
            self.workers.push(job);
        }
    }
}

fn text(event: Event, english: bool) -> (&'static str, &'static str, &'static str) {
    match (event, english) {
        (Event::Completed, true) => (
            "Antigravity Task Complete",
            "The background agent task has finished.",
            "Glass",
        ),
        (Event::Completed, false) => (
            "Antigravity 任务已完成",
            "后台对话任务已完成，可返回工作台查看结果。",
            "Glass",
        ),
        (Event::Error, true) => (
            "Antigravity Error",
            "The current session encountered an error.",
            "Basso",
        ),
        (Event::Error, false) => (
            "Antigravity 执行异常",
            "当前会话出现执行异常，请及时查看。",
            "Basso",
        ),
        (Event::Compacting, true) => (
            "Antigravity Waiting",
            "Context compaction is taking longer than usual.",
            "Ping",
        ),
        (Event::Compacting, false) => (
            "Antigravity 等待响应",
            "上下文压缩耗时较长，请留意进度。",
            "Ping",
        ),
        (Event::Waiting, true) => (
            "Antigravity Waiting",
            "Task has been waiting for over 60s.",
            "Ping",
        ),
        (Event::Waiting, false) => (
            "Antigravity 等待响应",
            "后台任务已等待超过 60 秒，可能需要确认或关注。",
            "Ping",
        ),
    }
}

#[cfg(not(windows))]
fn notification_command(title: &str, message: &str, sound: &str) -> (Command, Duration) {
    const TEMPLATE: &str = "on run argv\n display notification (item 2 of argv) with title (item 1 of argv) sound name (item 3 of argv)\nend run";
    let mut command = Command::new("/usr/bin/osascript");
    command.args(["-e", TEMPLATE, title, message, sound]);
    (command, Duration::from_secs(3))
}

#[cfg(windows)]
fn notification_command(title: &str, message: &str, _sound: &str) -> (Command, Duration) {
    use std::os::windows::process::CommandExt;
    use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
    const TEMPLATE: &str = r#"
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
$icon = New-Object System.Windows.Forms.NotifyIcon
$timer = New-Object System.Windows.Forms.Timer
try {
    $icon.Icon = [System.Drawing.SystemIcons]::Information
    $icon.Text = 'Antigravity Workbench'
    $icon.Visible = $true
    $icon.ShowBalloonTip(6000,$env:TALOS_AGW_NOTIFY_TITLE,$env:TALOS_AGW_NOTIFY_MESSAGE,[System.Windows.Forms.ToolTipIcon]::Info)
    $timer.Interval = 8000
    $timer.Add_Tick({ [System.Windows.Forms.Application]::ExitThread() })
    $timer.Start()
    [System.Windows.Forms.Application]::Run()
} finally {
    $timer.Dispose()
    $icon.Dispose()
}"#;
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let mut command = Command::new(
        std::path::PathBuf::from(root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe"),
    );
    command
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-STA",
            "-Command",
            TEMPLATE,
        ])
        .env("TALOS_AGW_NOTIFY_TITLE", title)
        .env("TALOS_AGW_NOTIFY_MESSAGE", message)
        .creation_flags(CREATE_NO_WINDOW);
    (command, Duration::from_secs(15))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn background_transitions_and_foreground_errors() {
        let mut n = Notifier::default();
        let mut step =
            |state, time, visible| n.transition("a", &json!({"state":state}), true, visible, time);
        assert_eq!(step("running", 100, true), None);
        assert_eq!(step("ready", 500, false), None);
        assert_eq!(step("running", 1_000, true), None);
        assert_eq!(step("waiting", 8_000, false), Some(Event::Waiting));
        assert_eq!(step("ready", 10_000, false), Some(Event::Completed));
        assert_eq!(step("error", 11_000, true), Some(Event::Error));
        assert_eq!(step("error", 12_000, true), None);
    }
}
