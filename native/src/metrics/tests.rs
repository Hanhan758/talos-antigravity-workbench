use super::*;
use tempfile::TempDir;

const ID: &str = "a0a1a2a3-a4a5-4a67-8a69-a1b2c3d4e5f6";

fn var(mut n: u64) -> Vec<u8> {
    let mut b = Vec::new();
    while n >= 128 {
        b.push(n as u8 | 0x80);
        n >>= 7;
    }
    b.push(n as u8);
    b
}

fn int(key: u8, n: u64) -> Vec<u8> {
    [vec![key * 8], var(n)].concat()
}
fn blob(key: u8, data: Vec<u8>) -> Vec<u8> {
    [vec![key * 8 + 2], var(data.len() as u64), data].concat()
}
fn sample(step: u64) -> Vec<u8> {
    let counts = [int(2, 1000), int(3, 200), int(5, 400)].concat();
    let chat = [blob(4, counts), blob(11, int(1, 2)), blob(12, int(1, 2))].concat();
    [blob(1, chat), blob(2, [var(0), var(step)].concat())].concat()
}

struct Fixture {
    home: TempDir,
    file: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join(".gemini/antigravity/conversations");
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join(format!("{ID}.db"));
        let db = Connection::open(&file).unwrap();
        db.execute_batch("CREATE TABLE steps(idx INTEGER PRIMARY KEY,step_type INTEGER,status INTEGER,metadata BLOB,error_details BLOB,has_subtrajectory INTEGER);
            CREATE TABLE gen_metadata(idx INTEGER PRIMARY KEY,data BLOB);
            INSERT INTO steps VALUES(0,14,3,NULL,NULL,0),(8,14,3,NULL,NULL,0),(9,132,3,NULL,NULL,1);").unwrap();
        for (idx, step) in [(1, 3), (2, 10)] {
            db.execute(
                "INSERT INTO gen_metadata VALUES(?,?)",
                params![idx, sample(step)],
            )
            .unwrap();
        }
        Self { home, file }
    }

    fn metrics(&self) -> Metrics {
        Metrics::new(self.home.path())
    }
}

#[test]
fn recent_history_and_async_summary_match_existing_payload() {
    let f = Fixture::new();
    let mut m = f.metrics();
    let v = m.read(&ID.to_uppercase(), true);
    assert_eq!(v["state"], "ready");
    assert_eq!(v["context"], 1400);
    assert_eq!(v["limit"], Value::Null);
    assert_eq!(v["speed"].as_f64(), Some(100.0));
    assert_eq!(v["history"][0]["idx"], 1);
    assert_eq!(v["history"][1]["idx"], 2);
    assert!(v["history"][1].get("state").is_none());
    assert_eq!(
        v["sessionStatus"],
        json!({"state":"ready","kind":"idle","elapsedSec":0})
    );
    assert!(m.read(ID, false).get("history").is_none());
    assert_eq!(m.summary(ID, "Gemini 4 Neon")["state"], "loading");
    let until = Instant::now() + Duration::from_secs(4);
    let s = loop {
        let v = m.summary(ID, "Gemini 4 Neon");
        if v["state"] != "loading" {
            break v;
        }
        assert!(Instant::now() < until);
        thread::sleep(Duration::from_millis(5));
    };
    assert_eq!(s["state"], "ready");
    assert_eq!(s["session"]["calls"], 2);
    assert_eq!(s["session"]["input"].as_f64(), Some(2800.0));
    assert_eq!(s["session"]["duration"].as_f64(), Some(8.0));
    assert_eq!(s["turnCount"], 2);
    assert_eq!(s["turns"][0]["number"], 2);
    assert_eq!(s["turns"][0]["calls"], 1);
    assert_eq!(s["subagentSteps"], 1);
    assert_eq!(s["partial"], false);
    assert_eq!(
        s["cost"]["session"],
        json!({"rateId":"gemini-pro","totalUsd":0.0067,"savedUsd":0.0008})
    );
    assert_eq!(
        m.summary(ID, "Unknown")["cost"],
        json!({"session":null,"turn":null})
    );
}

#[test]
fn errors_budgets_and_invalid_id() {
    let f = Fixture::new();
    let mut m = f.metrics();
    assert_eq!(m.read("../foreign", true), json!({"state":"empty"}));
    let db = Connection::open(&f.file).unwrap();
    db.execute(
        "INSERT INTO steps VALUES (10,17,4,NULL,?,0)",
        ["cancelled by user"],
    )
    .unwrap();
    assert_eq!(m.read(ID, false)["sessionStatus"]["state"], "ready");
    db.execute("UPDATE steps SET error_details='failed' WHERE idx=10", [])
        .unwrap();
    assert_eq!(
        f.metrics().read(ID, false)["sessionStatus"]["state"],
        "error"
    );
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
        - 90;
    db.execute(
        "INSERT INTO steps VALUES (11,23,2,?,NULL,0)",
        [blob(1, int(1, now))],
    )
    .unwrap();
    let live = f.metrics().read(ID, false);
    assert_eq!(live["sessionStatus"]["state"], "waiting");
    assert_eq!(live["sessionStatus"]["kind"], "compacting");
    db.execute("UPDATE gen_metadata SET data=X'FF' WHERE idx=1", [])
        .unwrap();
    let partial = f.metrics().read(ID, true);
    assert_eq!(partial["historyPartial"], true);
    assert_eq!(partial["history"].as_array().unwrap().len(), 1);
    db.execute(
        "INSERT INTO gen_metadata VALUES(3,zeroblob(?))",
        [MAX_BLOB + 1],
    )
    .unwrap();
    assert_eq!(f.metrics().read(ID, true)["state"], "unavailable");
    let agg = usage::aggregate(&db).unwrap();
    assert_eq!(agg["partial"], true);
    assert_eq!(agg["session"]["calls"], 1);
}

#[cfg(unix)]
#[test]
fn refuses_linked_sqlite_sidecars() {
    let f = Fixture::new();
    let link = f.file.with_extension("db-wal");
    std::os::unix::fs::symlink(&f.file, link).unwrap();
    assert_eq!(f.metrics().read(ID, false), json!({"state":"unavailable"}));
}

#[test]
fn long_history_stays_bounded_and_wal_reads_only_committed_rows() {
    let f = Fixture::new();
    let db = Connection::open(&f.file).unwrap();
    db.execute_batch("PRAGMA journal_mode=WAL; BEGIN IMMEDIATE")
        .unwrap();
    db.execute("INSERT INTO gen_metadata VALUES(3,?)", [sample(11)])
        .unwrap();
    let mut m = f.metrics();
    assert_eq!(m.read(ID, true)["history"].as_array().unwrap().len(), 2);
    db.execute_batch("COMMIT").unwrap();
    assert_eq!(m.read(ID, true)["history"].as_array().unwrap().len(), 3);

    db.execute(
        "WITH RECURSIVE seq(x) AS (VALUES(4) UNION ALL SELECT x+1 FROM seq WHERE x<16001)
                INSERT INTO gen_metadata SELECT x,? FROM seq",
        [sample(11)],
    )
    .unwrap();
    let result = usage::aggregate(&db).unwrap();
    assert_eq!(result["session"]["calls"], 16000);
    assert_eq!(result["partial"], true);
    assert_eq!(m.read(ID, true)["history"].as_array().unwrap().len(), 12);
}

#[test]
fn pricing_rounds_binary_midpoints_as_javascript() {
    let sample = json!({"state":"ready", "session":{"input":25000}, "turns":[]});
    assert_eq!(
        usage::with_cost(sample.clone(), "Gemini 4 Neon")["cost"]["session"]["totalUsd"],
        0.0313
    );
    assert_eq!(
        usage::with_cost(sample.clone(), "Gemini Neon (High)")["cost"]["session"]["rateId"],
        "gemini-pro"
    );
    assert_eq!(
        usage::with_cost(sample.clone(), "Gemini Carbon (Medium)")["cost"]["session"]["rateId"],
        "gemini-pro"
    );
    assert_eq!(
        usage::with_cost(sample.clone(), "Orchestrator (Neon)")["cost"]["session"]["rateId"],
        "gemini-pro"
    );
    assert_eq!(
        usage::with_cost(sample.clone(), "Gemini Helium (High)")["cost"]["session"]["rateId"],
        "gemini-flash"
    );
    assert_eq!(
        usage::with_cost(sample, "Gemini Hydrogen (Medium)")["cost"]["session"]["rateId"],
        "gemini-flash"
    );
}
