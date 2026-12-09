use crate::state::{read_file, Preferences};
use regex::{Captures, Regex};
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::LazyLock,
};

pub const PROBE: &str = include_str!("ui/probe.js");
pub const APPLY: &str = include_str!("ui/apply.js");

const APPEARANCE: &str = include_str!("../../src/appearance.js");
const CSS: &str = concat!(
    include_str!("../../src/appearance.css"),
    "\n",
    include_str!("../../src/workspace-layout.css")
);
const LOCALIZATION: &str = include_str!("../../src/localization.js");
const NAMING: &str = concat!(
    include_str!("../../src/title-format.js"),
    ";\n",
    include_str!("../../src/native-rename.js"),
    ";\n",
    include_str!("../../src/title-session.js"),
    ";"
);
const ORDER: [&str; 7] = [
    "appearance",
    "localization",
    "naming",
    "quota",
    "panel",
    "extras",
    "picker",
];
static BASE_DICT: LazyLock<Value> = LazyLock::new(|| {
    #[expect(
        clippy::expect_used,
        reason = "built-in i18n.json is embedded at compile time and verified by tests"
    )]
    serde_json::from_str(include_str!("../../src/i18n.json")).expect("built-in i18n.json")
});
const USER_FILES: [(&str, u64); 3] = [
    ("i18n.override.json", 512 * 1024),
    ("custom.css", 256 * 1024),
    ("snippets.json", 256 * 1024),
];

fn defaults() -> Value {
    json!([
        {"title":"先给结论","text":"请先给核心结论与依据，再展开细节，保持简洁。"},
        {"title":"只读分析不改文件","text":"请先只读分析问题根因并给出方案，暂不修改任何文件。"},
        {"title":"补测试并全量验证","text":"请为本次改动补充单元测试，运行全量测试确认通过后再汇报。"},
        {"title":"生成变更摘要","text":"请按模块总结本次改动清单、验证情况与潜在风险。"}
    ])
}

// 原界面按 UTF-16 单元限制片段长度，截断时保持完整字符。
fn truncate(text: &str, units: usize) -> String {
    let mut size = 0;
    text.chars()
        .take_while(|c| {
            size += c.len_utf16();
            size <= units
        })
        .collect()
}

fn merged([dictionary, css, snippets]: &[Option<String>; 3]) -> Value {
    let mut dict = BASE_DICT.clone();
    if let Some(Value::Object(extra)) = dictionary
        .as_ref()
        .and_then(|s| serde_json::from_str(s).ok())
    {
        for (k, v) in extra {
            if !k.is_empty() && v.is_string() {
                dict[k] = v;
            }
        }
    }
    let mut list = Vec::new();
    if let Some(Value::Array(raw)) = snippets.as_ref().and_then(|s| serde_json::from_str(s).ok()) {
        for item in raw {
            let Some(title) = item["title"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let Some(text) = item["text"].as_str().filter(|s| !s.trim().is_empty()) else {
                continue;
            };
            list.push(json!({"title":truncate(title,48),"text":truncate(text,4000)}));
            if list.len() == 60 {
                break;
            }
        }
    }
    json!({"dict":dict,"css":css.as_deref().unwrap_or(""),"snippets":if list.is_empty(){defaults()} else {Value::Array(list)}})
}

// 只扫描原模板。用户词典、CSS、片段或账号字段中形似占位符的文本不再进入替换。
fn render(template: &str, replacement: impl Fn(&str) -> String) -> String {
    static TOKEN: LazyLock<Regex> = LazyLock::new(|| {
        #[expect(
            clippy::expect_used,
            reason = "compile-time constant regex literal"
        )]
        Regex::new(r"__AG_[A-Z0-9_]+__").expect("valid token regex")
    });
    TOKEN
        .replace_all(template, |cap: &Captures| replacement(&cap[0]))
        .into_owned()
}

pub struct Assets {
    user: PathBuf,
    raw: [Option<String>; 3],
    values: Value,
}

impl Assets {
    pub fn new(runtime: &Path) -> Self {
        let user = runtime.parent().unwrap_or(runtime).join("user");
        let raw = USER_FILES.map(|(name, limit)| read_file(&user.join(name), limit, false));
        let values = merged(&raw);
        Self { user, raw, values }
    }

    pub fn refresh(&mut self) -> bool {
        let next = USER_FILES.map(|(name, limit)| read_file(&self.user.join(name), limit, false));
        if next == self.raw {
            return false;
        }
        let values = merged(&next);
        self.raw = next;
        if values == self.values {
            return false;
        }
        self.values = values;
        true
    }

    pub fn overrides(&self) -> Value {
        self.values.clone()
    }

    pub fn mount(
        &self,
        missing: &Value,
        prefs: &Preferences,
        ctx: &Value,
        models: &Value,
    ) -> String {
        let mut body = String::new();
        let Some(missing) = missing.as_array() else {
            return "return false;".to_owned();
        };
        let token = |name: &str| -> String {
            match name {
                "__AG_WORKSPACE_LAYOUT__" => include_str!("../../src/workspace-layout.js")
                    .trim()
                    .to_owned(),
                "__AG_ACCOUNT_FOOTER__" => include_str!("../../src/account-footer.js")
                    .trim()
                    .to_owned(),
                "__AG_APPEARANCE_CSS__" => json!(CSS).to_string(),
                "__AG_I18N_DICT__" => {
                    format!("JSON.parse({})", json!(self.values["dict"].to_string()))
                }
                "__AG_CUSTOM_CSS__" => self.values["css"].to_string(),
                "__AG_INITIAL_SNIPPETS__" => self.values["snippets"].to_string(),
                "__AG_INITIAL_APPEARANCE__" => json!(prefs.get("mode")).to_string(),
                "__AG_INITIAL_LANG__" => json!(prefs.get("lang")).to_string(),
                "__AG_INITIAL_QUOTA__" if cfg!(windows) => json!("native-settings").to_string(),
                "__AG_INITIAL_QUOTA__" => json!(prefs.get("quota")).to_string(),
                "__AG_INITIAL_FONT__" => json!(prefs.get("font")).to_string(),
                "__AG_INITIAL_WIDTH__" => json!(prefs.get("width")).to_string(),
                "__AG_INITIAL_SEND__" | "__AG_INITIAL_SEND_SHORTCUT__" => {
                    json!(prefs.get("send")).to_string()
                }
                "__AG_INITIAL_NOTIFY__" => json!(prefs.get("notify")).to_string(),
                "__AG_INITIAL_PICKER__" | "__AG_INITIAL_MODEL_PICKER__" => {
                    json!(prefs.get("picker")).to_string()
                }
                "__AG_INITIAL_OUTLINE__" => json!(prefs.get("outline")).to_string(),
                "__AG_INITIAL_SNIPPETS_ENABLED__" => json!(prefs.get("snippets")).to_string(),
                "__AG_INITIAL_RINGS__" => json!(prefs.get("rings")).to_string(),
                "__AG_INITIAL_NAMING__" => json!(prefs.get("naming")).to_string(),
                "__AG_INITIAL_SNOW__" => json!(prefs.get("snow")).to_string(),
                "__AG_ACCOUNT_CONTEXT__" => ctx.to_string(),
                "__AG_CLI_QUOTA_AVAILABLE__" => (!cfg!(windows)).to_string(),
                "__AG_INITIAL_CLI_MODELS__" => models.to_string(),
                _ => {
                    debug_assert!(false, "unknown built-in template token {name}");
                    name.to_owned()
                }
            }
        };
        for part in ORDER {
            if !missing.iter().any(|v| v.as_str() == Some(part)) {
                continue;
            }
            let template = match part {
                "appearance" => APPEARANCE,
                "localization" => LOCALIZATION,
                "naming" => NAMING,
                "quota" => include_str!("../../src/quota.js"),
                "panel" => include_str!("../../src/panel.js"),
                "extras" => include_str!("../../src/workbench-extras.js"),
                "picker" => include_str!("../../src/model-picker.js"),
                _ => unreachable!(),
            };
            body.push_str("try {\n");
            body.push_str(&render(template, token));
            body.push_str("\n} catch {}\n");
        }
        body.push_str("return true;");
        body
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn preserves_literal_tokens_and_validates_hot_reloads() {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("user");
        fs::create_dir(&dir).unwrap();
        let mut a = Assets::new(&t.path().join("runtime"));
        assert!(!a.refresh());
        fs::write(dir.join("custom.css"), "/* __AG_INITIAL_LANG__ */").unwrap();
        fs::write(
            dir.join("i18n.override.json"),
            r#"{"_":"__AG_I18N_DICT__", "Bad":4, "__proto__":"valid"}"#,
        )
        .unwrap();
        fs::write(
            dir.join("snippets.json"),
            r#"[{},{"title":" home ","text":"  keep  " }]"#,
        )
        .unwrap();
        assert!(a.refresh());
        let v = a.overrides();
        assert_eq!(v["snippets"], json!([{"title":"home","text":"  keep  "}]));
        assert_eq!(v["dict"]["__proto__"], "valid");
        assert_eq!(v["dict"]["_"], "__AG_I18N_DICT__");
        let prefs = Preferences::load(t.path());
        let body = a.mount(
            &json!(["appearance", "localization"]),
            &prefs,
            &json!({}),
            &json!([]),
        );
        assert!(body.contains("/* __AG_INITIAL_LANG__ */"));
        assert!(body.contains(r#"\"_\":\"__AG_I18N_DICT__\""#));
        assert!(!body.contains("__AG_WORKSPACE_LAYOUT__"));
        fs::write(dir.join("i18n.override.json"), "{").unwrap();
        fs::write(dir.join("custom.css"), vec![b' '; 256 * 1024 + 1]).unwrap();
        assert!(a.refresh());
        assert_eq!(a.overrides()["dict"], *BASE_DICT);
        assert_eq!(a.overrides()["css"], "");
        assert!(!a.refresh());
    }
}
