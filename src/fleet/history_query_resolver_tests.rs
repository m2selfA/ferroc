use super::*;
use std::io::Write;

/// Shared only by native backend tests; every receipt is produced by the real
/// current receiver/settlement chain before handing out the query fixtures.
pub(crate) struct BackendFixture {
    pub(crate) a: HistoryQueryScope,
    pub(crate) b: HistoryQueryScope,
    pub(crate) ra: Arc<Runtime>,
    pub(crate) rb: Arc<Runtime>,
    pub(crate) ia: Arc<IdentityStore>,
    pub(crate) ib: Arc<IdentityStore>,
    pub(crate) af: Fingerprint,
    pub(crate) bf: Fingerprint,
    pub(crate) job: JobSpec,
    pub(crate) source_db: PathBuf,
    pub(crate) target_db: PathBuf,
    pub(crate) task: Uuid,
    pub(crate) receipt: Receipt,
    pub(crate) _temp: TempDir,
}
pub(crate) fn backend_fixture(data: &[u8]) -> BackendFixture {
    settled_backend_fixture(ReadFixture::new(data), data)
}
pub(crate) fn backend_fixture_with_expired_job(data: &[u8]) -> BackendFixture {
    let past = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
        - 60_000;
    // PUBLIC fixture settlement uses the existing synthetic time authority.
    // The subsequent stock history query sees the unchanged original JobSpec,
    // whose deadline is genuinely in the past relative to the process clock.
    settled_backend_fixture(ReadFixture::with_deadline(data, Some(past)), data)
}
fn settled_backend_fixture(fixture: ReadFixture, data: &[u8]) -> BackendFixture {
    let h = fixture
        .f
        .rb
        .open_fleet_host(&fixture.f.target, InventoryLimits::default())
        .unwrap();
    let receipt = fixture.settle(&h, data);
    h.close().unwrap();
    drop(h);
    let Fixture {
        a,
        b,
        ra,
        rb,
        ia,
        ib,
        af,
        bf,
        job,
        db,
        target,
        task,
        _tmp,
    } = fixture.f;
    BackendFixture {
        a,
        b,
        ra,
        rb,
        ia,
        ib,
        af,
        bf,
        job,
        source_db: db,
        target_db: target,
        task,
        receipt,
        _temp: _tmp,
    }
}

#[test]
fn consumption_mode_authenticates_acceptance_of_a_real_sql_receipt() {
    let f = backend_fixture(b"abc");
    let paths = [
        &f.source_db,
        &f.target_db,
        Path::new(&f.job.destination_path),
    ];
    let before = paths.map(|path| fs::read(path).unwrap());
    let (a, offer) =
        f.a.approve_source(
            f.job.clone(),
            HistoryTaskSelector::Task(f.task),
            HistorySource::Existing(&f.source_db),
        )
        .unwrap()
        .begin_source_with_consumption()
        .unwrap();
    let (b, challenge) =
        f.b.approve_target_history(f.job.clone(), &f.target_db)
            .unwrap()
            .accept_offer_with_consumption(offer)
            .unwrap();
    let (a, confirm) = a.confirm(challenge).unwrap();
    let reply = b
        .confirm(confirm)
        .unwrap()
        .resolve_existing(&CancelToken::new())
        .unwrap();
    let m = HistoryResult::decode(&reply.message().unwrap().encode().unwrap()).unwrap();
    let accepted = a.accept(m).unwrap();
    assert_eq!(
        accepted.observation().target_history().unwrap().receipt(),
        Some(&f.receipt)
    );
    assert_eq!(
        accepted.observation().remote_ack_delivery(),
        RemoteAckDelivery::Unknown
    );
    let proof = accepted.consumption_proof().unwrap().unwrap();
    assert!(reply.verify_consumption(&proof).is_ok());
    assert_eq!(paths.map(|path| fs::read(path).unwrap()), before);
}

#[test]
fn public_cfg_test_history_consumption_oracle_binds_the_real_settlement_receipt() {
    let f = ReadFixture::new(b"abc");
    let host =
        f.f.rb
            .open_fleet_host(&f.f.target, InventoryLimits::default())
            .unwrap();
    let receipt = f.settle(&host, b"abc");
    let before = f.database();
    let (source, offer) =
        f.f.approve_a()
            .begin_source_with(
                QuerySecret(Zeroizing::new([0x11; 32])),
                HISTORY_QUERY_ACCEPTANCE_VERSION,
            )
            .unwrap();
    let (target, challenge) = f
        .approve()
        .accept_offer_with(
            offer.clone(),
            QuerySecret(Zeroizing::new([0x22; 32])),
            [0x33; 32],
            HISTORY_QUERY_ACCEPTANCE_VERSION,
        )
        .unwrap();
    let (source, confirm) = source.confirm(challenge.clone()).unwrap();
    let ticket = target.confirm(confirm.clone()).unwrap();
    let reply = ticket.resolve_attached(&host, &CancelToken::new()).unwrap();
    let message = reply.message().unwrap();
    let plaintext = open(
        &source.result_key,
        &aad(2, &offer, &challenge).unwrap(),
        &message.ciphertext,
    )
    .unwrap();
    let nonce = &plaintext[..32];
    assert_ne!(nonce, &[0; 32]);
    let result_plaintext = std::str::from_utf8(&plaintext[32..]).unwrap();
    let value: serde_json::Value = serde_json::from_str(result_plaintext).unwrap();
    assert_eq!(
        value["value"]["receipt"],
        serde_json::to_value(&receipt).unwrap()
    );
    let completed = source.accept(message.clone()).unwrap();
    let proof = completed.consumption_proof().unwrap().unwrap();
    assert!(reply.verify_consumption(&proof).is_ok());
    let hex = |bytes: &[u8]| {
        bytes
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    };
    let output = serde_json::json!({
        "version": HISTORY_QUERY_ACCEPTANCE_VERSION,
        "warning":"PUBLIC cfg(test) ephemeral seeds; never operational keys or target IO evidence",
        "offer":offer, "challenge":challenge, "confirm":confirm, "result":message,
        "originalLocalJob":f.f.job,
        "sourceEphemeralPrivateHex":hex(&[0x11;32]), "targetEphemeralPrivateHex":hex(&[0x22;32]),
        "offerCanonicalHex":hex(&offer.bytes().unwrap()), "challengeCanonicalHex":hex(&challenge.bytes(&offer).unwrap()),
        "confirmAadHex":hex(&aad(1,&offer,&challenge).unwrap()), "resultAadHex":hex(&aad(2,&offer,&challenge).unwrap()),
        "acceptanceNonceHex":hex(nonce), "consumptionProofHex":hex(&proof.encode()),
        "resultPlaintext":result_plaintext, "expectedReceipt":receipt
    });
    if let Some(output_path) = std::env::var_os("FERROC_HISTORY_CONSUMPTION_RESULT_ORACLE_OUTPUT") {
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(output_path)
            .unwrap()
            .write_all(&serde_json::to_vec_pretty(&output).unwrap())
            .unwrap();
    }
    assert_eq!(before, f.database());
    assert_eq!(host.inventory().unwrap().recorded_usage(), (0, 0));
    host.close().unwrap();
}

#[test]
fn actual_settlement_query_export_binds_sql_receipt_and_public_crypto_for_oracle() {
    let f = ReadFixture::new(b"abc");
    let h =
        f.f.rb
            .open_fleet_host(&f.f.target, InventoryLimits::default())
            .unwrap();
    let receipt = f.settle(&h, b"abc");
    let before = f.database();
    let source_before = f.f.source_bytes();
    let (a, o) =
        f.f.approve_a()
            .begin_source_with(
                QuerySecret(Zeroizing::new([0x11; 32])),
                HISTORY_QUERY_VERSION,
            )
            .unwrap();
    let (b, c) = f
        .approve()
        .accept_offer_with(
            o.clone(),
            QuerySecret(Zeroizing::new([0x22; 32])),
            [0x33; 32],
            HISTORY_QUERY_VERSION,
        )
        .unwrap();
    let (a, cf) = a.confirm(c.clone()).unwrap();
    let t = b.confirm(cf.clone()).unwrap();
    let reply = t.resolve_attached(&h, &CancelToken::new()).unwrap();
    let result = reply.message().unwrap();
    let done = a.accept(result.clone()).unwrap();
    let history = done.observation().target_history().unwrap();
    assert_eq!(history.receipt(), Some(&receipt));
    assert_eq!(history.phase(), Phase::Completed);
    assert_eq!(
        done.observation().remote_ack_delivery(),
        RemoteAckDelivery::Unknown
    );
    let after = f.database();
    assert_eq!(before, after);
    assert_eq!(f.f.source_bytes(), source_before);
    assert_eq!(h.inventory().unwrap().recorded_usage(), (0, 0));
    let csql = Connection::open_with_flags(&f.f.target, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .unwrap();
    let raw: String = csql
        .query_row("SELECT body FROM ferroc_fleet_jobs_v1", [], |r| r.get(0))
        .unwrap();
    let sql: serde_json::Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(sql["receipt"], serde_json::to_value(&receipt).unwrap());
    drop(csql);
    let hex = |v: &[u8]| v.iter().map(|x| format!("{x:02x}")).collect::<String>();
    let output = serde_json::json!({"version":1,"warning":"PUBLIC cfg(test) ephemeral seeds; actual native target SQL settlement, no network or operational keys","job":f.f.job,"offer":o,"challenge":c,"confirm":cf,"result":result,"sourceEphemeralPrivateHex":hex(&[0x11;32]),"targetEphemeralPrivateHex":hex(&[0x22;32]),"offerCanonicalHex":hex(&o.bytes().unwrap()),"challengeCanonicalHex":hex(&c.bytes(&o).unwrap()),"targetLocalHistory":history,"targetSettlementReceipt":receipt,"sqlRowBody":sql,"databaseBefore":before,"databaseAfter":after,"targetBytesSha256":hex(&Sha256::digest(fs::read(&f.f.job.destination_path).unwrap())),"sourceDBBeforeSha256":hex(&Sha256::digest(&source_before)),"sourceDBAfterSha256":hex(&Sha256::digest(f.f.source_bytes())),"liveBytes":0,"liveSlots":0,"originalCommitAckDelivered":false});
    if let Some(path) = std::env::var_os("FERROC_HISTORY_RESOLVER_ORACLE_OUTPUT") {
        let file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .unwrap();
        serde_json::to_writer_pretty(file, &output).unwrap();
    }
    h.close().unwrap();
}

#[test]
fn cached_encrypted_history_is_not_a_second_sql_read_or_current_row_claim() {
    let f = ReadFixture::new(b"abc");
    let h =
        f.f.rb
            .open_fleet_host(&f.f.target, InventoryLimits::default())
            .unwrap();
    let receipt = f.settle(&h, b"abc");
    let (a, t) = f.ticket();
    let reply = t.resolve_attached(&h, &CancelToken::new()).unwrap();
    let first = reply.message().unwrap();
    let c = Connection::open(&f.f.target).unwrap();
    c.execute("UPDATE ferroc_fleet_jobs_v1 SET revision=revision+1", [])
        .unwrap();
    drop(c);
    assert!(
        h.observe_local_history(&JobKey::from_job(&f.f.job))
            .is_err()
    );
    let cached = reply.message().unwrap();
    assert_eq!(first.encode().unwrap(), cached.encode().unwrap());
    let done = a.accept(cached).unwrap();
    assert_eq!(
        done.observation().target_history().unwrap().receipt(),
        Some(&receipt)
    );
    assert!(done.accept_duplicate(&first).is_ok());
    h.close().unwrap();
}
#[test]
fn deadline_expiry_after_actual_read_suppresses_result_and_drain_completes() {
    let f = ReadFixture::new(b"abc");
    let h =
        f.f.rb
            .open_fleet_host(&f.f.target, InventoryLimits::default())
            .unwrap();
    h.resume().unwrap();
    h.admit(f.f.job.clone(), 200).unwrap();
    let before = f.database();
    let (_a, mut t) = f.ticket();
    let until = Instant::now() + Duration::from_secs(1);
    t.approval.slot.until = until;
    let hit = std::sync::atomic::AtomicBool::new(false);
    let result = t.resolve_inner(&CancelToken::new(), Some(&h), || {
        hit.store(true, Ordering::SeqCst);
        std::thread::sleep(
            until.saturating_duration_since(Instant::now()) + Duration::from_millis(1),
        );
        Ok(())
    });
    assert!(
        hit.load(Ordering::SeqCst),
        "fixture deadline expired before real read seam"
    );
    assert!(result.is_err());
    assert_eq!(before, f.database());
    assert_eq!(f.f.b.control.state.lock().unwrap().reads, 0);
    h.close().unwrap();
}
#[test]
fn cold_query_with_transfers_disabled_observes_real_settlement_without_admitting_data() {
    let mut f = ReadFixture::new(b"abc");
    let h =
        f.f.rb
            .open_fleet_host(&f.f.target, InventoryLimits::default())
            .unwrap();
    let receipt = f.settle(&h, b"abc");
    h.close().unwrap();
    drop(h);
    f.f.b.close().unwrap();
    let mut p = Policy::new(vec![f.root.clone()], false).unwrap();
    p.allow_transfers = false;
    f.f.rb = Arc::new(Runtime::new(p));
    f.f.b =
        f.f.rb
            .open_fleet_history_queries(
                f.f.ib.clone(),
                HistoryQueryPeer {
                    device: "a".into(),
                    fingerprint: f.f.af.clone(),
                    slot: EndpointSlot::Primary,
                },
            )
            .unwrap();
    let before = f.database();
    let (a, t) = f.ticket();
    let reply = t.resolve_existing(&CancelToken::new()).unwrap();
    f.check_reply(a, reply, Some(&receipt), Phase::Completed);
    assert_eq!(before, f.database());
    assert!(!f.f.rb.policy.allow_transfers);
    assert!(f.f.rb.fleet_tasks().unwrap().is_none());
}
#[test]
fn read_only_query_scopes_keep_preparation_and_read_counts_after_an_unavailable_read() {
    let f = ReadFixture::new(b"abc");
    let (a, t) = f.ticket();
    assert_eq!(f.f.b.control.state.lock().unwrap().reads, 0);
    let reply = t.resolve_existing(&CancelToken::new()).unwrap();
    assert_eq!(f.f.b.control.state.lock().unwrap().reads, 0);
    assert_eq!(f.f.b.control.state.lock().unwrap().lookups, 0);
    let done = a.accept(reply.message().unwrap()).unwrap();
    assert!(done.observation().unresolved().is_some());
    f.f.b.close().unwrap();
    assert!(reply.message().is_err());
}
use crate::fleet::{
    auth::{DevicePin, EphemeralKey, Transcript},
    control::{ControlBody, Finish, Receipt},
    host::FleetHost,
    inventory::InventoryLimits,
    job::{FileGrant, Permission},
    journal::JobKey,
    lease::{ClockSample, LeasedRecords, TrustedTimeAnchor},
    protocol::{Binding, Direction},
    state::Phase,
    sync_exec::CancelToken,
};
use std::sync::mpsc;

type SqlHistoryRow = (String, String, String, Vec<u8>, Vec<u8>, i64, String);
struct ReadFixture {
    f: Fixture,
    root: PathBuf,
}
impl ReadFixture {
    fn new(data: &[u8]) -> Self {
        Self::with_deadline(data, None)
    }
    fn with_deadline(data: &[u8], original_deadline: Option<u64>) -> Self {
        let mut f = Fixture::new();
        let root = f._tmp.path().join("private-target");
        make_directory(&root).unwrap();
        f.target = root.join("host.db");
        drop(new_private(&f.target).unwrap());
        drop(Connection::open(&f.target).unwrap());
        let mut policy = Policy::new(vec![root.clone()], false).unwrap();
        policy.allow_transfers = true;
        f.b.close().unwrap();
        f.rb = Arc::new(Runtime::new(policy));
        f.b =
            f.rb.open_fleet_history_queries(
                f.ib.clone(),
                HistoryQueryPeer {
                    device: "a".into(),
                    fingerprint: f.af.clone(),
                    slot: EndpointSlot::Primary,
                },
            )
            .unwrap();
        f.job.destination_path = root.join("published.bin").to_str().unwrap().into();
        f.job.bytes_total = data.len() as u64;
        f.job.sha256 = Sha256::digest(data).into();
        f.job.deadline_ms = original_deadline.unwrap_or_else(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis() as u64
                + if std::env::var_os("FERROC_HISTORY_EXTERNAL_LONG_LEASE").is_some() {
                    7_200_000
                } else {
                    120_000
                }
        });
        let db = SourceTaskJournal::open(&f.db).unwrap();
        drop(db);
        let cleanup = Connection::open(&f.db).unwrap();
        cleanup
            .execute("DELETE FROM ferroc_source_tasks_v1", [])
            .unwrap();
        drop(cleanup);
        // Keep one exact source task for the settled JobSpec. The CLI history
        // selector uses transfer/file keys and must reject ambiguity.
        f.task = Uuid::new_v4();
        let db = SourceTaskJournal::open(&f.db).unwrap();
        db.record(&task_snapshot(f.task, &f.job), f.job.digest().unwrap())
            .unwrap();
        drop(db);
        Self { f, root }
    }
    fn approve(&self) -> HistoryQueryApproval {
        self.f
            .b
            .approve_target_history(self.f.job.clone(), &self.f.target)
            .unwrap()
    }
    fn ticket(&self) -> (AwaitingHistoryResult, TargetHistoryReadTicket) {
        let (a, o) = self.f.approve_a().begin_source().unwrap();
        let (b, c) = self.approve().accept_offer(o).unwrap();
        let (a, cf) = a.confirm(c).unwrap();
        (a, b.confirm(cf).unwrap())
    }
    fn settle(&self, h: &FleetHost<'_>, data: &[u8]) -> Receipt {
        h.resume().unwrap();
        let (mut source, target) = self.records();
        let mut recv = h.admit_receiver(target).unwrap();
        for (index, bytes) in data.chunks(65536).enumerate() {
            recv.write_record(&source.seal_data((index * 65536) as u64, bytes).unwrap())
                .unwrap();
        }
        let finish = source
            .seal_control(ControlBody::Finish(Finish {
                size: data.len() as u64,
                sha256: Sha256::digest(data).into(),
            }))
            .unwrap();
        let done = recv
            .seal_finish(&finish)
            .unwrap()
            .prepare_commit()
            .unwrap()
            .attempt_local_publication()
            .unwrap()
            .record_target_observation()
            .unwrap()
            .settle_local()
            .unwrap();
        let receipt = done.receipt().clone();
        assert_eq!(done.snapshot().phase(), Phase::Completed);
        // Intentionally never deliver/open the DATA CommitAck. Query is not that ACK.
        drop(done);
        drop(source);
        assert_eq!(h.inventory().unwrap().recorded_usage(), (0, 0));
        receipt
    }
    fn records(&self) -> (LeasedRecords, LeasedRecords) {
        let j = self.f.job.clone();
        let g = FileGrant {
            binding: Binding {
                fleet_id: j.fleet_id,
                source_device: j.source_device,
                target_device: j.target_device,
                source_session: Uuid::new_v4(),
                target_session: Uuid::new_v4(),
                transfer_id: j.transfer_id,
                file_id: j.file_id,
                authorization_id: Uuid::new_v4(),
                key_epoch: Uuid::new_v4(),
            },
            job_digest: j.digest().unwrap(),
            permission: Permission::SendFileNoClobber,
            chunk_bytes: 65536,
            issued_at_ms: 100,
            expires_at_ms: 50100,
        }
        .validate_for(j)
        .unwrap();
        let sx = EphemeralKey::generate();
        let tx = EphemeralKey::generate();
        let sk = self.f.ia.load_identity().unwrap();
        let tk = self.f.ib.load_identity().unwrap();
        let t = Transcript::for_grant(&g, sk.public(), tk.public(), sx.public(), tx.public());
        let a = sk.sign(&t, Direction::SourceToTarget).unwrap();
        let b = tk.sign(&t, Direction::TargetToSource).unwrap();
        let sp = DevicePin::approved("a", sk.public()).unwrap();
        let tp = DevicePin::approved("b", tk.public()).unwrap();
        let sample = ClockSample::now();
        (
            sx.authenticate_leased(
                &t,
                Direction::SourceToTarget,
                &g,
                &sp,
                &tp,
                &a,
                &b,
                TrustedTimeAnchor::approved_window(sample, 200, 200).unwrap(),
            )
            .unwrap(),
            tx.authenticate_leased(
                &t,
                Direction::TargetToSource,
                &g,
                &sp,
                &tp,
                &a,
                &b,
                TrustedTimeAnchor::approved_window(sample, 200, 200).unwrap(),
            )
            .unwrap(),
        )
    }
    fn database(&self) -> serde_json::Value {
        let c =
            Connection::open_with_flags(&self.f.target, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
                .unwrap();
        let schema: Vec<(String, String)> = c
            .prepare("SELECT name,sql FROM sqlite_master WHERE type='table' ORDER BY name")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        let mode: String = c
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))
            .unwrap();
        let meta: Vec<i64> = c
            .prepare("SELECT version FROM ferroc_fleet_meta")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        let rows:Vec<SqlHistoryRow>=c.prepare("SELECT k,fleet,idem,parameters,digest,revision,body FROM ferroc_fleet_jobs_v1 ORDER BY k").unwrap().query_map([],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?))).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        serde_json::json!({"schema":schema,"meta":meta,"mode":mode,"rows":rows})
    }
    fn check_reply(
        &self,
        a: AwaitingHistoryResult,
        reply: TargetHistoryReply,
        expected: Option<&Receipt>,
        phase: Phase,
    ) {
        let frame = reply.message().unwrap();
        let repeated = reply.message().unwrap();
        assert_eq!(frame.encode().unwrap(), repeated.encode().unwrap());
        let done = a
            .accept(HistoryResult::decode(&frame.encode().unwrap()).unwrap())
            .unwrap();
        let view = done
            .observation()
            .target_history()
            .expect("real target read");
        assert_eq!(view.receipt(), expected);
        assert_eq!(view.phase(), phase);
        assert_eq!(view.job_digest(), self.f.job.digest().unwrap());
        assert_eq!(view.job_key(), &JobKey::from_job(&self.f.job));
        assert_eq!(
            done.observation().remote_ack_delivery(),
            RemoteAckDelivery::Unknown
        );
        assert!(done.accept_duplicate(&repeated).is_ok());
    }
}
#[test]
fn real_settlement_history_roundtrips_through_attached_and_cold_query_without_ack() {
    for data in [vec![], b"abc".to_vec(), vec![0x35; 131073]] {
        let f = ReadFixture::new(&data);
        let h =
            f.f.rb
                .open_fleet_host(&f.f.target, InventoryLimits::default())
                .unwrap();
        let receipt = f.settle(&h, &data);
        h.pause().unwrap();
        let before = f.database();
        let source = f.f.source_bytes();
        let target = fs::read(&f.f.job.destination_path).unwrap();
        assert_eq!(target, data);
        let (a, t) = f.ticket();
        let reply = t.resolve_attached(&h, &CancelToken::new()).unwrap();
        f.check_reply(a, reply, Some(&receipt), Phase::Completed);
        assert_eq!(f.database(), before);
        assert_eq!(f.f.source_bytes(), source);
        assert_eq!(h.inventory().unwrap().recorded_usage(), (0, 0));
        h.close().unwrap();
        drop(h);
        let before = f.database();
        let bytes = fs::read(&f.f.target).unwrap();
        let (a, t) = f.ticket();
        let reply = t.resolve_existing(&CancelToken::new()).unwrap();
        f.check_reply(a, reply, Some(&receipt), Phase::Completed);
        assert_eq!(f.database(), before);
        assert_eq!(fs::read(&f.f.target).unwrap(), bytes);
        assert_eq!(fs::read(&f.f.job.destination_path).unwrap(), target);
        assert_eq!(f.f.source_bytes(), source);
    }
}
#[test]
fn descriptor_only_confirmed_ticket_has_no_sql_read_permission() {
    let f = Fixture::new();
    let (_a, t) = f.ticket();
    assert!(t.resolve_existing(&CancelToken::new()).is_err());
    f.no_target_io();
    assert_eq!(f.b.control.state.lock().unwrap().reads, 0);
}
#[test]
fn approval_pins_existing_object_but_never_initializes_sql_before_confirm() {
    let f = ReadFixture::new(b"abc");
    let before = fs::read(&f.f.target).unwrap();
    let approval = f.approve();
    assert_eq!(fs::read(&f.f.target).unwrap(), before);
    let (_source, offer) = f.f.approve_a().begin_source().unwrap();
    let (pending, _) = approval.accept_offer(offer).unwrap();
    assert_eq!(fs::read(&f.f.target).unwrap(), before);
    drop(pending);
    let c = Connection::open_with_flags(&f.f.target, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .unwrap();
    assert_eq!(
        c.query_row("SELECT count(*) FROM sqlite_master", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
}
#[test]
fn explicit_existing_object_approval_refuses_missing_relative_hardlink_and_policy_escape() {
    let f = ReadFixture::new(b"abc");
    let missing = f.root.join("missing.db");
    assert!(
        f.f.b
            .approve_target_history(f.f.job.clone(), &missing)
            .is_err()
    );
    assert!(!missing.exists());
    assert!(
        f.f.b
            .approve_target_history(f.f.job.clone(), Path::new("relative.db"))
            .is_err()
    );
    assert!(
        f.f.b
            .approve_target_history(f.f.job.clone(), &f.f.db)
            .is_err()
    );
    let alias = f.root.join("hardlink.db");
    fs::hard_link(&f.f.target, &alias).unwrap();
    assert!(
        f.f.b
            .approve_target_history(f.f.job.clone(), &f.f.target)
            .is_err()
    );
}
#[test]
fn attached_resolver_refuses_different_runtime_even_for_same_db_history() {
    let f = ReadFixture::new(b"abc");
    let other = Runtime::new(Policy::new(vec![f.root.clone()], false).unwrap());
    let h = other
        .open_fleet_host(&f.f.target, InventoryLimits::default())
        .unwrap();
    let before = f.database();
    let (_a, t) = f.ticket();
    assert!(t.resolve_attached(&h, &CancelToken::new()).is_err());
    assert_eq!(f.database(), before);
    h.close().unwrap();
}
#[test]
fn attached_host_cannot_substitute_another_approved_path_object() {
    let f = ReadFixture::new(b"abc");
    let h =
        f.f.rb
            .open_fleet_host(&f.f.target, InventoryLimits::default())
            .unwrap();
    let other = f.root.join("other.db");
    drop(new_private(&other).unwrap());
    drop(Connection::open(&other).unwrap());
    let approval =
        f.f.b
            .approve_target_history(f.f.job.clone(), &other)
            .unwrap();
    let (a, o) = f.f.approve_a().begin_source().unwrap();
    let (b, c) = approval.accept_offer(o).unwrap();
    let (a, cf) = a.confirm(c).unwrap();
    let t = b.confirm(cf).unwrap();
    let reply = t.resolve_attached(&h, &CancelToken::new()).unwrap();
    let done = a.accept(reply.message().unwrap()).unwrap();
    assert_eq!(
        done.observation().unresolved(),
        Some(HistoryQueryUnresolved::Unavailable)
    );
    h.close().unwrap();
}
#[test]
fn unknown_row_and_missing_schema_return_only_unresolved_without_sql_writes() {
    for initialize in [false, true] {
        let f = ReadFixture::new(b"abc");
        if initialize {
            let h =
                f.f.rb
                    .open_fleet_host(&f.f.target, InventoryLimits::default())
                    .unwrap();
            h.close().unwrap();
        }
        let before = fs::read(&f.f.target).unwrap();
        let (a, t) = f.ticket();
        let reply = t.resolve_existing(&CancelToken::new()).unwrap();
        let done = a.accept(reply.message().unwrap()).unwrap();
        assert_eq!(
            done.observation().unresolved(),
            Some(HistoryQueryUnresolved::Unavailable)
        );
        assert!(done.observation().target_history().is_none());
        assert_eq!(before, fs::read(&f.f.target).unwrap());
    }
}
#[test]
fn future_schema_and_corrupt_row_are_not_repaired_or_interpreted_as_unsettled() {
    for future in [false, true] {
        let f = ReadFixture::new(b"abc");
        let h =
            f.f.rb
                .open_fleet_host(&f.f.target, InventoryLimits::default())
                .unwrap();
        h.resume().unwrap();
        h.admit(f.f.job.clone(), 200).unwrap();
        h.close().unwrap();
        let c = Connection::open(&f.f.target).unwrap();
        if future {
            c.execute("UPDATE ferroc_fleet_meta SET version=99", [])
                .unwrap();
        } else {
            c.execute("UPDATE ferroc_fleet_jobs_v1 SET revision=revision+1", [])
                .unwrap();
        }
        drop(c);
        let before = f.database();
        let (a, t) = f.ticket();
        let reply = t.resolve_existing(&CancelToken::new()).unwrap();
        let done = a.accept(reply.message().unwrap()).unwrap();
        assert!(done.observation().target_history().is_none());
        assert_eq!(
            done.observation().unresolved(),
            Some(HistoryQueryUnresolved::Unavailable)
        );
        assert_eq!(f.database(), before);
    }
}
#[test]
fn same_job_key_wrong_digest_cannot_be_exported_as_history() {
    let f = ReadFixture::new(b"abc");
    let h =
        f.f.rb
            .open_fleet_host(&f.f.target, InventoryLimits::default())
            .unwrap();
    h.resume().unwrap();
    let mut different = f.f.job.clone();
    different.sha256 = [0x71; 32];
    h.admit(different, 200).unwrap();
    let before = f.database();
    let (_a, t) = f.ticket();
    assert!(t.resolve_attached(&h, &CancelToken::new()).is_err());
    assert_eq!(f.database(), before);
    assert_eq!(h.inventory().unwrap().recorded_usage(), (3, 1));
    h.close().unwrap();
}
#[test]
fn unresolved_receipt_free_row_preserves_live_stage_bytes_and_full_debt() {
    let f = ReadFixture::new(b"abc");
    let h =
        f.f.rb
            .open_fleet_host(&f.f.target, InventoryLimits::default())
            .unwrap();
    h.resume().unwrap();
    let (mut source, target) = f.records();
    let mut receiver = h.admit_receiver(target).unwrap();
    receiver
        .write_record(&source.seal_data(0, b"abc").unwrap())
        .unwrap();
    let stage = receiver.snapshot().stage().unwrap().path().to_owned();
    drop(receiver);
    let before = f.database();
    let raw = fs::read(&stage).unwrap();
    let (a, t) = f.ticket();
    let reply = t.resolve_attached(&h, &CancelToken::new()).unwrap();
    let done = a.accept(reply.message().unwrap()).unwrap();
    let view = done.observation().target_history().unwrap();
    assert!(view.receipt().is_none());
    assert!(!view.target_settled_locally());
    assert_eq!(f.database(), before);
    assert_eq!(fs::read(stage).unwrap(), raw);
    assert_eq!(h.inventory().unwrap().recorded_usage(), (3, 1));
    assert!(!Path::new(&f.f.job.destination_path).exists());
    h.close().unwrap();
}
#[test]
fn native_fence_contention_returns_unavailable_without_takeover() {
    let f = ReadFixture::new(b"abc");
    let h =
        f.f.rb
            .open_fleet_host(&f.f.target, InventoryLimits::default())
            .unwrap();
    let before = f.database();
    let (a, t) = f.ticket();
    let reply = t.resolve_existing(&CancelToken::new()).unwrap();
    let done = a.accept(reply.message().unwrap()).unwrap();
    assert_eq!(
        done.observation().unresolved(),
        Some(HistoryQueryUnresolved::Unavailable)
    );
    assert_eq!(f.database(), before);
    h.close().unwrap();
}
#[test]
fn cold_read_keeps_delete_mode_and_does_not_promote_schema() {
    let f = ReadFixture::new(b"abc");
    let h =
        f.f.rb
            .open_fleet_host(&f.f.target, InventoryLimits::default())
            .unwrap();
    h.resume().unwrap();
    h.admit(f.f.job.clone(), 200).unwrap();
    h.close().unwrap();
    let c = Connection::open(&f.f.target).unwrap();
    c.execute_batch("PRAGMA journal_mode=DELETE;").unwrap();
    drop(c);
    let before = f.database();
    let bytes = fs::read(&f.f.target).unwrap();
    let (a, t) = f.ticket();
    let reply = t.resolve_existing(&CancelToken::new()).unwrap();
    f.check_reply(a, reply, None, Phase::Interrupted);
    assert_eq!(f.database(), before);
    assert_eq!(bytes, fs::read(&f.f.target).unwrap());
}
#[test]
fn cold_read_under_exclusive_sql_writer_fails_fast_and_remains_unavailable() {
    let f = ReadFixture::new(b"abc");
    let h =
        f.f.rb
            .open_fleet_host(&f.f.target, InventoryLimits::default())
            .unwrap();
    h.close().unwrap();
    let writer = Connection::open(&f.f.target).unwrap();
    writer
        .execute_batch("PRAGMA journal_mode=DELETE;BEGIN EXCLUSIVE;")
        .unwrap();
    let (a, t) = f.ticket();
    let start = Instant::now();
    let reply = t.resolve_existing(&CancelToken::new()).unwrap();
    assert!(start.elapsed() < Duration::from_secs(2));
    assert!(!writer.is_autocommit());
    let done = a.accept(reply.message().unwrap()).unwrap();
    assert_eq!(
        done.observation().unresolved(),
        Some(HistoryQueryUnresolved::Unavailable)
    );
    writer.execute_batch("ROLLBACK").unwrap();
}
#[test]
fn attached_read_under_wal_writer_restores_connection_settings_and_leaves_writer() {
    let f = ReadFixture::new(b"abc");
    let h =
        f.f.rb
            .open_fleet_host(&f.f.target, InventoryLimits::default())
            .unwrap();
    h.resume().unwrap();
    h.admit(f.f.job.clone(), 200).unwrap();
    h.pause().unwrap();
    h.history_query_test_connection(|c| {
        c.busy_timeout(Duration::from_millis(179)).unwrap();
        c.execute_batch("PRAGMA query_only=ON;").unwrap();
    });
    let before = f.database();
    let writer = Connection::open(&f.f.target).unwrap();
    writer.execute_batch("BEGIN IMMEDIATE").unwrap();
    let (a, t) = f.ticket();
    let reply = t.resolve_attached(&h, &CancelToken::new()).unwrap();
    f.check_reply(a, reply, None, Phase::Interrupted);
    assert!(!writer.is_autocommit());
    assert_eq!(before, f.database());
    h.history_query_test_connection(|c| {
        assert_eq!(
            c.query_row("PRAGMA busy_timeout", [], |r| r.get::<_, u64>(0))
                .unwrap(),
            179
        );
        assert_eq!(
            c.query_row("PRAGMA query_only", [], |r| r.get::<_, u64>(0))
                .unwrap(),
            1
        );
        assert!(c.is_autocommit());
    });
    writer.execute_batch("ROLLBACK").unwrap();
    h.close().unwrap();
}
#[test]
fn held_host_db_mutex_is_try_only_not_a_deadlock_or_lease_extension() {
    let f = ReadFixture::new(b"abc");
    let h =
        f.f.rb
            .open_fleet_host(&f.f.target, InventoryLimits::default())
            .unwrap();
    let (a, t) = f.ticket();
    let start = Instant::now();
    let reply =
        h.history_query_test_connection(|_| t.resolve_attached(&h, &CancelToken::new()).unwrap());
    assert!(start.elapsed() < Duration::from_secs(2));
    let done = a.accept(reply.message().unwrap()).unwrap();
    assert_eq!(
        done.observation().unresolved(),
        Some(HistoryQueryUnresolved::Unavailable)
    );
    h.close().unwrap();
}
#[test]
fn cancellation_before_and_after_actual_read_suppresses_encryption_without_mutation() {
    for after in [false, true] {
        let f = ReadFixture::new(b"abc");
        let h =
            f.f.rb
                .open_fleet_host(&f.f.target, InventoryLimits::default())
                .unwrap();
        h.resume().unwrap();
        h.admit(f.f.job.clone(), 200).unwrap();
        let before = f.database();
        let (_a, t) = f.ticket();
        let cancel = CancelToken::new();
        if !after {
            cancel.cancel();
        }
        let result = t.resolve_inner(&cancel, Some(&h), || {
            assert!(after);
            cancel.cancel();
            Ok(())
        });
        assert!(result.is_err());
        assert_eq!(f.database(), before);
        assert_eq!(f.f.b.control.state.lock().unwrap().reads, 0);
        h.close().unwrap();
    }
}
#[test]
fn revoke_after_database_read_refuses_reply_and_retains_original_row() {
    let f = ReadFixture::new(b"abc");
    let h =
        f.f.rb
            .open_fleet_host(&f.f.target, InventoryLimits::default())
            .unwrap();
    h.resume().unwrap();
    h.admit(f.f.job.clone(), 200).unwrap();
    let before = f.database();
    let (_a, t) = f.ticket();
    assert!(
        t.resolve_inner(&CancelToken::new(), Some(&h), || {
            f.f.ib.revoke_peer("a", &f.f.af)?;
            Ok(())
        })
        .is_err()
    );
    assert_eq!(f.database(), before);
    assert_eq!(f.f.b.control.state.lock().unwrap().reads, 0);
    h.close().unwrap();
}
#[test]
fn confirmed_ticket_expires_without_read_or_reanchoring() {
    let f = ReadFixture::new(b"abc");
    let (_a, mut t) = f.ticket();
    t.approval.slot.until = Instant::now() - Duration::from_millis(1);
    let before = fs::read(&f.f.target).unwrap();
    assert!(
        t.resolve_inner(&CancelToken::new(), None, || panic!(
            "expiredticketmustnotread"
        ))
        .is_err()
    );
    assert_eq!(before, fs::read(&f.f.target).unwrap());
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn runtime_stop_drains_actual_read_without_holding_registry_or_gate() {
    let f = ReadFixture::new(b"abc");
    let h =
        f.f.rb
            .open_fleet_host(&f.f.target, InventoryLimits::default())
            .unwrap();
    h.resume().unwrap();
    h.admit(f.f.job.clone(), 200).unwrap();
    h.close().unwrap();
    drop(h);
    let before = f.database();
    let (_a, t) = f.ticket();
    let (start_tx, start_rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    let control = f.f.b.control.clone();
    let worker = std::thread::spawn(move || {
        t.resolve_inner(&CancelToken::new(), None, || {
            assert_eq!(control.state.lock().unwrap().reads, 1);
            start_tx.send(()).unwrap();
            done_rx.recv_timeout(Duration::from_secs(5)).unwrap();
            Ok(())
        })
    });
    start_rx.recv_timeout(Duration::from_secs(3)).unwrap();
    let runtime = f.f.rb.clone();
    let stopped = tokio::spawn(async move { runtime.shutdown_fleet_host().await });
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if f.f.rb.fleet_history_guard().is_err() {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(!stopped.is_finished());
    done_tx.send(()).unwrap();
    assert!(worker.join().unwrap().is_err());
    tokio::time::timeout(Duration::from_secs(3), stopped)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(before, f.database());
    assert_eq!(f.f.b.control.state.lock().unwrap().reads, 0);
}
#[test]
fn historical_unknown_with_real_receipt_is_reported_without_recovery_by_query() {
    let f = ReadFixture::new(b"abc");
    let h =
        f.f.rb
            .open_fleet_host(&f.f.target, InventoryLimits::default())
            .unwrap();
    let receipt = f.settle(&h, b"abc");
    let key = JobKey::from_job(&f.f.job);
    let row = h.get(&key).unwrap().unwrap();
    let owner = row.owner();
    h.close().unwrap();
    drop(h);
    let h =
        f.f.rb
            .open_fleet_host(&f.f.target, InventoryLimits::default())
            .unwrap();
    h.recover_stopped_owner(owner).unwrap();
    let history = h.observe_local_history(&key).unwrap().unwrap();
    assert_eq!(history.phase(), Phase::CommitUnknown);
    assert_eq!(history.receipt(), Some(&receipt));
    let before = f.database();
    let (a, t) = f.ticket();
    let reply = t.resolve_attached(&h, &CancelToken::new()).unwrap();
    f.check_reply(a, reply, Some(&receipt), Phase::CommitUnknown);
    assert_eq!(f.database(), before);
    h.close().unwrap();
}
#[cfg(target_os = "linux")]
#[test]
fn original_database_name_substitute_is_refused_after_approval() {
    let f = ReadFixture::new(b"abc");
    let h =
        f.f.rb
            .open_fleet_host(&f.f.target, InventoryLimits::default())
            .unwrap();
    h.close().unwrap();
    let (_a, t) = f.ticket();
    let saved = f.root.join("original.db");
    fs::rename(&f.f.target, &saved).unwrap();
    drop(new_private(&f.f.target).unwrap());
    drop(Connection::open(&f.f.target).unwrap());
    let old = fs::read(&saved).unwrap();
    let new = fs::read(&f.f.target).unwrap();
    assert!(t.resolve_existing(&CancelToken::new()).is_err());
    assert_eq!(old, fs::read(&saved).unwrap());
    assert_eq!(new, fs::read(&f.f.target).unwrap());
}
#[cfg(windows)]
#[test]
fn native_original_database_handle_denies_rename_until_read_ticket_drops() {
    let f = ReadFixture::new(b"abc");
    let (_a, t) = f.ticket();
    let saved = f.root.join("original.db");
    assert!(fs::rename(&f.f.target, &saved).is_err());
    drop(t);
    fs::rename(&f.f.target, &saved).unwrap();
    assert!(saved.exists());
}
