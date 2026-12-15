//! SQLite storage on its own thread. Nobody else touches the database.
use crate::error::{BuddyError, ErrorInfo, Result};
use crate::types::*;
use rusqlite::{params, Connection};
use std::{
    path::Path,
    sync::mpsc::{channel, Sender},
};

const SCHEMA: &str = "
CREATE TABLE downloads (
  id TEXT PRIMARY KEY, url TEXT NOT NULL, final_url TEXT, headers_json TEXT,
  file_name TEXT NOT NULL, dir TEXT NOT NULL, category TEXT NOT NULL,
  size INTEGER, ranges INTEGER NOT NULL, etag TEXT, last_modified TEXT, mime TEXT,
  connections INTEGER NOT NULL, speed_limit INTEGER,
  state TEXT NOT NULL, error_code TEXT, error_msg TEXT, wait_reason TEXT,
  attempts INTEGER NOT NULL DEFAULT 0, next_retry_at INTEGER,
  checksum_algo TEXT, checksum_expected TEXT, checksum_actual TEXT,
  queue_pos REAL NOT NULL, created_at INTEGER NOT NULL, completed_at INTEGER, source TEXT
);
CREATE TABLE segments (
  download_id TEXT NOT NULL REFERENCES downloads(id) ON DELETE CASCADE,
  idx INTEGER NOT NULL, start INTEGER NOT NULL, end INTEGER NOT NULL, done INTEGER NOT NULL,
  PRIMARY KEY (download_id, idx)
);
CREATE TABLE log (id INTEGER PRIMARY KEY, download_id TEXT, ts INTEGER NOT NULL, level TEXT NOT NULL, message TEXT NOT NULL);
CREATE INDEX idx_log ON log(download_id, id);
CREATE INDEX idx_downloads_state ON downloads(state, queue_pos);
";

enum Req {
    Save(Box<DownloadRecord>),
    Checkpoint(DownloadId, Vec<Segment>),
    Delete(DownloadId),
    Log(DownloadId, String, String),
    LoadAll(Sender<Vec<DownloadRecord>>),
    GetLog(DownloadId, Sender<Vec<LogLine>>),
    Flush(Sender<()>),
}

#[derive(Clone)]
pub struct Store {
    tx: Sender<Req>,
}

fn db_err(e: rusqlite::Error) -> BuddyError {
    BuddyError::Io(format!("database: {e}"))
}

/// Versioned migrations driven by PRAGMA user_version.
pub fn migrate(c: &Connection) -> rusqlite::Result<()> {
    let v: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if v < 1 {
        c.execute_batch(&format!("BEGIN; {SCHEMA} PRAGMA user_version = 1; COMMIT;"))?;
    }
    if v < 2 {
        c.execute_batch("BEGIN; ALTER TABLE downloads ADD COLUMN kind TEXT NOT NULL DEFAULT 'http'; ALTER TABLE downloads ADD COLUMN spec TEXT; PRAGMA user_version = 2; COMMIT;")?;
    }
    Ok(())
}

impl Store {
    /// `None` opens an in-memory database (tests, CLI).
    pub fn open(path: Option<&Path>) -> Result<Store> {
        let c = match path {
            Some(p) => Connection::open(p),
            None => Connection::open_in_memory(),
        }
        .map_err(db_err)?;
        c.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON;",
        )
        .map_err(db_err)?;
        migrate(&c).map_err(db_err)?;
        #[cfg(unix)]
        if let Some(p) = path {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o600));
            // cookies live here
        }
        let (tx, rx) = channel::<Req>();
        std::thread::Builder::new()
            .name("buddy-store".into())
            .spawn(move || {
                for req in rx {
                    let r = match req {
                        Req::Save(r) => save(&c, &r),
                        Req::Checkpoint(id, segs) => checkpoint(&c, id, &segs),
                        Req::Delete(id) => c
                            .execute("DELETE FROM downloads WHERE id=?", [id.to_string()])
                            .map(|_| ()),
                        Req::Log(id, level, msg) => log(&c, id, &level, &msg),
                        Req::LoadAll(r) => {
                            let _ = r.send(load_all(&c).unwrap_or_default());
                            Ok(())
                        }
                        Req::GetLog(id, r) => {
                            let _ = r.send(get_log(&c, id).unwrap_or_default());
                            Ok(())
                        }
                        Req::Flush(r) => {
                            let _ = r.send(());
                            Ok(())
                        }
                    };
                    if let Err(e) = r {
                        tracing::warn!("store: {e}");
                    }
                }
            })
            .map_err(|e| BuddyError::Io(e.to_string()))?;
        Ok(Store { tx })
    }

    pub fn save(&self, r: &DownloadRecord) {
        let _ = self.tx.send(Req::Save(Box::new(r.clone())));
    }
    /// Segment progress; the caller must already have synced the bytes to disk.
    pub fn checkpoint(&self, id: DownloadId, segs: Vec<Segment>) {
        let _ = self.tx.send(Req::Checkpoint(id, segs));
    }
    pub fn delete(&self, id: DownloadId) {
        let _ = self.tx.send(Req::Delete(id));
    }
    pub fn log(&self, id: DownloadId, level: &str, msg: impl Into<String>) {
        let _ = self.tx.send(Req::Log(id, level.into(), msg.into()));
    }
    pub fn load_all(&self) -> Vec<DownloadRecord> {
        let (t, r) = channel();
        let _ = self.tx.send(Req::LoadAll(t));
        r.recv().unwrap_or_default()
    }
    pub fn get_log(&self, id: DownloadId) -> Vec<LogLine> {
        let (t, r) = channel();
        let _ = self.tx.send(Req::GetLog(id, t));
        r.recv().unwrap_or_default()
    }
    /// Waits until everything queued so far has been written.
    pub fn flush(&self) {
        let (t, r) = channel();
        if self.tx.send(Req::Flush(t)).is_ok() {
            let _ = r.recv();
        }
    }
}

fn save(c: &Connection, r: &DownloadRecord) -> rusqlite::Result<()> {
    let tx = c.unchecked_transaction()?;
    tx.execute(
        "INSERT OR REPLACE INTO downloads (id,url,final_url,headers_json,file_name,dir,category,size,ranges,etag,last_modified,mime,connections,speed_limit,state,error_code,error_msg,wait_reason,attempts,next_retry_at,checksum_algo,checksum_expected,checksum_actual,queue_pos,created_at,completed_at,source,kind,spec)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,?24,?25,?26,?27,?28,?29)",
        params![
            r.id.to_string(), r.url, r.final_url, serde_json::to_string(&r.headers).unwrap(), r.file_name, r.dir.to_string_lossy(),
            serde_json::to_value(r.category).unwrap().as_str(), r.size.map(|s| s as i64), r.ranges, r.etag, r.last_modified, r.mime,
            r.connections, r.speed_limit.map(|s| s as i64), r.state.as_str(), r.error.as_ref().map(|e| &e.code), r.error.as_ref().map(|e| &e.message),
            r.wait_reason.map(|w| serde_json::to_value(w).unwrap().as_str().unwrap().to_string()), r.attempts, r.next_retry_at,
            r.checksum.as_ref().map(|c| serde_json::to_value(c.algo).unwrap().as_str().unwrap().to_string()), r.checksum.as_ref().map(|c| &c.hex),
            r.checksum_actual, r.queue_pos, r.created_at, r.completed_at, r.source,
            r.kind.as_str(), r.spec.as_ref().map(|v| v.to_string())
        ],
    )?;
    tx.execute(
        "DELETE FROM segments WHERE download_id=?",
        [r.id.to_string()],
    )?;
    insert_segments(&tx, r.id, &r.segments)?;
    tx.commit()
}

fn insert_segments(c: &Connection, id: DownloadId, segs: &[Segment]) -> rusqlite::Result<()> {
    let mut st = c.prepare_cached(
        "INSERT INTO segments (download_id,idx,start,end,done) VALUES (?,?,?,?,?)",
    )?;
    for (i, s) in segs.iter().enumerate() {
        st.execute(params![
            id.to_string(),
            i as i64,
            s.start as i64,
            s.end.min(i64::MAX as u64) as i64,
            s.done as i64
        ])?;
    }
    Ok(())
}

/// All segment rows of one download in one transaction.
fn checkpoint(c: &Connection, id: DownloadId, segs: &[Segment]) -> rusqlite::Result<()> {
    let tx = c.unchecked_transaction()?;
    tx.execute("DELETE FROM segments WHERE download_id=?", [id.to_string()])?;
    insert_segments(&tx, id, segs)?;
    tx.commit()
}

fn log(c: &Connection, id: DownloadId, level: &str, msg: &str) -> rusqlite::Result<()> {
    c.execute(
        "INSERT INTO log (download_id,ts,level,message) VALUES (?,?,?,?)",
        params![id.to_string(), now_secs(), level, msg],
    )?;
    c.execute("DELETE FROM log WHERE download_id=?1 AND id <= (SELECT id FROM log WHERE download_id=?1 ORDER BY id DESC LIMIT 1 OFFSET 200)", [id.to_string()])?;
    Ok(())
}

fn get_log(c: &Connection, id: DownloadId) -> rusqlite::Result<Vec<LogLine>> {
    let mut st = c.prepare("SELECT ts,level,message FROM log WHERE download_id=? ORDER BY id")?;
    let rows = st.query_map([id.to_string()], |r| {
        Ok(LogLine {
            ts: r.get(0)?,
            level: r.get(1)?,
            message: r.get(2)?,
        })
    })?;
    rows.collect()
}

fn load_all(c: &Connection) -> rusqlite::Result<Vec<DownloadRecord>> {
    let mut st = c.prepare("SELECT id,url,final_url,headers_json,file_name,dir,category,size,ranges,etag,last_modified,mime,connections,speed_limit,state,error_code,error_msg,wait_reason,attempts,next_retry_at,checksum_algo,checksum_expected,checksum_actual,queue_pos,created_at,completed_at,source,kind,spec FROM downloads ORDER BY created_at, queue_pos")?;
    let mut recs: Vec<DownloadRecord> = st
        .query_map([], |r| {
            fn enum_of<T: serde::de::DeserializeOwned>(s: Option<String>) -> Option<T> {
                s.and_then(|s| serde_json::from_value(serde_json::Value::String(s)).ok())
            }
            let (code, msg): (Option<String>, Option<String>) = (r.get(15)?, r.get(16)?);
            let algo: Option<String> = r.get(20)?;
            let hex: Option<String> = r.get(21)?;
            Ok(DownloadRecord {
                id: r.get::<_, String>(0)?.parse().unwrap_or_default(),
                url: r.get(1)?,
                final_url: r.get(2)?,
                headers: r
                    .get::<_, Option<String>>(3)?
                    .and_then(|h| serde_json::from_str(&h).ok())
                    .unwrap_or_default(),
                file_name: r.get(4)?,
                dir: r.get::<_, String>(5)?.into(),
                category: enum_of(r.get(6)?).unwrap_or_default(),
                size: r.get::<_, Option<i64>>(7)?.map(|s| s as u64),
                ranges: r.get(8)?,
                etag: r.get(9)?,
                last_modified: r.get(10)?,
                mime: r.get(11)?,
                connections: r.get(12)?,
                speed_limit: r.get::<_, Option<i64>>(13)?.map(|s| s as u64),
                segments: vec![],
                state: State::parse(&r.get::<_, String>(14)?),
                error: code.map(|code| ErrorInfo {
                    code,
                    message: msg.unwrap_or_default(),
                }),
                wait_reason: enum_of(r.get(17)?),
                attempts: r.get(18)?,
                next_retry_at: r.get(19)?,
                checksum: match (enum_of(algo), hex) {
                    (Some(algo), Some(hex)) => Some(Checksum { algo, hex }),
                    _ => None,
                },
                checksum_actual: r.get(22)?,
                queue_pos: r.get(23)?,
                created_at: r.get(24)?,
                completed_at: r.get(25)?,
                source: r.get(26)?,
                kind: Kind::parse(&r.get::<_, String>(27)?),
                spec: r
                    .get::<_, Option<String>>(28)?
                    .and_then(|s| serde_json::from_str(&s).ok()),
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut seg =
        c.prepare("SELECT start,end,done FROM segments WHERE download_id=? ORDER BY idx")?;
    for r in recs.iter_mut() {
        r.segments = seg
            .query_map([r.id.to_string()], |s| {
                let (start, end, done): (i64, i64, i64) = (s.get(0)?, s.get(1)?, s.get(2)?);
                Ok(Segment {
                    start: start as u64,
                    end: if end == i64::MAX {
                        u64::MAX - 1
                    } else {
                        end as u64
                    },
                    done: done as u64,
                    active: true,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
    }
    Ok(recs)
}

/// One-time import of v0.1's downloads.json; the file is renamed to .bak afterwards.
pub fn import_v01_json(store: &Store, json: &Path) {
    let old = crate::persist::load_all(json);
    if old.is_empty() && !json.exists() {
        return;
    }
    if store.load_all().is_empty() {
        for (i, mut r) in old.into_iter().enumerate() {
            r.queue_pos = i as f64;
            store.save(&r);
        }
    }
    let _ = std::fs::rename(json, json.with_extension("json.bak"));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec() -> DownloadRecord {
        DownloadRecord {
            id: DownloadId::new_v4(),
            url: "http://h/a".into(),
            final_url: Some("http://h/b".into()),
            file_name: "a.zip".into(),
            dir: "C:/d".into(),
            category: Category::Compressed,
            size: Some(100),
            ranges: true,
            etag: Some("\"e\"".into()),
            last_modified: None,
            mime: None,
            connections: 8,
            speed_limit: Some(5),
            segments: vec![
                Segment {
                    start: 0,
                    end: 49,
                    done: 10,
                    active: true,
                },
                Segment {
                    start: 50,
                    end: 99,
                    done: 0,
                    active: true,
                },
            ],
            state: State::Waiting,
            error: Some(ErrorInfo {
                code: "E_X".into(),
                message: "m".into(),
            }),
            wait_reason: Some(WaitReason::Retry),
            attempts: 3,
            next_retry_at: Some(77),
            checksum: Some(Checksum {
                algo: HashAlgo::Sha256,
                hex: "ab".into(),
            }),
            checksum_actual: None,
            queue_pos: 2.5,
            created_at: 5,
            completed_at: None,
            headers: vec![("Cookie".into(), "a=b".into())],
            source: Some("manual".into()),
            kind: Kind::Http,
            spec: None,
        }
    }

    #[test]
    fn round_trip_and_checkpoint() {
        let s = Store::open(None).unwrap();
        let mut r = rec();
        s.save(&r);
        let back = s.load_all().remove(0);
        assert_eq!(back.segments, r.segments);
        assert_eq!(back.state, State::Waiting);
        assert_eq!(back.wait_reason, Some(WaitReason::Retry));
        assert_eq!(back.checksum, r.checksum);
        assert_eq!(back.headers, r.headers);
        assert_eq!(back.queue_pos, 2.5);
        r.segments[0].done = 40;
        s.checkpoint(r.id, r.segments.clone());
        assert_eq!(s.load_all()[0].segments[0].done, 40);
        s.delete(r.id);
        assert!(s.load_all().is_empty());
    }

    #[test]
    fn log_is_trimmed_to_200() {
        let s = Store::open(None).unwrap();
        let id = DownloadId::new_v4();
        for i in 0..250 {
            s.log(id, "info", format!("line {i}"));
        }
        let l = s.get_log(id);
        assert_eq!(l.len(), 200);
        assert_eq!(l.last().unwrap().message, "line 249");
    }

    #[test]
    fn imports_v01_json_once() {
        let d = tempfile::tempdir().unwrap();
        let json = d.path().join("downloads.json");
        let r = rec();
        std::fs::write(&json, serde_json::to_vec(&vec![&r]).unwrap()).unwrap();
        let s = Store::open(Some(&d.path().join("buddy.db"))).unwrap();
        import_v01_json(&s, &json);
        assert_eq!(s.load_all().len(), 1);
        assert!(!json.exists() && d.path().join("downloads.json.bak").exists());
    }
}
