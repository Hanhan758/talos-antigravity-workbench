use anyhow::{bail, ensure, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const MAX_SAFE: u64 = (1 << 53) - 1;

#[derive(Clone, Copy)]
enum Field<'a> {
    Number(u64),
    Bytes(&'a [u8]),
}

#[derive(Default)]
struct Fields<'a>(BTreeMap<u32, Field<'a>>);

impl<'a> Fields<'a> {
    fn number(&self, key: u32) -> Option<u64> {
        match self.0.get(&key) {
            Some(Field::Number(n)) => Some(*n),
            _ => None,
        }
    }

    fn bytes(&self, key: u32) -> &'a [u8] {
        match self.0.get(&key) {
            Some(Field::Bytes(b)) => b,
            _ => &[],
        }
    }
}

fn varint(bytes: &mut &[u8]) -> Result<u64> {
    let mut n = 0u64;
    for shift in (0..=63).step_by(7) {
        let (&b, rest) = bytes
            .split_first()
            .ok_or_else(|| anyhow::anyhow!("short varint"))?;
        *bytes = rest;
        ensure!(shift < 63 || b <= 1, "varint overflow");
        n |= u64::from(b & 127) << shift;
        if b & 128 == 0 {
            return Ok(n);
        }
    }
    bail!("unterminated varint")
}

fn packed_max(mut bytes: &[u8]) -> Option<u64> {
    let mut best = None;
    while !bytes.is_empty() {
        let n = varint(&mut bytes).ok()?;
        if n > MAX_SAFE {
            return None;
        }
        best = Some(best.unwrap_or(0).max(n));
    }
    best
}

// 跳过不需要的字段，文本和原始二进制不会进入页面或缓存。
fn fields<'a>(mut bytes: &'a [u8], wanted: &[u32], step_key: Option<u32>) -> Result<Fields<'a>> {
    let mut result = Fields::default();
    while !bytes.is_empty() {
        let tag = varint(&mut bytes)?;
        ensure!((8..=u64::from(u32::MAX)).contains(&tag), "invalid tag");
        let key = (tag >> 3) as u32;
        let wire = tag & 7;
        let value = match wire {
            0 => {
                let n = varint(&mut bytes)?;
                if n > MAX_SAFE {
                    continue;
                }
                Field::Number(n)
            }
            1 | 2 | 5 => {
                let n = match wire {
                    1 => 8,
                    5 => 4,
                    _ => usize::try_from(varint(&mut bytes)?)?,
                };
                ensure!(n <= bytes.len(), "invalid length");
                let (data, rest) = bytes.split_at(n);
                bytes = rest;
                if wire != 2 {
                    continue;
                }
                Field::Bytes(data)
            }
            _ => bail!("unknown wire type"),
        };
        if !wanted.contains(&key) {
            continue;
        }
        if step_key == Some(key) {
            let next = match value {
                Field::Number(n) => Some(n),
                Field::Bytes(b) => packed_max(b),
            };
            if let Some(n) = next {
                result
                    .0
                    .insert(key, Field::Number(result.number(key).unwrap_or(0).max(n)));
            }
        } else {
            result.0.insert(key, value);
        }
    }
    Ok(result)
}

fn duration(bytes: &[u8]) -> Result<Option<f64>> {
    let t = fields(bytes, &[1, 2], None)?;
    let (s, n) = (t.number(1), t.number(2));
    if (s.is_none() && n.is_none()) || n.unwrap_or(0) >= 1_000_000_000 {
        return Ok(None);
    }
    Ok(Some(s.unwrap_or(0) as f64 + n.unwrap_or(0) as f64 / 1e9))
}

pub(super) struct Sample {
    pub step: Option<u64>,
    pub context: Option<u64>,
    pub output: Option<u64>,
    pub cache_read: Option<u64>,
    pub ttft: Option<f64>,
    pub stream: Option<f64>,
    input: Option<u64>,
    cache_write: Option<u64>,
    limit: Option<u64>,
    think: Option<u64>,
    response: Option<u64>,
}

impl Sample {
    pub fn numbers(&self) -> Value {
        let speed = self
            .stream
            .filter(|s| *s > 0.0)
            .and_then(|s| self.output.map(|out| out as f64 / s));
        json!({"context":self.context, "limit":self.limit,"input":self.input,
            "cacheWrite":self.cache_write,"cacheRead":self.cache_read,"output":self.output,
            "think":self.think,"response":self.response,"ttft":self.ttft,"stream":self.stream,"speed":speed})
    }
}

pub(super) fn decode(data: &[u8], with_step: bool) -> Result<Option<Sample>> {
    let top = fields(
        data,
        if with_step { &[1, 2] } else { &[1] },
        with_step.then_some(2),
    )?;
    let chat = fields(top.bytes(1), &[4, 9, 11, 12], None)?;
    let usage = fields(chat.bytes(4), &[2, 3, 4, 5, 9, 10], None)?;
    let input = usage.number(2);
    let output = usage.number(3);
    let cache_write = usage.number(4);
    let cache_read = usage.number(5);
    let context = [input, cache_write, cache_read]
        .into_iter()
        .flatten()
        .reduce(|a, b| a + b);
    if context.unwrap_or(0) == 0 && output.unwrap_or(0) == 0 {
        return Ok(None);
    }
    let cfg = fields(chat.bytes(9), &[10], None)?;
    let limit = fields(cfg.bytes(10), &[4], None)?
        .number(4)
        .filter(|n| *n > 0);
    Ok(Some(Sample {
        step: top.number(2),
        context,
        input,
        limit,
        cache_write,
        cache_read,
        output,
        think: usage.number(9),
        response: usage.number(10),
        ttft: duration(chat.bytes(11))?,
        stream: duration(chat.bytes(12))?,
    }))
}

pub(super) fn step_start(data: &[u8]) -> Option<u64> {
    let top = fields(data, &[1], None).ok()?;
    fields(top.bytes(1), &[1], None)
        .ok()?
        .number(1)
        .filter(|s| *s > 1_500_000_000 && *s < 4_000_000_000)
}
