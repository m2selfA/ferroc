//! Source-local durable query-id use. No target journal or authority is stored.
use super::*;
use rusqlite::{Connection, TransactionBehavior};
use std::time::Duration;

pub(crate) const REQUEST_SCHEMA: i64 = 3;
const REQUEST_CAPACITY: usize = 4096;
const REQUEST_BODY_LIMIT: usize = 2048;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SourceDatabaseBinding {
    object: String,
    parent: String,
}
impl SourceDatabaseBinding {
    pub(super) fn from_db(db: &FencedConnection) -> Result<Self> {
        db.fence.check_connection(&db.connection)?;
        Ok(Self {
            object: db.fence.database_id().to_owned(),
            parent: db.fence.database_parent_id()?,
        })
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct SourceRequestUse {
    pub version: u16,
    pub request_id: Uuid,
    pub scope: Uuid,
    pub task_id: Uuid,
    pub source_revision: u64,
    pub job: JobKey,
    pub job_digest: [u8; 32],
    pub planned_bytes: u64,
    pub local_identity: [u8; 32],
    pub peer_identity: [u8; 32],
    pub endpoint_digest: [u8; 32],
}
impl SourceRequestUse {
    fn validate(&self) -> Result<()> {
        ensure!(
            self.version == 1
                && !self.request_id.is_nil()
                && !self.scope.is_nil()
                && !self.task_id.is_nil()
                && self.source_revision > 0
                && !self.job.transfer_id().is_nil()
                && !self.job.file_id().is_nil()
                && self.job_digest != [0; 32]
                && self.local_identity != [0; 32]
                && self.peer_identity != [0; 32]
                && self.endpoint_digest != [0; 32],
            "invalid source history request use"
        );
        Ok(())
    }
}

pub(super) fn verify_request_schema(connection: &Connection) -> Result<i64> {
    let versions = {
        let mut q = connection
            .prepare("SELECT id,schema_version FROM ferroc_source_task_meta_v1 LIMIT 2")?;
        q.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    ensure!(
        versions == [(1, SCHEMA_VERSION)] || versions == [(1, REQUEST_SCHEMA)],
        "unsupported source task journal schema"
    );
    let exists: bool = connection.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='ferroc_source_history_requests_v1')", [], |r|r.get(0))?;
    ensure!(
        exists == (versions[0].1 == REQUEST_SCHEMA),
        "source history request schema/table mismatch"
    );
    Ok(versions[0].1)
}

impl SourceTaskJournal {
    /// Report persistence is not a second admission. New schema3 reports must
    /// match the admitted local round; old exact report idempotency is retained.
    pub(super) fn check_request_report(
        tx: &Connection,
        report: &SourceRemoteHistoryReport,
    ) -> Result<()> {
        if verify_request_schema(tx)? != REQUEST_SCHEMA {
            return Ok(());
        }
        let (body, hash):(Vec<u8>,Vec<u8>)=tx.query_row("SELECT CASE WHEN length(body)<=2048 THEN body ELSE NULL END,CASE WHEN length(body_sha256)=32 THEN body_sha256 ELSE NULL END FROM ferroc_source_history_requests_v1 WHERE request_id=?1",[report.request_id.as_bytes().as_slice()],|r|Ok((r.get(0)?,r.get(1)?)))?;
        ensure!(
            Sha256::digest(&body).as_slice() == hash,
            "source history use integrity mismatch"
        );
        let used: SourceRequestUse = serde_json::from_slice(&body)?;
        used.validate()?;
        ensure!(
            used.request_id == report.request_id
                && used.scope == report.source_scope
                && used.job == report.job_key
                && used.job_digest == report.job_digest,
            "source history report differs from admitted request"
        );
        Ok(())
    }
    /// Commit before worker/network start. A later failure does not release use.
    /// Called without Runtime registry or filesystem gate held.
    pub(crate) fn reserve_history_request(
        &self,
        expected: &SourceDatabaseBinding,
        request: &SourceRequestUse,
    ) -> Result<()> {
        request.validate()?;
        let body = serde_json::to_vec(request)?;
        ensure!(
            body.len() <= REQUEST_BODY_LIMIT,
            "source history request body exceeds limit"
        );
        let hash = Sha256::digest(&body);
        let mut db = self
            .db
            .lock()
            .map_err(|_| anyhow::anyhow!("source task journal poisoned"))?;
        ensure!(
            SourceDatabaseBinding::from_db(&db)? == *expected,
            "history source journal object changed"
        );
        let previous: u64 = db
            .connection
            .query_row("PRAGMA busy_timeout", [], |r| r.get(0))?;
        db.connection.busy_timeout(Duration::ZERO)?;
        let outcome = (|| {
            let tx = db
                .connection
                .transaction_with_behavior(TransactionBehavior::Immediate)?;
            let version = verify_request_schema(&tx)?;
            // Revalidate the exact approved task inside this same write transaction.
            let row: StoredTaskRow = tx.query_row("SELECT CASE WHEN length(transfer_id)=16 THEN transfer_id ELSE NULL END,CASE WHEN length(file_id)=16 THEN file_id ELSE NULL END,CASE WHEN length(job_digest)=32 THEN job_digest ELSE NULL END,CASE WHEN length(body)<=32768 THEN body ELSE NULL END,CASE WHEN length(body_sha256)=32 THEN body_sha256 ELSE NULL END,revision FROM ferroc_source_tasks_v1 WHERE task_id=?1", [request.task_id.as_bytes().as_slice()], |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?)))?;
            let history = Self::decode_task_row(request.task_id, row)?;
            ensure!(
                history.revision == request.source_revision
                    && history.job_digest == request.job_digest
                    && history.transfer_id == request.job.transfer_id()
                    && history.file_id == request.job.file_id()
                    && history.planned_bytes == request.planned_bytes,
                "approved source task changed"
            );
            let completed: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM ferroc_source_remote_history_v1 WHERE request_id=?1)",
                [request.request_id.as_bytes().as_slice()],
                |r| r.get(0),
            )?;
            ensure!(!completed, "source history request already used");
            if version == REQUEST_SCHEMA {
                let mut count = 0;
                let mut query = tx.prepare("SELECT CASE WHEN length(request_id)=16 THEN request_id ELSE NULL END,CASE WHEN length(body)<=2048 THEN body ELSE NULL END,CASE WHEN length(body_sha256)=32 THEN body_sha256 ELSE NULL END FROM ferroc_source_history_requests_v1 LIMIT 4097")?;
                let mut rows = query.query([])?;
                while let Some(row) = rows.next()? {
                    count += 1;
                    ensure!(
                        count <= REQUEST_CAPACITY,
                        "source history request history full"
                    );
                    let id: Vec<u8> = row.get(0)?;
                    let bytes: Vec<u8> = row.get(1)?;
                    let saved_hash: Vec<u8> = row.get(2)?;
                    ensure!(
                        Sha256::digest(&bytes).as_slice() == saved_hash,
                        "source history request integrity mismatch"
                    );
                    let saved: SourceRequestUse = serde_json::from_slice(&bytes)?;
                    saved.validate()?;
                    ensure!(
                        saved.request_id.as_bytes() == id.as_slice(),
                        "source history request columns differ"
                    );
                    ensure!(
                        saved.request_id != request.request_id,
                        "source history request already used"
                    );
                }
                ensure!(
                    count < REQUEST_CAPACITY,
                    "source history request history full"
                );
            } else {
                tx.execute_batch("CREATE TABLE ferroc_source_history_requests_v1 (request_id BLOB PRIMARY KEY NOT NULL CHECK(length(request_id)=16),body BLOB NOT NULL CHECK(length(body)<=2048),body_sha256 BLOB NOT NULL CHECK(length(body_sha256)=32));")?;
                let changed=tx.execute("UPDATE ferroc_source_task_meta_v1 SET schema_version=3 WHERE id=1 AND schema_version=2",[])?;
                ensure!(changed == 1, "source history schema promotion changed");
            }
            let inserted=tx.execute("INSERT INTO ferroc_source_history_requests_v1(request_id,body,body_sha256) VALUES(?1,?2,?3)",rusqlite::params![request.request_id.as_bytes().as_slice(),&body,hash.as_slice()])?;
            ensure!(
                inserted == 1,
                "source history request insert did not retain one row"
            );
            ensure!(
                verify_request_schema(&tx)? == REQUEST_SCHEMA,
                "source history schema changed before commit"
            );
            let (actual,actual_hash):(Vec<u8>,Vec<u8>)=tx.query_row("SELECT CASE WHEN length(body)<=2048 THEN body ELSE NULL END,CASE WHEN length(body_sha256)=32 THEN body_sha256 ELSE NULL END FROM ferroc_source_history_requests_v1 WHERE request_id=?1",[request.request_id.as_bytes().as_slice()],|r|Ok((r.get(0)?,r.get(1)?)))?;
            ensure!(
                actual == body && actual_hash == hash.as_slice(),
                "source history request changed before commit"
            );
            tx.commit()?;
            Ok(())
        })();
        db.connection
            .busy_timeout(Duration::from_millis(previous))?;
        outcome?;
        ensure!(
            SourceDatabaseBinding::from_db(&db)? == *expected,
            "history source journal object changed after use commit"
        );
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::fleet::history_query::{HistorySource, HistoryTaskSelector, backend_fixture};
    fn approve(
        f: &crate::fleet::history_query::BackendFixture,
    ) -> crate::fleet::history_query::HistoryQueryApproval {
        f.a.approve_source(
            f.job.clone(),
            HistoryTaskSelector::Task(f.task),
            HistorySource::Existing(&f.source_db),
        )
        .unwrap()
    }
    fn count(j: &SourceTaskJournal) -> i64 {
        let db = j.db.lock().unwrap();
        db.connection
            .query_row(
                "SELECT count(*) FROM ferroc_source_history_requests_v1",
                [],
                |r| r.get(0),
            )
            .unwrap()
    }
    #[test]
    fn ignored_or_removed_insert_never_reports_committed_use() {
        for remove in [false, true] {
            let f = backend_fixture(b"abc");
            let a = approve(&f);
            let j = SourceTaskJournal::open(&f.source_db).unwrap();
            a.reserve_source_request(Uuid::new_v4(), &j).unwrap();
            drop(a);
            drop(j);
            let db = Connection::open(&f.source_db).unwrap();
            if remove {
                db.execute_batch("CREATE TRIGGER remove_new_use AFTER INSERT ON ferroc_source_history_requests_v1 BEGIN DELETE FROM ferroc_source_history_requests_v1 WHERE request_id=NEW.request_id; END;").unwrap();
            } else {
                db.execute_batch("CREATE TRIGGER ignore_new_use BEFORE INSERT ON ferroc_source_history_requests_v1 BEGIN SELECT RAISE(IGNORE); END;").unwrap();
            }
            drop(db);
            let a = approve(&f);
            let j = SourceTaskJournal::open(&f.source_db).unwrap();
            let before = count(&j);
            let result = a.reserve_source_request(Uuid::new_v4(), &j);
            assert!(
                result.is_err(),
                "write statement success without a retained row cannot authorize query start: remove={remove}"
            );
            assert_eq!(count(&j), before);
        }
    }

    #[test]
    fn one_live_approval_cannot_reserve_two_different_requests() {
        let f = backend_fixture(b"abc");
        let a = approve(&f);
        let j = SourceTaskJournal::open(&f.source_db).unwrap();
        a.reserve_source_request(Uuid::new_v4(), &j).unwrap();
        assert!(
            a.reserve_source_request(Uuid::new_v4(), &j)
                .unwrap_err()
                .to_string()
                .contains("approval already spent")
        );
        assert_eq!(count(&j), 1);
    }
    #[test]
    fn live_result_requires_its_original_admission_and_stays_idempotent() {
        let f = backend_fixture(b"abc");
        let a = approve(&f);
        let j = SourceTaskJournal::open(&f.source_db).unwrap();
        let id = Uuid::new_v4();
        a.reserve_source_request(id, &j).unwrap();
        let (a, offer) = a.begin_source_with_consumption().unwrap();
        let (b, challenge) =
            f.b.approve_target_history(f.job.clone(), &f.target_db)
                .unwrap()
                .accept_offer_with_consumption(offer)
                .unwrap();
        let (a, confirm) = a.confirm(challenge).unwrap();
        let reply = b
            .confirm(confirm)
            .unwrap()
            .resolve_existing(&crate::fleet::sync_exec::CancelToken::new())
            .unwrap();
        let done = a.accept(reply.message().unwrap()).unwrap();
        assert_eq!(
            done.observation().target_history().unwrap().receipt(),
            Some(&f.receipt)
        );
        assert!(
            done.observation()
                .persist_remote_report(&j, Uuid::new_v4())
                .is_err()
        );
        let original: Vec<u8> = {
            let db = j.db.lock().unwrap();
            db.connection
                .query_row(
                    "SELECT body FROM ferroc_source_history_requests_v1 WHERE request_id=?1",
                    [id.as_bytes().as_slice()],
                    |r| r.get(0),
                )
                .unwrap()
        };
        let mut wrong: SourceRequestUse = serde_json::from_slice(&original).unwrap();
        wrong.scope = Uuid::new_v4();
        let wrong = serde_json::to_vec(&wrong).unwrap();
        {
            let db = j.db.lock().unwrap();
            db.connection.execute("UPDATE ferroc_source_history_requests_v1 SET body=?1,body_sha256=?2 WHERE request_id=?3",rusqlite::params![&wrong,Sha256::digest(&wrong).as_slice(),id.as_bytes().as_slice()]).unwrap();
        }
        assert!(
            done.observation()
                .persist_remote_report(&j, id)
                .unwrap_err()
                .to_string()
                .contains("differs from admitted")
        );
        {
            let db = j.db.lock().unwrap();
            db.connection.execute("UPDATE ferroc_source_history_requests_v1 SET body=?1,body_sha256=?2 WHERE request_id=?3",rusqlite::params![&original,Sha256::digest(&original).as_slice(),id.as_bytes().as_slice()]).unwrap();
        }
        done.observation().persist_remote_report(&j, id).unwrap();
        let first = j.get_remote_history_report(id).unwrap().unwrap();
        done.observation().persist_remote_report(&j, id).unwrap();
        assert_eq!(j.get_remote_history_report(id).unwrap().unwrap(), first);
        assert_eq!(count(&j), 1);
        assert_eq!(
            first.target_history.remote_ack_delivery(),
            RemoteAckDelivery::Unknown
        );
    }
    #[test]
    #[ignore = "PUBLIC native admission crash helper; parent supplies own fixture"]
    fn request_commit_child() {
        use std::io::Write;
        let Some(path) = std::env::var_os("FERROC_REQUEST_COMMIT_CHILD") else {
            return;
        };
        let dir = std::path::PathBuf::from(path);
        let request: SourceRequestUse =
            serde_json::from_slice(&std::fs::read(dir.join("request.json")).unwrap()).unwrap();
        let j = SourceTaskJournal::open(&dir.join("source-task.db")).unwrap();
        let binding = {
            let db = j.db.lock().unwrap();
            SourceDatabaseBinding::from_db(&db).unwrap()
        };
        j.reserve_history_request(&binding, &request).unwrap();
        println!("\nREQUEST_COMMITTED:{}", std::process::id());
        std::io::stdout().flush().unwrap();
        loop {
            std::thread::park_timeout(Duration::from_secs(60));
        }
    }
    #[test]
    fn actual_killed_process_preserves_use_before_worker_started() {
        use std::{
            io::BufRead,
            process::{Command, Stdio},
        };
        let f = backend_fixture(b"abc");
        let dir = f.source_db.parent().unwrap().join("crash-probe");
        crate::fleet::identity::make_directory(&dir).unwrap();
        let path = dir.join("source-task.db");
        // Keep copied DB fixtures private even when an elevated Windows token
        // would assign the Administrators group as a newly copied file's owner.
        {
            let mut source = std::fs::File::open(&f.source_db).unwrap();
            let mut target = crate::fleet::identity::new_private(&path).unwrap();
            std::io::copy(&mut source, &mut target).unwrap();
            target.sync_all().unwrap();
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        let id = Uuid::new_v4();
        let request = SourceRequestUse {
            version: 1,
            request_id: id,
            scope: Uuid::new_v4(),
            task_id: f.task,
            source_revision: 1,
            job: JobKey::from_job(&f.job),
            job_digest: f.job.digest().unwrap(),
            planned_bytes: 3,
            local_identity: [1; 32],
            peer_identity: [2; 32],
            endpoint_digest: [3; 32],
        };
        std::fs::write(
            dir.join("request.json"),
            serde_json::to_vec(&request).unwrap(),
        )
        .unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "fleet::source_task_journal::request_use::tests::request_commit_child",
                "--nocapture",
                "--test-threads=1",
            ])
            .env("FERROC_REQUEST_COMMIT_CHILD", &dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        let pid = child.id();
        let stdout = child.stdout.take().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let reader = std::thread::spawn(move || {
            for line in std::io::BufReader::new(stdout).lines() {
                let line = line.unwrap();
                if line.starts_with("REQUEST_COMMITTED:") {
                    let _ = tx.send(line);
                }
            }
        });
        let ready = rx.recv_timeout(Duration::from_secs(30));
        let held = SourceTaskJournal::open(&path).err().map(|e| e.to_string());
        let stopped = child.kill();
        let status = child.wait().unwrap();
        reader.join().unwrap();
        assert!(ready.is_ok(), "{ready:?}");
        assert!(ready.unwrap().ends_with(&pid.to_string()));
        assert!(held.is_some());
        assert!(stopped.is_ok() && !status.success());
        let reopened = SourceTaskJournal::open(&path).unwrap();
        let binding = {
            let db = reopened.db.lock().unwrap();
            SourceDatabaseBinding::from_db(&db).unwrap()
        };
        assert!(
            reopened
                .reserve_history_request(&binding, &request)
                .unwrap_err()
                .to_string()
                .contains("already used")
        );
        assert_eq!(count(&reopened), 1);
        assert!(reopened.get_remote_history_report(id).unwrap().is_none());
    }

    #[test]
    fn explicit_admission_promotes_and_reopen_refuses_same_id_preserving_task() {
        let f = backend_fixture(b"abc");
        let a = approve(&f);
        let id = Uuid::new_v4();
        let j = SourceTaskJournal::open(&f.source_db).unwrap();
        let before = j.get(f.task).unwrap().unwrap();
        {
            let db = j.db.lock().unwrap();
            assert_eq!(verify_request_schema(&db.connection).unwrap(), 2);
        }
        a.reserve_source_request(id, &j).unwrap();
        assert_eq!(count(&j), 1);
        assert_eq!(j.get(f.task).unwrap().unwrap(), before);
        assert!(
            a.reserve_source_request(id, &j)
                .unwrap_err()
                .to_string()
                .contains("approval already spent")
        );
        drop(j);
        drop(a);
        let a = approve(&f);
        let j = SourceTaskJournal::open(&f.source_db).unwrap();
        assert!(a.reserve_source_request(id, &j).is_err());
        assert_eq!(count(&j), 1);
        drop(j);
        drop(a);
        let a = approve(&f);
        let j = SourceTaskJournal::open(&f.source_db).unwrap();
        a.reserve_source_request(Uuid::new_v4(), &j).unwrap();
        assert_eq!(count(&j), 2);
        assert_eq!(j.get(f.task).unwrap().unwrap(), before);
    }
    #[test]
    fn schema_promotion_transaction_failure_rolls_back_and_preserves_timeout() {
        let f = backend_fixture(b"abc");
        let a = approve(&f);
        let j = SourceTaskJournal::open(&f.source_db).unwrap();
        let id = Uuid::new_v4();
        {
            let db = j.db.lock().unwrap();
            db.connection.execute_batch("CREATE TRIGGER deny_request_promotion BEFORE UPDATE ON ferroc_source_task_meta_v1 BEGIN SELECT RAISE(ABORT,'deny'); END;").unwrap();
        }
        let before = j.history_query_busy_timeout_for_test().unwrap();
        assert!(a.reserve_source_request(id, &j).is_err());
        assert_eq!(j.history_query_busy_timeout_for_test().unwrap(), before);
        {
            let db = j.db.lock().unwrap();
            assert_eq!(verify_request_schema(&db.connection).unwrap(), 2);
            assert!(!db.connection.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='ferroc_source_history_requests_v1')",[],|r|r.get::<_,bool>(0)).unwrap());
        }
    }
    #[test]
    fn copied_same_content_database_cannot_replace_approved_object() {
        let f = backend_fixture(b"abc");
        let a = approve(&f);
        let copy = f.source_db.with_file_name("copy.db");
        {
            let mut source = std::fs::File::open(&f.source_db).unwrap();
            let mut target = crate::fleet::identity::new_private(&copy).unwrap();
            std::io::copy(&mut source, &mut target).unwrap();
            target.sync_all().unwrap();
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&copy, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        let j = SourceTaskJournal::open(&copy).unwrap();
        assert!(
            a.reserve_source_request(Uuid::new_v4(), &j)
                .unwrap_err()
                .to_string()
                .contains("object changed")
        );
        let db = j.db.lock().unwrap();
        assert_eq!(verify_request_schema(&db.connection).unwrap(), 2);
    }
    #[test]
    fn writer_contention_is_no_wait_without_consuming_request() {
        let f = backend_fixture(b"abc");
        let a = approve(&f);
        let j = SourceTaskJournal::open(&f.source_db).unwrap();
        let before = j.history_query_busy_timeout_for_test().unwrap();
        let writer = Connection::open(&f.source_db).unwrap();
        writer.execute_batch("BEGIN IMMEDIATE").unwrap();
        let start = std::time::Instant::now();
        assert!(a.reserve_source_request(Uuid::new_v4(), &j).is_err());
        assert!(start.elapsed() < Duration::from_secs(2));
        assert_eq!(j.history_query_busy_timeout_for_test().unwrap(), before);
        writer.execute_batch("ROLLBACK").unwrap();
        let db = j.db.lock().unwrap();
        assert_eq!(verify_request_schema(&db.connection).unwrap(), 2);
    }
    #[test]
    fn stopped_scope_or_revoked_peer_cannot_consume_a_request() {
        for revoke in [false, true] {
            let f = backend_fixture(b"abc");
            let a = approve(&f);
            let j = SourceTaskJournal::open(&f.source_db).unwrap();
            if revoke {
                f.ia.revoke_peer("b", &f.bf).unwrap();
            } else {
                f.a.close().unwrap();
            }
            assert!(a.reserve_source_request(Uuid::new_v4(), &j).is_err());
            let db = j.db.lock().unwrap();
            assert_eq!(verify_request_schema(&db.connection).unwrap(), 2);
        }
    }
    #[test]
    fn missing_or_downgraded_request_schema_is_not_reinitialized() {
        for downgrade in [false, true] {
            let f = backend_fixture(b"abc");
            let a = approve(&f);
            let j = SourceTaskJournal::open(&f.source_db).unwrap();
            a.reserve_source_request(Uuid::new_v4(), &j).unwrap();
            drop(j);
            let db = Connection::open(&f.source_db).unwrap();
            if downgrade {
                db.execute("UPDATE ferroc_source_task_meta_v1 SET schema_version=2", [])
                    .unwrap();
            } else {
                db.execute("DROP TABLE ferroc_source_history_requests_v1", [])
                    .unwrap();
            }
            drop(db);
            assert!(SourceTaskJournal::open(&f.source_db).is_err());
            assert!(
                f.a.approve_source(
                    f.job.clone(),
                    HistoryTaskSelector::Task(f.task),
                    HistorySource::Existing(&f.source_db)
                )
                .is_err()
            );
        }
    }
    #[test]
    fn corrupt_spent_record_and_full_capacity_refuse_without_eviction() {
        for full in [false, true] {
            let f = backend_fixture(b"abc");
            let a = approve(&f);
            let j = SourceTaskJournal::open(&f.source_db).unwrap();
            a.reserve_source_request(Uuid::new_v4(), &j).unwrap();
            drop(j);
            drop(a);
            let db = Connection::open(&f.source_db).unwrap();
            if full {
                let body: Vec<u8> = db
                    .query_row(
                        "SELECT body FROM ferroc_source_history_requests_v1",
                        [],
                        |r| r.get(0),
                    )
                    .unwrap();
                let mut item: SourceRequestUse = serde_json::from_slice(&body).unwrap();
                let tx = db.unchecked_transaction().unwrap();
                for _ in 1..REQUEST_CAPACITY {
                    item.request_id = Uuid::new_v4();
                    let body = serde_json::to_vec(&item).unwrap();
                    tx.execute(
                        "INSERT INTO ferroc_source_history_requests_v1 VALUES(?1,?2,?3)",
                        rusqlite::params![
                            item.request_id.as_bytes().as_slice(),
                            &body,
                            Sha256::digest(&body).as_slice()
                        ],
                    )
                    .unwrap();
                }
                tx.commit().unwrap();
            } else {
                db.execute(
                    "UPDATE ferroc_source_history_requests_v1 SET body_sha256=zeroblob(32)",
                    [],
                )
                .unwrap();
            }
            drop(db);
            let a = approve(&f);
            let j = SourceTaskJournal::open(&f.source_db).unwrap();
            let before = count(&j);
            assert!(a.reserve_source_request(Uuid::new_v4(), &j).is_err());
            assert_eq!(count(&j), before);
        }
    }
}
