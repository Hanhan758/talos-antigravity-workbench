use super::proto::{decode, Sample};
use super::MAX_BLOB;
use regex::Regex;
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::sync::LazyLock;

#[derive(Default)]
struct Totals {
    calls: u32,
    input: f64,
    input_n: u32,
    output: f64,
    output_n: u32,
    cache_read: f64,
    cache_n: u32,
    duration: f64,
    timed: u32,
    stream_out: f64,
    stream_sec: f64,
}

impl Totals {
    fn add(&mut self, row: &Sample) {
        self.calls += 1;
        if let Some(n) = row.context {
            self.input += n as f64;
            self.input_n += 1;
        }
        if let Some(n) = row.output {
            self.output += n as f64;
            self.output_n += 1;
        }
        if let (Some(_), Some(n)) = (row.context, row.cache_read) {
            self.cache_read += n as f64;
            self.cache_n += 1;
        }
        if let (Some(first), Some(stream)) = (row.ttft, row.stream) {
            self.duration += first + stream;
            self.timed += 1;
        }
        if let (Some(out), Some(stream)) = (row.output, row.stream.filter(|s| *s > 0.0)) {
            self.stream_out += out as f64;
            self.stream_sec += stream;
        }
    }

    fn json(&self) -> Value {
        json!({"calls":self.calls,"input":self.input,"inputN":self.input_n,"output":self.output,
            "outputN":self.output_n,"cacheRead":self.cache_read,"cacheN":self.cache_n,"duration":self.duration,
            "timed":self.timed,"streamOut":self.stream_out,"streamSec":self.stream_sec})
    }
}

// 整体调用量包括所有已扫描的轮次；页面只返回最近八轮的明细。
pub(super) fn aggregate(db: &Connection) -> anyhow::Result<Value> {
    let mut starts_query = db.prepare("SELECT idx FROM steps WHERE step_type=14 ORDER BY idx")?;
    let starts: Vec<i64> = starts_query
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    let first_recent = starts.len().saturating_sub(8);
    let mut turns: Vec<Totals> = starts[first_recent..]
        .iter()
        .map(|_| Totals::default())
        .collect();
    let mut session = Totals::default();
    let mut budget = 128 * 1024 * 1024i64;
    let mut partial = false;
    let mut unmapped = 0;
    let mut rows_query =
        db.prepare("SELECT idx,length(data) FROM gen_metadata ORDER BY idx DESC LIMIT 16001")?;
    let mut profile =
        db.prepare("SELECT data FROM gen_metadata WHERE idx=?1 AND length(data)=?2")?;
    let mut rows = rows_query.query([])?;
    let mut count = 0;
    while let Some(row) = rows.next()? {
        count += 1;
        let bytes = row.get::<_, Option<i64>>(1)?.unwrap_or(0);
        if count > 16000 || bytes > budget {
            partial = true;
            break;
        }
        if bytes <= 0 {
            continue;
        }
        if bytes > MAX_BLOB {
            partial = true;
            continue;
        }
        budget -= bytes;
        let idx: i64 = row.get(0)?;
        let read = profile.query_row(params![idx, bytes], |r| r.get::<_, Vec<u8>>(0));
        let item = match read.ok().and_then(|data| decode(&data, true).ok()) {
            Some(Some(item)) => item,
            Some(None) => continue,
            None => {
                partial = true;
                continue;
            }
        };
        session.add(&item);
        let index = item
            .step
            .and_then(|s| starts.partition_point(|i| *i <= s as i64).checked_sub(1));
        match index {
            Some(i) if i >= first_recent => turns[i - first_recent].add(&item),
            None => unmapped += 1,
            _ => {}
        }
    }
    let turns: Vec<_> = turns
        .iter()
        .enumerate()
        .rev()
        .map(|(i, turn)| {
            let mut v = turn.json();
            v["number"] = json!(first_recent + i + 1);
            v
        })
        .collect();
    let subagents: i64 = db
        .query_row(
            "SELECT count(*) FROM steps WHERE has_subtrajectory=1",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    Ok(
        json!({"state":"ready","session":session.json(),"turnCount":starts.len(),"turns":turns,
        "unmapped":unmapped,"subagentSteps":subagents,"partial":partial}),
    )
}

struct Rate {
    id: &'static str,
    model: Regex,
    input: f64,
    cache: f64,
    output: f64,
}

static PRICING: LazyLock<Vec<Rate>> = LazyLock::new(|| {
    [
        (
            "gemini-pro",
            r"(?:gemini(?:[\s._-]*(?:2\.5|3(?:\.\d+)?|4))?[\s._-]*(?:pro|neon|carbon|ultra)|(?-u:\b)orchestrator(?-u:\b))",
            1.25,
            0.3125,
            10.0,
        ),
        (
            "gemini-flash-lite",
            r"gemini.*flash[\s._-]*lite",
            0.075,
            0.01875,
            0.3,
        ),
        (
            "gemini-flash",
            r"gemini.*(?:flash|helium|hydrogen)",
            0.15,
            0.0375,
            0.6,
        ),
        ("claude-opus", r"claude.*opus", 15.0, 1.5, 75.0),
        ("claude-sonnet", r"claude.*sonnet", 3.0, 0.3, 15.0),
        ("claude-haiku", r"claude.*haiku", 0.8, 0.08, 4.0),
        ("gpt-5", r"(?-u:\b)gpt[\s._-]*5", 2.5, 0.25, 10.0),
        ("gpt-4o", r"(?-u:\b)gpt[\s._-]*4o", 2.5, 1.25, 10.0),
        ("o-series", r"(?-u:\b)o[134](?:[\s._-]|$)", 2.0, 0.5, 8.0),
    ]
    .into_iter()
    .filter_map(|(id, pattern, input, cache, output)| {
        Some(Rate {
            id,
            model: Regex::new(&format!("(?i){pattern}")).ok()?,
            input,
            cache,
            output,
        })
    })
    .collect()
});

impl Rate {
    fn cost(&self, totals: &Value) -> Value {
        let input = totals["input"].as_f64().unwrap_or(0.0).max(0.0);
        let cache = totals["cacheRead"]
            .as_f64()
            .unwrap_or(0.0)
            .clamp(0.0, input);
        let output = totals["output"].as_f64().unwrap_or(0.0).max(0.0);
        if input == 0.0 && output == 0.0 {
            return Value::Null;
        }
        // 与 JS toFixed(4) 一样，在美元值上做小数位舍入。
        let fixed = |cost: f64| {
            let usd = cost / 1_000_000.0;
            let scaled = usd * 10_000.0;
            // JS 在精确中点向上舍入。mul_add 排除因乘法本身舍入而看似中点的金额。
            if scaled.fract() == 0.5 && usd.mul_add(10_000.0, -scaled) == 0.0 {
                return scaled.ceil() / 10_000.0;
            }
            format!("{usd:.4}").parse::<f64>().unwrap_or(0.0)
        };
        json!({"rateId":self.id,
            "totalUsd":fixed((input-cache)*self.input + cache*self.cache + output*self.output),
            "savedUsd":fixed(cache*(self.input-self.cache).max(0.0))})
    }
}

pub(super) fn with_cost(mut result: Value, model: &str) -> Value {
    if result["state"] == "ready" && !model.is_empty() {
        let rate = PRICING.iter().find(|r| r.model.is_match(model));
        let session = rate.map(|r| r.cost(&result["session"]));
        let turn = rate
            .filter(|_| result["turns"][0]["calls"].as_u64().unwrap_or(0) > 0)
            .map(|r| r.cost(&result["turns"][0]));
        result["cost"] = json!({"session":session, "turn":turn});
    }
    result
}
