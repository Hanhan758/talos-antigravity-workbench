mod proto;
mod usage;

use anyhow::Result;
use regex::Regex;
use rusqlite::{params, types::ValueRef, Connection, OpenFlags, OptionalExtension};
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    fs::{self, Metadata},
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::{mpsc, LazyLock},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const MAX_BLOB: i64 = 16 * 1024 * 1024;

#[derive(PartialEq, Eq)]
struct Stamp {
    size: u64,
    modified: Option<SystemTime>,
    #[cfg(unix)]
    inode: u64,
    #[cfg(windows)]
    created: Option<SystemTime>,
}

impl From<&Metadata> for Stamp {
    fn from(m: &Metadata) -> Self {
        Self {
            size: m.len(),
            modified: m.modified().ok(),
            #[cfg(unix)]
            inode: std::os::unix::fs::MetadataExt::ino(m),
            #[cfg(windows)]
            created: m.created().ok(),
        }
    }
}

#[derive(PartialEq, Eq)]
struct Signature(Stamp, Option<Stamp>);

fn valid_id(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}

fn metadata(path: &Path) -> Result<Option<Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(m) => {
            #[cfg(windows)]
            if std::os::windows::fs::MetadataExt::file_attributes(&m) & 0x400 != 0 {
                anyhow::bail!("reparse point");
            }
            anyhow::ensure!(!m.file_type().is_symlink(), "linked data");
            Ok(Some(m))
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

struct Source {
    path: PathBuf,
    sig: Signature,
}

fn source(home: &Path, id: &str) -> Result<Option<Source>> {
    if !valid_id(id) {
        return Ok(None);
    }
    let mut directory = home.to_owned();
    for part in [".gemini", "antigravity", "conversations"] {
        directory.push(part);
        let Some(m) = metadata(&directory)? else {
            return Ok(None);
        };
        anyhow::ensure!(m.is_dir(), "not a directory");
    }
    let path = directory.join(format!("{id}.db"));
    let Some(main) = metadata(&path)? else {
        return Ok(None);
    };
    anyhow::ensure!(main.is_file(), "not a database file");
    let sidecar = |suffix: &str| -> Result<Option<Metadata>> {
        let file = metadata(&directory.join(format!("{id}.db-{suffix}")))?;
        anyhow::ensure!(
            file.as_ref().is_none_or(Metadata::is_file),
            "not a regular sidecar"
        );
        Ok(file)
    };
    let wal = sidecar("wal")?;
    sidecar("shm")?;
    sidecar("journal")?;
    if main.len() == 0 && wal.as_ref().is_none_or(|w| w.len() == 0) {
        return Ok(None);
    }
    Ok(Some(Source {
        path,
        sig: Signature(Stamp::from(&main), wal.as_ref().map(Stamp::from)),
    }))
}

fn open(path: &Path, timeout_ms: u64) -> Result<Connection> {
    let db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_NO_MUTEX
            | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    db.busy_timeout(Duration::from_millis(timeout_ms))?;
    // 行长、索引与实际内容来自同一个只读快照；作用域结束后自动关闭连接。
    db.execute_batch("PRAGMA query_only=ON; BEGIN")?;
    Ok(db)
}

fn status(state: &str, kind: &str, seconds: u64) -> Value {
    json!({"state":state,"kind":kind,"elapsedSec":seconds})
}

fn session_status(db: &Connection) -> Result<Value> {
    let mut active = db.prepare(
        "SELECT step_type,metadata FROM steps WHERE status IN (1,2,8,9,11) ORDER BY idx DESC LIMIT 5"
    )?;
    let mut rows = active.query([])?;
    let mut running = false;
    let mut compacting = false;
    let mut start = None;
    while let Some(r) = rows.next()? {
        running = true;
        compacting |= r.get::<_, i64>(0)? == 23;
        if let ValueRef::Blob(bytes) = r.get_ref(1)? {
            if let Some(s) = proto::step_start(bytes) {
                start = Some(start.unwrap_or(0).max(s));
            }
        }
    }
    if running {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let elapsed = start.map_or(0, |s| now.saturating_sub(s));
        let waiting = elapsed >= 60;
        let kind = if compacting {
            "compacting"
        } else if waiting {
            "slow"
        } else {
            "active"
        };
        return Ok(status(
            if waiting { "waiting" } else { "running" },
            kind,
            elapsed,
        ));
    }
    static CANCEL: LazyLock<Regex> = LazyLock::new(|| {
        #[expect(
            clippy::expect_used,
            reason = "compile-time constant regex literal"
        )]
        Regex::new(r"(?i)(?-u:\b)(?:cancel(?:led|ed)?|abort(?:ed)?|interrupt(?:ed)?|stopped\s+by\s+user)(?-u:\b)")
            .expect("valid cancel regex")
    });
    let error = db.query_row(
        "SELECT step_type,status,error_details FROM steps WHERE step_type!=14 ORDER BY idx DESC LIMIT 1",
        [], |r| {
            let (nonempty, text) = match r.get_ref(2)? {
                ValueRef::Text(raw) => {
                    let text = String::from_utf8_lossy(raw);
                    (!text.trim().is_empty(), text)
                }
                ValueRef::Blob(raw) => (!raw.is_empty(),String::from_utf8_lossy(&raw[..raw.len().min(256)])),
                _ => (false, "".into())
            };
            let failed = r.get::<_,Option<i64>>(0)? == Some(17) || r.get::<_,Option<i64>>(1)? == Some(4) || nonempty;
            Ok(failed && !CANCEL.is_match(&text))
        }).optional()?.unwrap_or(false);
    Ok(if error {
        status("error", "step_error", 0)
    } else {
        status("ready", "idle", 0)
    })
}

struct Recent {
    id: String,
    sig: Signature,
    at: Instant,
    latest: Value,
    detail: Option<Value>,
}

fn scan_recent(db: &Connection, history: bool) -> Result<(Value, Option<Value>)> {
    let live = session_status(db).unwrap_or_else(|_| status("ready", "idle", 0));
    let mut list =
        db.prepare("SELECT idx,length(data) FROM gen_metadata ORDER BY idx DESC LIMIT 49")?;
    let mut by_id =
        db.prepare("SELECT data FROM gen_metadata WHERE idx=?1 AND length(data)<=?2")?;
    let mut rows = list.query([])?;
    let mut budget = MAX_BLOB;
    let mut samples = Vec::new();
    let mut latest = None;
    let mut partial = false;
    let mut count = 0;
    while let Some(r) = rows.next()? {
        count += 1;
        if count > 48 {
            partial = true;
            break;
        }
        let bytes = r.get::<_, Option<i64>>(1)?.unwrap_or(0);
        if bytes <= 0 {
            continue;
        }
        if bytes > budget {
            partial = true;
            break;
        }
        budget -= bytes;
        let idx: i64 = r.get(0)?;
        let row = by_id.query_row(params![idx, bytes], |r| r.get::<_, Vec<u8>>(0));
        match row.ok().and_then(|data| proto::decode(&data, false).ok()) {
            Some(Some(sample)) => {
                let mut numbers = sample.numbers();
                latest.get_or_insert_with(|| {
                    let mut v = numbers.clone();
                    v["state"] = json!("ready");
                    v
                });
                if !history {
                    break;
                }
                numbers["idx"] = json!(idx);
                samples.push(numbers);
                if samples.len() == 12 {
                    break;
                }
            }
            Some(None) => {}
            None => {
                partial = true;
                break;
            }
        }
    }
    let mut latest =
        latest.unwrap_or_else(|| json!({"state": if partial {"unavailable"} else {"empty"}}));
    latest["sessionStatus"] = live;
    let detail = history.then(|| {
        let mut v = latest.clone();
        samples.reverse();
        v["history"] = Value::Array(samples);
        v["historyPartial"] = json!(partial);
        v
    });
    Ok((latest, detail))
}

struct Summary {
    id: String,
    sig: Signature,
    at: Instant,
    result: Value,
    worker: Option<mpsc::Receiver<Value>>,
}

impl Summary {
    fn poll(&mut self) {
        let Some(worker) = &self.worker else {
            return;
        };
        self.result = match worker.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => json!({"state":"unavailable"}),
        };
        self.worker = None;
        self.at = Instant::now();
    }
}

pub struct Metrics {
    home: PathBuf,
    recent: VecDeque<Recent>,
    summaries: VecDeque<Summary>,
}

impl Metrics {
    pub fn new(home: &Path) -> Self {
        Self {
            home: home.canonicalize().unwrap_or_else(|_| home.to_owned()),
            recent: VecDeque::new(),
            summaries: VecDeque::new(),
        }
    }

    pub fn read(&mut self, id: &str, history: bool) -> Value {
        self.try_read(id, history)
            .unwrap_or_else(|_| json!({"state":"unavailable"}))
    }

    fn try_read(&mut self, id: &str, history: bool) -> Result<Value> {
        let id = id.to_ascii_lowercase();
        let Some(src) = source(&self.home, &id)? else {
            return Ok(json!({"state":"empty"}));
        };
        if let Some(entry) = self.recent.iter().find(|e| e.id == id) {
            let live = entry.latest["sessionStatus"]["state"].as_str();
            let ttl = if matches!(live, Some("running" | "waiting")) {
                2
            } else {
                15
            };
            if entry.sig == src.sig && entry.at.elapsed() < Duration::from_secs(ttl) {
                if !history {
                    return Ok(entry.latest.clone());
                }
                if let Some(v) = &entry.detail {
                    return Ok(v.clone());
                }
            }
        }
        let db = open(&src.path, 80)?;
        let (latest, detail) = scan_recent(&db, history)?;
        let result = detail.as_ref().unwrap_or(&latest).clone();
        self.recent.retain(|e| e.id != id);
        if self.recent.len() == 16 {
            self.recent.pop_front();
        }
        self.recent.push_back(Recent {
            id,
            sig: src.sig,
            at: Instant::now(),
            latest,
            detail,
        });
        Ok(result)
    }

    pub fn summary(&mut self, id: &str, model: &str) -> Value {
        self.try_summary(id, model)
            .unwrap_or_else(|_| json!({"state":"unavailable"}))
    }

    fn try_summary(&mut self, id: &str, model: &str) -> Result<Value> {
        let id = id.to_ascii_lowercase();
        let Some(src) = source(&self.home, &id)? else {
            return Ok(json!({"state":"empty"}));
        };
        for entry in &mut self.summaries {
            entry.poll();
        }
        if let Some(e) = self.summaries.iter().find(|e| e.id == id) {
            if e.worker.is_some()
                || e.at.elapsed() < Duration::from_secs(10)
                || (e.sig == src.sig && e.result["state"] == "ready")
            {
                return Ok(usage::with_cost(e.result.clone(), model));
            }
        }
        let loading = json!({"state":"loading"});
        if self.summaries.iter().filter(|e| e.worker.is_some()).count() >= 2 {
            return Ok(loading);
        }
        let home = self.home.clone();
        let worker_id = id.clone();
        let (tx, rx) = mpsc::channel();
        thread::Builder::new()
            .name("workbench-usage".to_owned())
            .spawn(move || {
                let result = (|| -> Result<Value> {
                    let Some(src) = source(&home, &worker_id)? else {
                        return Ok(json!({"state":"empty"}));
                    };
                    usage::aggregate(&open(&src.path, 180)?)
                })()
                .unwrap_or_else(|_| json!({"state":"unavailable"}));
                let _ = tx.send(result);
            })?;
        self.summaries.retain(|e| e.id != id);
        if self.summaries.len() == 8 {
            if let Some(i) = self.summaries.iter().position(|e| e.worker.is_none()) {
                self.summaries.remove(i);
            }
        }
        self.summaries.push_back(Summary {
            id,
            sig: src.sig,
            at: Instant::now(),
            result: loading.clone(),
            worker: Some(rx),
        });
        Ok(loading)
    }
}

#[cfg(test)]
mod tests;
