use super::*;
use crate::fleet::{
    manifest::{Comparison, EntryKind, Manifest, ManifestEntry, ManifestLimits, diff},
    protocol::device_digest,
    sync_grant::{GrantTemplate, issue_for_plan},
    sync_plan::{SyncTemplate, plan_add_only},
};
fn plan(n: usize, seed: u8, bytes: u64) -> SyncPlan {
    let a = Manifest::new(
        (0..n)
            .map(|i| ManifestEntry {
                path: format!("{i:04}.bin"),
                kind: EntryKind::File {
                    size: bytes,
                    mtime_ns: 1,
                    sha256: Some([7; 32]),
                },
            })
            .collect(),
        ManifestLimits::default(),
    )
    .unwrap();
    let b = Manifest::new(vec![], ManifestLimits::default()).unwrap();
    plan_add_only(
        &a,
        &diff(&a, &b, Comparison::Checksum).unwrap(),
        &SyncTemplate {
            fleet_id: Uuid::from_bytes([1; 16]),
            source_device: device_digest("source-a").unwrap(),
            target_device: device_digest("target-b").unwrap(),
            transfer_id: Uuid::from_bytes([seed; 16]),
            source_root: "/source",
            target_root: "/target",
            deadline_ms: 60000,
            idempotency_prefix: &format!("history{seed}"),
            chunk_bytes: 65536,
        },
    )
    .unwrap()
}
fn grant(p: &SyncPlan) -> Vec<ValidatedGrant> {
    issue_for_plan(
        p,
        &GrantTemplate {
            source_session: Uuid::from_bytes([3; 16]),
            target_session: Uuid::from_bytes([4; 16]),
            authorization_seed: 15,
            epoch_seed: 16,
            issued_at_ms: 100,
            lease_ms: 30000,
            chunk_bytes: 65536,
        },
    )
    .unwrap()
    .grants()
    .iter()
    .map(|g| {
        g.grant()
            .clone()
            .validate_for_profile(g.job().clone(), LeaseProfile::SingleOwner)
            .unwrap()
    })
    .collect()
}
fn key(n: u8) -> String {
    format!("plan-{}", format!("{n:02x}").repeat(32))
}
fn public_offer(g: &ValidatedGrant, profile: u8) -> String {
    serde_json::json!({"version":1,"profile":profile,"job":g.job(),"grant":g.grant(),"sourceIdentity":vec![1;32],"targetIdentity":vec![2;32],"sourceEphemeral":vec![3;32],"signature":vec![0;64]}).to_string()
}
#[test]
fn broker_declared_profile_cannot_borrow_single_owner_directory_member() {
    let p = plan(1, 44, 3);
    let gs = grant(&p);
    let parent = Parent::new(&key(44), &p).unwrap();
    let id = Uuid::new_v4();
    let member = parent.select(0, id, &gs[0]).unwrap();
    let broker = crate::fleet::setup_broker::SetupBroker::default();
    let a = crate::fleet::setup_broker::Peer::new("source-a", "generation-a").unwrap();
    let b = crate::fleet::setup_broker::Peer::new("target-b", "generation-b").unwrap();
    let result = broker.offer_scoped(
        id,
        a,
        b,
        public_offer(&gs[0], 0),
        std::time::Instant::now(),
        Some(&member),
    );
    assert!(
        result.is_err(),
        "a rotating declared profile must not consume a SingleOwner directory member"
    );
    assert_eq!(broker.counts(), (0, 0));
}

#[test]
fn broker_scoped_admission_needs_exact_round_and_successfully_written_previous_confirmation() {
    use crate::fleet::setup_broker::tests::{public_confirmation, public_response};
    use crate::fleet::setup_broker::{Peer, SetupBroker};
    let p = plan(2, 45, 3);
    let gs = grant(&p);
    let a = Peer::new("source-a", "gen-a").unwrap();
    let b = Peer::new("target-b", "gen-b").unwrap();
    let now = std::time::Instant::now();
    for failed in [false, true] {
        let parent = Parent::new(&key(45), &p).unwrap();
        let broker = SetupBroker::default();
        let one = Uuid::new_v4();
        let two = Uuid::new_v4();
        let m = parent.select(0, one, &gs[0]).unwrap();
        let next = parent.select(1, two, &gs[1]).unwrap();
        assert!(
            broker
                .offer_scoped(
                    Uuid::new_v4(),
                    a.clone(),
                    b.clone(),
                    public_offer(&gs[0], 1),
                    now,
                    Some(&m)
                )
                .is_err()
        );
        assert_eq!(broker.counts(), (0, 0));
        let offer = public_offer(&gs[0], 1);
        let response = public_response(&offer);
        let confirm = public_confirmation(&response);
        let packet = broker
            .offer_scoped(one, a.clone(), b.clone(), offer, now, Some(&m))
            .unwrap();
        broker.sent(&packet);
        assert!(
            broker
                .offer_scoped(
                    two,
                    a.clone(),
                    b.clone(),
                    public_offer(&gs[1], 1),
                    now,
                    Some(&next)
                )
                .is_err()
        );
        let wrong = Peer::new("target-b", "other-generation").unwrap();
        assert!(broker.response(one, &wrong, response.clone(), now).is_err());
        let packet = broker.response(one, &b, response, now).unwrap();
        broker.sent(&packet);
        let packet = broker.confirmation(one, &a, confirm, now).unwrap();
        assert!(
            broker
                .offer_scoped(
                    two,
                    a.clone(),
                    b.clone(),
                    public_offer(&gs[1], 1),
                    now,
                    Some(&next)
                )
                .is_err()
        );
        if failed {
            broker.failed(&packet);
        } else {
            broker.sent(&packet);
        }
        assert_eq!(
            broker
                .offer_scoped(
                    two,
                    a.clone(),
                    b.clone(),
                    public_offer(&gs[1], 1),
                    now,
                    Some(&next)
                )
                .is_ok(),
            !failed
        );
        assert!(
            broker
                .offer_scoped(
                    one,
                    a.clone(),
                    b.clone(),
                    public_offer(&gs[0], 1),
                    now,
                    Some(&m)
                )
                .is_err()
        );
    }
}

#[test]
fn member_binds_index_full_job_grant_round_and_is_spent_per_domain() {
    let p = plan(2, 2, 3);
    let gs = grant(&p);
    let parent = Parent::new(&key(1), &p).unwrap();
    let mut history = History::new(Domain::LocalRound);
    let id = Uuid::new_v4();
    let a = parent.select(0, id, &gs[0]).unwrap();
    let b = parent.select(1, Uuid::new_v4(), &gs[1]).unwrap();
    assert!(history.admit(&b, b.round(), &gs[1]).is_err());
    assert_eq!(history.used(), 0);
    assert!(history.admit(&a, Uuid::new_v4(), &gs[0]).is_err());
    let mut raw = gs[0].grant().clone();
    raw.binding.key_epoch = Uuid::new_v4();
    let changed = raw
        .validate_for_profile(gs[0].job().clone(), LeaseProfile::SingleOwner)
        .unwrap();
    assert!(history.admit(&a, id, &changed).is_err());
    assert!(parent.select(0, id, &gs[1]).is_err());
    history.admit(&a, id, &gs[0]).unwrap();
    assert!(history.reserves(&gs[1].job().digest().unwrap()));
    assert!(history.admit(&a, id, &gs[0]).is_err());
    history.admit(&b, b.round(), &gs[1]).unwrap();
    assert_eq!(history.used(), 2);
}
#[test]
fn same_parent_cannot_move_to_rebuilt_domain_but_independent_domains_advance() {
    let p = plan(2, 3, 3);
    let gs = grant(&p);
    let parent = Parent::new(&key(2), &p).unwrap();
    let a = parent.select(0, Uuid::new_v4(), &gs[0]).unwrap();
    let b = parent.select(1, Uuid::new_v4(), &gs[1]).unwrap();
    for domain in [
        Domain::LocalRound,
        Domain::Backend,
        Domain::Broker,
        Domain::Data,
    ] {
        let mut first = History::new(domain);
        first.admit(&a, a.round(), &gs[0]).unwrap();
        let mut replaced = History::new(domain);
        assert!(replaced.admit(&a, a.round(), &gs[0]).is_err());
        assert!(replaced.admit(&b, b.round(), &gs[1]).is_err());
        assert_eq!(replaced.used(), 0);
        first.admit(&b, b.round(), &gs[1]).unwrap();
        assert_eq!(first.used(), 2);
    }
}
#[test]
fn concurrent_parent_stop_and_admission_keep_history_and_close_all_later_attempts() {
    let p = plan(2, 70, 3);
    let gs = grant(&p);
    for _ in 0..16 {
        let parent = Parent::new(&key(70), &p).unwrap();
        let first = parent.select(0, Uuid::new_v4(), &gs[0]).unwrap();
        let next = parent.select(1, Uuid::new_v4(), &gs[1]).unwrap();
        let mut h = History::new(Domain::Backend);
        let barrier = std::sync::Barrier::new(2);
        std::thread::scope(|s| {
            let a = &parent;
            let barrier = &barrier;
            let stopper = s.spawn(move || {
                barrier.wait();
                a.stop();
            });
            barrier.wait();
            let admitted = h.admit(&first, first.round(), &gs[0]).is_ok();
            stopper.join().unwrap();
            assert_eq!(h.used(), usize::from(admitted));
        });
        let count = h.used();
        assert!(h.admit(&first, first.round(), &gs[0]).is_err());
        assert!(h.admit(&next, next.round(), &gs[1]).is_err());
        assert_eq!(h.used(), count);
    }
}

#[test]
fn parent_stop_prevents_later_domain_and_member_without_erasing_history() {
    let p = plan(2, 4, 3);
    let gs = grant(&p);
    let parent = Parent::new(&key(3), &p).unwrap();
    let a = parent.select(0, Uuid::new_v4(), &gs[0]).unwrap();
    let b = parent.select(1, Uuid::new_v4(), &gs[1]).unwrap();
    let mut h = History::new(Domain::Backend);
    h.admit(&a, a.round(), &gs[0]).unwrap();
    parent.stop();
    assert!(h.admit(&b, b.round(), &gs[1]).is_err());
    assert!(
        History::new(Domain::Data)
            .admit(&a, a.round(), &gs[0])
            .is_err()
    );
    assert!(parent.select(1, Uuid::new_v4(), &gs[1]).is_err());
    assert_eq!(h.used(), 1);
}
#[test]
fn cumulative_parent_file_byte_and_overlapping_member_caps_reject_atomically() {
    let p = plan(1, 5, 3);
    let g = grant(&p);
    let a = Parent::new(&key(4), &p).unwrap();
    let mut h = History::new(Domain::Backend);
    let member = a.select(0, Uuid::new_v4(), &g[0]).unwrap();
    h.admit(&member, member.round(), &g[0]).unwrap();
    let duplicate = Parent::new(&key(5), &p).unwrap();
    let d = duplicate.select(0, Uuid::new_v4(), &g[0]).unwrap();
    assert!(h.admit(&d, d.round(), &g[0]).is_err());
    assert_eq!(h.used(), 1);
    for (count, bytes) in [(4096, 0), (512, 1024 * 1024 * 1024)] {
        let p = plan(count, 6, bytes);
        let gs = grant(&p);
        let parent = Parent::new(&key(6), &p).unwrap();
        let m = parent.select(0, Uuid::new_v4(), &gs[0]).unwrap();
        let mut h = History::new(Domain::Data);
        h.admit(&m, m.round(), &gs[0]).unwrap();
        let next = plan(1, 7, 1);
        let g = grant(&next);
        let parent = Parent::new(&key(7), &next).unwrap();
        let m = parent.select(0, Uuid::new_v4(), &g[0]).unwrap();
        assert!(h.admit(&m, m.round(), &g[0]).is_err());
        assert_eq!(h.used(), 1);
    }
    let mut h = History::new(Domain::Broker);
    for seed in 20..29 {
        let p = plan(1, seed, 0);
        let gs = grant(&p);
        let parent = Parent::new(&key(seed), &p).unwrap();
        let m = parent.select(0, Uuid::new_v4(), &gs[0]).unwrap();
        let result = h.admit(&m, m.round(), &gs[0]);
        assert_eq!(result.is_ok(), seed < 28);
    }
    assert_eq!(h.used(), 8);
}
