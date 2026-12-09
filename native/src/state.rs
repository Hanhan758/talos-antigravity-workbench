use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub fn owned(m: &fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // SAFETY: POSIX geteuid(2) 总是成功且无内存安全前置条件。
        let euid = unsafe { libc::geteuid() };
        !m.is_symlink() && m.uid() == euid
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        m.file_attributes() & 0x400 == 0
    }
}
fn private(m: &fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        owned(m) && m.mode() & 0o077 == 0
    }
    #[cfg(windows)]
    {
        owned(m)
    }
}
pub fn private_dir(dir: &Path) -> Result<()> {
    if !dir.exists() {
        let mut opts = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            opts.mode(0o700);
        }
        opts.recursive(true).create(dir)?;
    }
    let stat = dir.symlink_metadata()?;
    ensure!(
        stat.is_dir() && private(&stat),
        "工作台目录不属于当前用户或权限过宽"
    );
    Ok(())
}
pub fn read_file(path: &Path, max: u64, require_private: bool) -> Option<String> {
    let dir = path.parent()?.symlink_metadata().ok()?;
    let check = |m: &fs::Metadata| {
        if require_private {
            private(m)
        } else {
            owned(m)
        }
    };
    let st = path.symlink_metadata().ok()?;
    if !dir.is_dir() || !check(&dir) || !st.is_file() || !check(&st) || st.len() > max {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(max + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() as u64 <= max)
        .then(|| String::from_utf8(bytes).ok())
        .flatten()
}
pub fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    let dir = path.parent().context("文件没有父目录")?;
    private_dir(dir)?;
    if let Ok(st) = path.symlink_metadata() {
        ensure!(st.is_file() && private(&st), "已有文件不属于当前用户");
    }
    let mut staged = tempfile::NamedTempFile::new_in(dir)?;
    staged.write_all(bytes)?;
    staged.persist(path)?;
    Ok(())
}
pub fn valid_id(text: &str) -> bool {
    text.len() == 36
        && [8, 13, 18, 23].iter().all(|i| text.as_bytes()[*i] == b'-')
        && uuid::Uuid::parse_str(text).is_ok()
}
pub fn home() -> Result<PathBuf> {
    std::env::home_dir()
        .filter(|p| p.is_absolute())
        .context("无法确定用户主目录")
}
pub fn appdata(home: &Path, roaming: bool) -> PathBuf {
    let (key, leaf) = if roaming {
        ("APPDATA", "Roaming")
    } else {
        ("LOCALAPPDATA", "Local")
    };
    std::env::var_os(key)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home.join("AppData").join(leaf))
}
pub fn cache_dir(home: &Path) -> PathBuf {
    if cfg!(windows) {
        appdata(home, false).join("talos-antigravity-workbench/cache")
    } else {
        home.join("Library/Caches/antigravity-local-zh")
    }
}

// 字段顺序同时是现有界面 reconcile 的参数顺序。
struct Setting {
    key: &'static str,
    pending: &'static str,
    field: &'static str,
    options: &'static [&'static str],
}
const SETTINGS: [Setting; 13] = [
    Setting {
        key: "WorkspaceAppearance",
        pending: "pending",
        field: "mode",
        options: &["google", "claude", "codex"],
    },
    Setting {
        key: "InterfaceLanguage",
        pending: "pendingLang",
        field: "lang",
        options: &["zh", "en"],
    },
    Setting {
        key: "QuotaEnabled",
        pending: "pendingQuota",
        field: "quota",
        options: &["on", "off"],
    },
    Setting {
        key: "InterfaceFont",
        pending: "pendingFont",
        field: "font",
        options: &["default", "sans", "serif", "mono"],
    },
    Setting {
        key: "ReadingWidth",
        pending: "pendingWidth",
        field: "width",
        options: &["default", "focus", "wide", "full"],
    },
    Setting {
        key: "SendShortcut",
        pending: "pendingSend",
        field: "send",
        options: &["enter", "cmd-enter"],
    },
    Setting {
        key: "NotifyEnabled",
        pending: "pendingNotify",
        field: "notify",
        options: &["on", "off"],
    },
    Setting {
        key: "ModelPicker",
        pending: "pendingPicker",
        field: "picker",
        options: &["codex", "native"],
    },
    Setting {
        key: "OutlineEnabled",
        pending: "pendingOutline",
        field: "outline",
        options: &["on", "off"],
    },
    Setting {
        key: "SnippetsEnabled",
        pending: "pendingSnippets",
        field: "snippets",
        options: &["on", "off"],
    },
    Setting {
        key: "RingsEnabled",
        pending: "pendingRings",
        field: "rings",
        options: &["on", "off"],
    },
    Setting {
        key: "AutoNamingEnabled",
        pending: "pendingNaming",
        field: "naming",
        options: &["on", "off"],
    },
    Setting {
        key: "SnowEffect",
        pending: "pendingSnow",
        field: "snow",
        options: &["on", "off"],
    },
];
pub struct Preferences {
    values: Value,
    #[cfg(windows)]
    dir: PathBuf,
}
impl Preferences {
    pub fn load(_home: &Path) -> Self {
        let mut this = Self {
            values: json!({}),
            #[cfg(windows)]
            dir: appdata(_home, false).join("talos-antigravity-workbench/preferences"),
        };
        for s in &SETTINGS {
            #[cfg(windows)]
            let raw = read_file(&this.dir.join(format!("{}.txt", s.key)), 64, true);
            #[cfg(not(windows))]
            let raw = std::process::Command::new("/usr/bin/defaults")
                .args(["read", "local.antigravity.zh-launcher", s.key])
                .output()
                .ok()
                .filter(|x| x.status.success())
                .and_then(|x| String::from_utf8(x.stdout).ok());
            let value = raw
                .as_deref()
                .map(str::trim)
                .filter(|v| s.options.contains(v))
                .unwrap_or(s.options[0]);
            this.values[s.field] = json!(value);
        }
        this
    }
    pub fn get(&self, field: &str) -> &str {
        self.values[field].as_str().unwrap_or("")
    }
    fn save(&self, s: &Setting, value: &str) -> bool {
        #[cfg(windows)]
        {
            write_private(
                &self.dir.join(format!("{}.txt", s.key)),
                format!("{value}\n").as_bytes(),
            )
            .is_ok()
        }
        #[cfg(not(windows))]
        {
            std::process::Command::new("/usr/bin/defaults")
                .args([
                    "write",
                    "local.antigravity.zh-launcher",
                    s.key,
                    "-string",
                    value,
                ])
                .output()
                .is_ok_and(|x| x.status.success())
        }
    }
    pub fn reconcile(&mut self, view: &Value) -> Vec<Value> {
        let mut args = Vec::new();
        for s in &SETTINGS {
            let change = &view[s.pending];
            let choice = change["id"]
                .as_str()
                .filter(|s| valid_id(s))
                .zip(change[s.field].as_str().filter(|v| s.options.contains(v)));
            let mut failed = false;
            if let Some((_, v)) = choice {
                if self.get(s.field) != v {
                    if self.save(s, v) {
                        self.values[s.field] = json!(v);
                    } else {
                        failed = true;
                    }
                }
            }
            args.extend([
                self.values[s.field].clone(),
                json!(choice.map(|x| x.0)),
                json!(failed),
            ]);
        }
        args
    }
}
pub fn digest(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}
pub struct Naming {
    file: PathBuf,
    directory: PathBuf,
    rows: Vec<Value>,
    started: i64,
    owners: std::collections::HashMap<String, String>,
}
impl Naming {
    pub fn load(home: &Path, cache: &Path) -> Self {
        let file = cache.join("pending-titles.json");
        let mut rows: Vec<Value> = read_file(&file, 65536, true)
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let hash = |v: &Value| {
            v.as_str()
                .is_some_and(|s| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit()))
        };
        rows.retain(|r| {
            r["id"].as_str().is_some_and(valid_id)
                && r["birth"].is_number()
                && hash(&r["firstHash"])
                && (r["titleHash"].is_null() || hash(&r["titleHash"]))
        });
        rows.drain(..rows.len().saturating_sub(64));
        Self {
            file,
            directory: home.join(".gemini/antigravity/conversations"),
            rows,
            started: now(),
            owners: Default::default(),
        }
    }
    fn commit(&self) {
        let _ = write_private(&self.file, self.rows_json().as_bytes());
    }
    fn rows_json(&self) -> String {
        json!(self.rows).to_string()
    }
    pub fn forget(&mut self, id: &str) {
        self.owners.remove(id);
        let old = self.rows.len();
        self.rows.retain(|r| r["id"] != id);
        if old != self.rows.len() {
            self.commit();
        }
    }
    pub fn observe(&mut self, id: &str, title: &str) {
        if !title.is_empty() {
            if let Some(r) = self
                .rows
                .iter_mut()
                .find(|r| r["id"] == id && r["titleHash"].is_null())
            {
                r["titleHash"] = json!(digest(title));
                self.commit();
            }
        }
    }
    pub fn remember(&mut self, id: &str, birth: &Value, first: &str) {
        if !valid_id(id) || first.trim().is_empty() || self.rows.iter().any(|r| r["id"] == id) {
            return;
        }
        if self.rows.len() >= 64 {
            self.rows.remove(0);
        }
        self.rows
            .push(json!({"id":id,"birth":birth,"firstHash":digest(first),"titleHash":null}));
        self.commit();
    }
    pub fn receipt(&self, id: &str) -> Option<&Value> {
        self.rows
            .iter()
            .find(|r| r["id"] == id && r["titleHash"].is_string() && !self.owners.contains_key(id))
    }
    pub fn claim(&mut self, id: &str, owner: &str) {
        self.owners.insert(id.into(), owner.into());
    }
    pub fn birth(&mut self, v: &Value, owner: &str) -> Value {
        let id = v["id"].as_str().unwrap_or("");
        let (Some(since), Some(sent)) = (v["since"].as_f64(), v["sentAt"].as_f64()) else {
            return json!(false);
        };
        let now = now() as f64;
        if !valid_id(id)
            || since < (self.started - 1000) as f64
            || sent < since
            || sent > now + 1000.
            || now - sent > 180000.
            || self.owners.get(id).is_some_and(|s| s != owner)
        {
            return json!(false);
        }
        for dir in self.directory.ancestors().take(3) {
            if dir
                .symlink_metadata()
                .is_ok_and(|m| !m.is_dir() || !owned(&m))
            {
                return json!(false);
            }
        }
        let st = match self.directory.join(format!("{id}.db")).symlink_metadata() {
            Ok(st) => st,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Value::Null,
            Err(_) => return json!(false),
        };
        let birth = st
            .created()
            .ok()
            .and_then(|v| v.duration_since(UNIX_EPOCH).ok())
            .map(|x| x.as_secs_f64() * 1000.);
        if let Some(b) = birth.filter(|b| {
            st.is_file()
                && owned(&st)
                && *b >= self.started as f64
                && *b >= since - 1500.
                && *b <= now + 1000.
        }) {
            self.claim(id, owner);
            json!(b)
        } else {
            json!(false)
        }
    }
}
pub struct Profile {
    cached: Value,
    hint: String,
    disabled: bool,
    file: PathBuf,
    native: PathBuf,
    checked: i64,
    stamp: Option<(SystemTime, u64)>,
}
impl Profile {
    pub fn load(home: &Path, cache: &Path) -> Self {
        let support = if cfg!(windows) {
            appdata(home, true)
        } else {
            home.join("Library/Application Support")
        };
        let dir = if cfg!(windows) {
            cache.to_owned()
        } else {
            support.join("Antigravity 中文启动器")
        };
        let file = dir.join("display-profile.json");
        let cached = read_file(&file, 50000, true)
            .and_then(|x| serde_json::from_str(&x).ok())
            .and_then(|v| Self::validate(&v))
            .unwrap_or(Value::Null);
        Self {
            cached,
            hint: String::new(),
            disabled: false,
            file,
            native: support.join("Antigravity/app_storage.json"),
            checked: 0,
            stamp: None,
        }
    }
    fn email(s: &str) -> bool {
        s.len() <= 254
            && s.split_once('@').is_some_and(|(u, d)| {
                !u.is_empty()
                    && d.contains('.')
                    && !d.contains('@')
                    && !d.starts_with('.')
                    && !d.ends_with('.')
            })
            && !s.chars().any(|c| c.is_whitespace() || c == '<' || c == '>')
    }
    fn validate(v: &Value) -> Option<Value> {
        let name = v["name"].as_str()?.trim();
        let email = v["email"].as_str()?.trim();
        let image = v["photo"].as_str()?;
        if name.is_empty()
            || name.chars().count() > 72
            || name.contains(['<', '>', '\r', '\n'])
            || !Self::email(email)
        {
            return None;
        }
        let safe = image.len() <= 45000
            && image
                .strip_prefix("data:image/png;base64,")
                .is_some_and(|s| {
                    !s.is_empty()
                        && s.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"+/=".contains(&b))
                })
            || image.len() <= 1600
                && url::Url::parse(image).is_ok_and(|u| {
                    u.scheme() == "https"
                        && u.username().is_empty()
                        && u.password().is_none()
                        && u.query().is_none()
                        && u.fragment().is_none()
                        && u.host_str().is_some_and(|h| {
                            h == "googleusercontent.com" || h.ends_with(".googleusercontent.com")
                        })
                });
        Some(json!({"name":name,"email":email,"photo":if safe{image}else{""}}))
    }
    pub fn context(&mut self) -> Value {
        if now() - self.checked > 5000 {
            self.checked = now();
            let stamp = self
                .native
                .symlink_metadata()
                .ok()
                .filter(|m| m.is_file() && owned(m))
                .and_then(|m| Some((m.modified().ok()?, m.len())));
            if stamp != self.stamp {
                let observed = read_file(&self.native, 4 * 1024 * 1024, false)
                    .and_then(|s| serde_json::from_str::<Value>(&s).ok());
                // Windows 的共享锁可能只允许查询元数据；保留下一轮重试机会。
                self.stamp = if observed.is_some() { stamp } else { None };
                let hint = observed
                    .and_then(|v| {
                        v["agy.onboarding.lastLoginUsername"]
                            .as_str()
                            .filter(|v| Self::email(v))
                            .map(|v| v.to_lowercase())
                    })
                    .unwrap_or_default();
                if hint != self.hint {
                    self.disabled = false;
                }
                self.hint = hint;
            }
        }
        let matches = !self.disabled
            && !self.hint.is_empty()
            && self.cached["email"]
                .as_str()
                .is_some_and(|s| s.to_lowercase() == self.hint);
        json!({"hint":if self.disabled{""}else{self.hint.as_str()},"profile":if matches{&self.cached}else{&Value::Null}})
    }
    pub fn record(&mut self, e: &Value) {
        if e["clear"] == true {
            self.disabled = true;
            self.cached = Value::Null;
        } else if let Some(v) = Self::validate(&e["profile"]) {
            self.context();
            if v["email"].as_str().unwrap_or("").to_lowercase() != self.hint {
                return;
            }
            self.cached = v;
            self.disabled = false;
        } else {
            return;
        }
        let _ = write_private(&self.file, self.cached.to_string().as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unreadable_account_snapshot_is_retried() {
        let dir = tempfile::tempdir().unwrap();
        let native = dir.path().join("app_storage.json");
        fs::write(&native, "{").unwrap();
        let mut profile = Profile {
            cached: Value::Null,
            hint: String::new(),
            disabled: false,
            file: dir.path().join("display-profile.json"),
            native: native.clone(),
            checked: 0,
            stamp: None,
        };
        assert_eq!(profile.context()["hint"], "");
        assert!(profile.stamp.is_none());
        fs::write(
            native,
            r#"{"agy.onboarding.lastLoginUsername":"test@example.test"}"#,
        )
        .unwrap();
        profile.checked = 0;
        assert_eq!(profile.context()["hint"], "test@example.test");
        assert!(profile.stamp.is_some());
    }
    #[test]
    fn receipt_compatible_and_no_plain_text() {
        let dir = tempfile::tempdir().unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
        }
        let id = "bad0beef-1111-4000-8000-0123456789ab";
        let mut state = Naming::load(dir.path(), dir.path());
        state.remember(id, &json!(1000), "first message");
        state.observe(id, "Manual title");
        assert!(!fs::read_to_string(&state.file)
            .unwrap()
            .contains("first message"));
        let fresh = Naming::load(dir.path(), dir.path());
        assert_eq!(
            fresh.receipt(id).unwrap()["firstHash"],
            digest("first message")
        );
    }
}
