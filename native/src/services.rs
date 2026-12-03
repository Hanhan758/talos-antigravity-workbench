//! 本地模型目录、额度快照与状态通知。后台任务只接收预定义操作。
#[cfg(not(target_os = "macos"))]
use serde_json::json;
use serde_json::Value;
use std::path::Path;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::thread::{self, JoinHandle};

#[cfg(target_os = "macos")]
mod macos;
mod notify;

struct Job<T> {
    cancelled: Arc<AtomicBool>,
    thread: Option<JoinHandle<T>>,
}

impl<T: Send + 'static> Job<T> {
    fn start(f: impl FnOnce(&AtomicBool) -> T + Send + 'static) -> std::io::Result<Self> {
        let cancelled = Arc::new(AtomicBool::new(false));
        let signal = cancelled.clone();
        let thread = thread::Builder::new()
            .name("agw-service".into())
            .spawn(move || f(&signal))?;
        Ok(Self {
            cancelled,
            thread: Some(thread),
        })
    }
    fn finished(&self) -> bool {
        self.thread
            .as_ref()
            .is_none_or(|thread| thread.is_finished())
    }
    #[cfg(target_os = "macos")]
    fn result(mut self) -> Option<T> {
        self.thread.take()?.join().ok()
    }
}

impl<T> Drop for Job<T> {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

pub struct Services {
    #[cfg(target_os = "macos")]
    cli: macos::Cli,
    notifications: notify::Notifier,
}

impl Services {
    pub fn new(_home: &Path, _cache: &Path, _runtime: &Path) -> Self {
        Self {
            #[cfg(target_os = "macos")]
            cli: macos::Cli::new(_home, _cache, _runtime),
            notifications: notify::Notifier::default(),
        }
    }

    pub fn models(&mut self) -> Value {
        #[cfg(target_os = "macos")]
        {
            self.cli.models()
        }
        #[cfg(not(target_os = "macos"))]
        {
            json!([])
        }
    }

    pub fn quota(
        &mut self,
        _enabled: bool,
        _visible: bool,
        _requested: Option<&str>,
        _clear: bool,
    ) -> Value {
        #[cfg(target_os = "macos")]
        {
            self.cli.quota(_enabled, _visible, _requested, _clear)
        }
        #[cfg(not(target_os = "macos"))]
        {
            json!({"status":"native-settings","items":[],"seenAt":0,"expiresAt":0,"stale":false,"source":"native-settings"})
        }
    }

    pub fn observe(&mut self, id: &str, status: &Value, enabled: bool, visible: bool, lang: &str) {
        self.notifications
            .observe(id, status, enabled, visible, lang)
    }
}
