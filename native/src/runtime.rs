use crate::{
    assets::{Assets, APPLY, PROBE},
    metrics::Metrics,
    services::Services,
    state::{self, Naming, Preferences, Profile},
    transport::Transport,
};
use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    ffi::OsString,
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::{Duration, Instant},
};

fn verified_executable(app: &Path, runtime: &Path) -> Result<PathBuf> {
    ensure!(
        app.is_absolute() && runtime.is_absolute() && runtime.is_dir(),
        "请使用安装后的工作台入口"
    );
    #[cfg(target_os = "macos")]
    {
        ensure!(app.is_dir(), "找不到官方 Antigravity.app");
        let signature=Command::new("/usr/bin/codesign").args(["--verify","--strict","-R=anchor apple generic and identifier \"com.google.antigravity\" and certificate leaf[subject.OU] = \"EQHXZ8M8AV\""]).arg(app).output()?;
        ensure!(signature.status.success(), "官方应用签名校验失败");
        let executable = app.canonicalize()?.join("Contents/MacOS/Antigravity");
        ensure!(executable.is_file(), "官方应用缺少可执行文件");
        let listing = Command::new("/bin/ps")
            .args(["-ax", "-o", "comm="])
            .output()?;
        ensure!(listing.status.success(), "无法确认官方应用是否已经运行");
        ensure!(
            !String::from_utf8_lossy(&listing.stdout)
                .lines()
                .any(|s| Path::new(s.trim()) == executable),
            "请先正常退出正在运行的 Antigravity"
        );
        Ok(executable)
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let script = runtime.join("windows.ps1");
        let text = std::fs::read_to_string(&script).context("缺少已安装的 Windows 校验入口")?;
        ensure!(
            text.replace("\r\n", "\n")
                == include_str!("../../scripts/windows.ps1").replace("\r\n", "\n"),
            "Windows 校验入口与运行时版本不一致，请重新安装"
        );
        let system = std::env::var_os("SystemRoot").context("无法找到 Windows 系统目录")?;
        let powershell = Path::new(&system).join("System32/WindowsPowerShell/v1.0/powershell.exe");
        let verified = Command::new(&powershell)
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
            ])
            .arg(&script)
            .args(["VerifyApp", "-AppPath"])
            .arg(app)
            .creation_flags(0x08000000)
            .output()?;
        ensure!(
            verified.status.success(),
            "官方 Windows 应用签名或版本校验失败"
        );
        let absent=Command::new(&powershell).args(["-NoProfile","-NonInteractive","-Command","$ErrorActionPreference='Stop'; if (Get-Process -Name Antigravity -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $env:TALOS_AGW_CHECK_APP }) { exit 1 }; exit 0"]).env("TALOS_AGW_CHECK_APP",app).creation_flags(0x08000000).status()?;
        ensure!(absent.success(), "请先正常退出正在运行的 Antigravity");
        Ok(app.to_path_buf())
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        bail!("此启动器支持 macOS 和 Windows")
    }
}

fn local_window(raw: &str) -> bool {
    url::Url::parse(raw).is_ok_and(|u| {
        matches!(u.scheme(), "https" | "http")
            && u.host_str() == Some("127.0.0.1")
            && u.port().is_some()
            && u.username().is_empty()
            && u.password().is_none()
    })
}
fn evaluate(pipe: &mut Transport, session: &str, url: &str, body: &str) -> Result<Value> {
    ensure!(!crate::shutdown::requested(), "工作台正在退出");
    ensure!(local_window(url), "窗口来源无效");
    let expression=format!("(() => {{ if (location.href !== {} || window !== window.top || !document.body || typeof window.electronNative?.getZoomLevel !== 'function' || typeof window.electronNative?.setTitleBarOverlay !== 'function') return null; {body}\n}})()",json!(url));
    let result = pipe.request(
        "Runtime.evaluate",
        json!({"expression":expression,"returnByValue":true,"silent":true}),
        Some(session),
    )?;
    if !result["exceptionDetails"].is_null() {
        bail!("页面组件执行失败");
    }
    Ok(result["result"]["value"].clone())
}

#[derive(Default)]
struct Window {
    session: String,
    url: String,
    had_profile: bool,
    last_profile: Option<Value>,
    assets_version: u64,
    models: Value,
}
struct Workbench {
    pipe: Transport,
    windows: HashMap<String, Window>,
    discovery: bool,
    assets: Assets,
    version: u64,
    prefs: Preferences,
    profile: Profile,
    naming: Naming,
    metrics: Metrics,
    services: Services,
    status_path: PathBuf,
    previous: Value,
}
fn current_id(v: &Value) -> &str {
    v.as_str().filter(|s| state::valid_id(s)).unwrap_or("")
}
impl Workbench {
    fn status(&mut self, phase: &str, details: Value) {
        let mut item = json!({"phase":phase,"appPid":self.pipe.pid(),"pages":0,"labelsFound":0,"examples":[],"panel":{},"naming":null,"appearance":null});
        if let Some(values) = details.as_object() {
            for (k, v) in values {
                item[k] = v.clone();
            }
        }
        if self.previous != item {
            let previous = item.clone();
            item["updatedAt"] =
                json!(chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true));
            // 诊断文件可能被查阅工具暂时锁住；下一轮重试，保持桌面会话运行。
            if state::write_private(&self.status_path, item.to_string().as_bytes()).is_ok() {
                self.previous = previous;
            }
        }
    }
    fn naming(&mut self, window: &Window, v: &Value) -> Result<()> {
        if let Some(retired) = v["retired"].as_array() {
            for id in retired.iter().filter_map(Value::as_str) {
                self.naming.forget(id);
            }
        }
        let active = current_id(&v["activeId"]);
        if v["currentTracked"] == true {
            if let Some(title) = v["baseline"].as_str() {
                self.naming.observe(active, title);
            }
        }
        if v["phase"] == "check-creation" {
            let birth = self.naming.birth(v, &window.session);
            let id = current_id(&v["id"]);
            if !birth.is_null() && !id.is_empty() {
                let cmd = format!(
                    "window.__agNewChatNames?.admit({},{birth}); return true;",
                    json!(id)
                );
                if evaluate(&mut self.pipe, &window.session, &window.url, &cmd)? == true
                    && birth.is_number()
                {
                    self.naming
                        .remember(id, &birth, v["first"].as_str().unwrap_or(""));
                }
            }
        } else if !active.is_empty() && v["currentTracked"] != true {
            if let Some(receipt) = self.naming.receipt(active).cloned() {
                let e = evaluate(
                    &mut self.pipe,
                    &window.session,
                    &window.url,
                    &format!(
                        "return window.__agNewChatNames?.evidence({});",
                        json!(active)
                    ),
                )?;
                if let (Some(old), Some(first)) = (e["old"].as_str(), e["first"].as_str()) {
                    if receipt["titleHash"] == state::digest(old)
                        && receipt["firstHash"] == state::digest(first)
                    {
                        let args = json!([active, receipt["birth"], old, first]);
                        if evaluate(
                            &mut self.pipe,
                            &window.session,
                            &window.url,
                            &format!("return window.__agNewChatNames?.resume(...{args});"),
                        )? == true
                        {
                            self.naming.claim(active, &window.session);
                        }
                    } else {
                        self.naming.forget(active);
                    }
                }
            }
        }
        Ok(())
    }
    fn render(&mut self, w: &mut Window, models: &Value) -> Result<Value> {
        let inspect = evaluate(
            &mut self.pipe,
            &w.session,
            &w.url,
            &format!("const inspectOnly=true; {PROBE}"),
        )?;
        if inspect.is_null() {
            return Ok(Value::Null);
        }
        if inspect["missing"]
            .as_array()
            .is_some_and(|missing| !missing.is_empty())
        {
            let mount = self.assets.mount(
                &inspect["missing"],
                &self.prefs,
                &self.profile.context(),
                models,
            );
            evaluate(&mut self.pipe, &w.session, &w.url, &mount)?;
            w.last_profile = None;
        }
        let snapshot = evaluate(
            &mut self.pipe,
            &w.session,
            &w.url,
            &format!("const inspectOnly=false; {PROBE}"),
        )?;
        if snapshot.is_null() {
            return Ok(Value::Null);
        }
        let appearance = &snapshot["appearance"];
        if appearance["account"]["source"] == "settings-profile" || w.had_profile {
            let evidence = evaluate(
                &mut self.pipe,
                &w.session,
                &w.url,
                "return window.__agLocalAppearance?.takeProfile() ?? null;",
            )?;
            if !evidence.is_null() {
                self.profile.record(&evidence);
            }
        }
        w.had_profile = appearance["account"]["known"] == true;
        let args = self.prefs.reconcile(appearance);
        let ctx = self.profile.context();
        let profile_changed = w.last_profile.as_ref() != Some(&ctx);
        self.naming(w, &snapshot["naming"])?;
        let panel = &snapshot["panel"];
        let id = current_id(&panel["id"]);
        let visible = panel["pageVisible"] == true && panel["mounted"] == true;
        let history = panel["open"] == true
            && (panel["tab"] == "overview"
                || (panel["tab"].is_null() && panel["showUsage"] != true));
        let mut data = self.metrics.read(id, history);
        if !id.is_empty()
            && panel["open"] == true
            && visible
            && (panel["tab"] == "usage" || panel["showUsage"] == true)
        {
            data["usage"] = self
                .metrics
                .summary(id, panel["modelName"].as_str().unwrap_or(""));
        }
        let mut secondary = json!({});
        if let Some(ids) = panel["secondaryIds"].as_array() {
            for other in ids
                .iter()
                .take(4)
                .map(current_id)
                .filter(|s| !s.is_empty() && *s != id)
            {
                secondary[other] = self.metrics.read(other, false);
            }
        }
        self.services.observe(
            id,
            &data["sessionStatus"],
            self.prefs.get("notify") == "on",
            visible,
            self.prefs.get("lang"),
        );
        let quota_intent = &snapshot["quotaIntent"];
        let quota = self.services.quota(
            self.prefs.get("quota") == "on",
            visible,
            quota_intent["requested"].as_str(),
            quota_intent["clear"] == true,
        );
        let update = json!({"prefsArgs":args,"lang":self.prefs.get("lang"),"profile":if profile_changed{Some(&ctx)}else{None},"id":panel["id"],"data":data,"secondary":secondary,
            "quota":if !cfg!(windows)&&visible{Some(quota)}else{None},"overrides":if w.assets_version!=self.version{Some(self.assets.overrides())}else{None},
            "models":if w.models!=*models && models.as_array().is_some_and(|v|v.len()>=2){Some(models)}else{None}});
        let result = evaluate(
            &mut self.pipe,
            &w.session,
            &w.url,
            &format!(
                "const update=JSON.parse({}); {APPLY}",
                json!(update.to_string())
            ),
        )?;
        if !result.is_null() {
            w.last_profile = Some(ctx);
            w.assets_version = self.version;
            w.models = models.clone();
        }
        // 诊断文件只包含枚举、计数、布尔值和白名单界面标签。
        let rendered_theme = snapshot["renderedTheme"]
            .as_str()
            .filter(|mode| matches!(*mode, "google" | "claude" | "codex"));
        let mut appearance_summary =
            json!({"styleMounted":snapshot["styleMounted"]==true,"renderedTheme":rendered_theme});
        for key in [
            "mode",
            "lang",
            "quota",
            "font",
            "width",
            "send",
            "notify",
            "picker",
            "settingsInjected",
        ] {
            let val = &appearance[key];
            if val.is_boolean()
                || val.as_str().is_some_and(|s| {
                    s.len() <= 20 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                })
            {
                appearance_summary[key] = val.clone();
            }
        }
        let name = &snapshot["naming"];
        Ok(
            json!({"applied":snapshot["applied"],"labelCount":snapshot["labelCount"],"labels":snapshot["labels"],"panel":result,"appearance":if appearance.is_object(){Some(appearance_summary)}else{None},
            "naming":{"phase":name["phase"],"handled":name["handled"],"awaiting":name["awaiting"],"hasRoute":name["hasRoute"],"hasFirst":name["hasFirst"],"listedBefore":name["listedBefore"]}}),
        )
    }
    fn poll(&mut self) -> Result<()> {
        if !self.discovery {
            self.discovery = self
                .pipe
                .request("Target.setDiscoverTargets", json!({"discover":true}), None)
                .is_ok();
        }
        let list = self.pipe.request("Target.getTargets", json!({}), None)?;
        let infos = list["targetInfos"]
            .as_array()
            .context("应用未返回窗口列表")?;
        let pages: Vec<_> = infos
            .iter()
            .filter_map(|v| {
                Some((
                    v["targetId"].as_str()?,
                    v["url"].as_str()?,
                    v["type"].as_str()?,
                ))
            })
            .filter(|(_, u, t)| *t == "page" && local_window(u))
            .collect();
        let old: Vec<_> = self
            .windows
            .keys()
            .filter(|key| !pages.iter().any(|(id, _, _)| *id == key.as_str()))
            .cloned()
            .collect();
        for id in old {
            if let Some(w) = self.windows.remove(&id) {
                let _ = self.pipe.request(
                    "Target.detachFromTarget",
                    json!({"sessionId":w.session}),
                    None,
                );
            }
        }
        if self.assets.refresh() {
            self.version = self.version.wrapping_add(1);
        }
        let models = self.services.models();
        let mut labels = HashSet::new();
        let mut labels_found = 0;
        let mut panel = Value::Null;
        let mut appearance = Value::Null;
        let mut naming = Value::Null;
        for &(id, url, _) in &pages {
            if crate::shutdown::requested() {
                break;
            }
            let mut w = if let Some(mut old) = self.windows.remove(id) {
                if old.url != url {
                    old = Window {
                        session: old.session,
                        ..Default::default()
                    };
                }
                old
            } else {
                let attached = self.pipe.request(
                    "Target.attachToTarget",
                    json!({"targetId":id,"flatten":true}),
                    None,
                );
                let Some(session) = attached
                    .ok()
                    .and_then(|r| r["sessionId"].as_str().map(String::from))
                else {
                    continue;
                };
                let _ = self.pipe.request(
                    "Runtime.addBinding",
                    json!({"name":"__agLocalAppearanceChanged"}),
                    Some(&session),
                );
                Window {
                    session,
                    ..Default::default()
                }
            };
            w.url = url.into();
            if let Ok(snapshot) = self.render(&mut w, &models) {
                if snapshot["applied"] == true {
                    labels_found += snapshot["labelCount"].as_u64().unwrap_or(0).min(100);
                    if let Some(items) = snapshot["labels"].as_array() {
                        labels.extend(
                            items
                                .iter()
                                .take(100)
                                .filter_map(Value::as_str)
                                .map(str::to_owned),
                        );
                    }
                }
                let candidate = &snapshot["panel"];
                if panel.is_null()
                    || candidate["mounted"] == true
                        && (panel["mounted"] != true || candidate["open"] == true)
                {
                    panel = candidate.clone();
                }
                if appearance.is_null() {
                    appearance = snapshot["appearance"].clone();
                }
                if naming.is_null() || naming["phase"] == "watching" {
                    naming = snapshot["naming"].clone();
                }
            }
            self.windows.insert(id.into(), w);
        }
        let examples: Vec<_> = [
            "系统设置",
            "设置",
            "新建对话",
            "项目管理",
            "对话管理",
            "常规设置",
            "知识工作",
            "权限",
            "取消",
            "插件",
            "新建项目",
            "打开项目",
            "归档",
            "历史记录",
            "收件箱",
            "搜索",
            "新对话",
            "自定义",
            "工作区",
            "快捷键",
            "打开文件夹",
            "软件工程",
            "对话",
            "项目",
            "新建会话",
            "开始使用",
            "下一步",
            "继续",
            "跳过",
        ]
        .iter()
        .filter(|s| labels.contains(**s))
        .take(6)
        .collect();
        self.status(if labels_found == 0 {"checking"}else{"localized"},json!({"pages":pages.len(),"labelsFound":labels_found,"examples":examples,"panel":if panel.is_null(){json!({"mounted":false})}else{panel},"appearance":appearance,"naming":naming}));
        Ok(())
    }
    fn run(mut self) -> Result<u8> {
        self.status("starting", Value::Null);
        let mut due = Instant::now();
        loop {
            if crate::shutdown::requested() {
                self.status("terminated", Value::Null);
                return Ok(0);
            }
            if let Some(code) = self.pipe.try_exit()? {
                self.status(if code == 0 { "closed" } else { "app-failed" }, Value::Null);
                return Ok(if code == 0 { 0 } else { 1 });
            }
            for event in self.pipe.drain_events() {
                let relevant = match event["method"].as_str() {
                    Some("Target.detachedFromTarget") => {
                        if let Some(s) = event["params"]["sessionId"].as_str() {
                            self.windows.retain(|_, w| w.session != s);
                        }
                        true
                    }
                    Some("Target.targetCreated" | "Target.targetInfoChanged") => {
                        let info = &event["params"]["targetInfo"];
                        info["type"] == "page" && info["url"].as_str().is_some_and(local_window)
                    }
                    Some("Runtime.bindingCalled") => {
                        event["params"]["name"] == "__agLocalAppearanceChanged"
                            && self
                                .windows
                                .values()
                                .any(|w| event["sessionId"] == w.session)
                    }
                    _ => false,
                };
                if relevant {
                    due = due.min(Instant::now() + Duration::from_millis(100));
                }
            }
            if Instant::now() >= due {
                if self.poll().is_err() {
                    self.status("connection-unavailable", Value::Null);
                }
                due = Instant::now() + Duration::from_millis(1500);
            }
            thread::sleep(Duration::from_millis(70));
        }
    }
}
pub fn run(mut args: impl Iterator<Item = OsString>) -> Result<u8> {
    let cmd = args.next();
    if cmd.as_deref() == Some(std::ffi::OsStr::new("--version")) {
        println!("talos-agw {}", env!("CARGO_PKG_VERSION"));
        return Ok(0);
    }
    ensure!(
        cmd.as_deref() == Some(std::ffi::OsStr::new("run")),
        "用法：talos-agw run --app <官方应用> --runtime <工作台目录>"
    );
    let (mut app, mut runtime) = (None, None);
    while let Some(key) = args.next() {
        let value = PathBuf::from(args.next().context("缺少路径参数")?);
        match key.to_str() {
            Some("--app") if app.is_none() => app = Some(value),
            Some("--runtime") if runtime.is_none() => runtime = Some(value),
            _ => bail!("无法识别的启动参数"),
        }
    }
    let (app, runtime) = (
        app.context("缺少 --app")?,
        runtime.context("缺少 --runtime")?,
    );
    crate::shutdown::install()?;
    let exe = verified_executable(&app, &runtime)?;
    let home = state::home()?;
    let cache = state::cache_dir(&home);
    #[cfg(windows)]
    {
        let root = cache
            .parent()
            .context("工作台目录无效")?
            .symlink_metadata()?;
        ensure!(root.is_dir() && state::owned(&root), "工作台目录无效");
    }
    state::private_dir(&cache)?;
    let prefs = Preferences::load(&home);
    let profile = Profile::load(&home, &cache);
    let naming = Naming::load(&home, &cache);
    let assets = Assets::new(&runtime);
    let metrics = Metrics::new(&home);
    let pipe = Transport::launch(&exe)?;
    let services = Services::new(&home, &cache, &runtime);
    Workbench {
        pipe,
        windows: Default::default(),
        discovery: false,
        assets,
        version: 1,
        prefs,
        profile,
        naming,
        metrics,
        services,
        status_path: cache.join("status.json"),
        previous: Value::Null,
    }
    .run()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_expected_loopback_origins() {
        assert!(local_window("https://127.0.0.1:9876/home"));
        assert!(local_window("http://127.0.0.1:5000/home"));
        for bad in [
            "https://example.com:9880/",
            "http://example.com:5000/",
            "https://127.0.0.1/",
            "http://127.0.0.1/",
            "ftp://127.0.0.1:5000",
            "https://someone@127.0.0.1:5000",
            "https://127.0.0.1.example:9876",
        ] {
            assert!(!local_window(bad));
        }
    }
}
