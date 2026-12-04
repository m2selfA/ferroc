use super::*;
use crate::fleet::{
    manifest::{Comparison, EntryKind, Manifest, ManifestEntry, ManifestLimits, diff},
    sync_grant::{GrantTemplate, issue_for_plan},
    sync_plan::{SyncPlan, SyncTemplate, plan_add_only},
};
fn plan(n: usize, seed: u8) -> SyncPlan {
    sized_plan(n, seed, 3)
}
fn sized_plan(n: usize, seed: u8, size: u64) -> SyncPlan {
    let a = Manifest::new(
        (0..n)
            .map(|i| ManifestEntry {
                path: format!("{i:04}.bin"),
                kind: EntryKind::File {
                    size,
                    mtime_ns: 1,
                    sha256: Some([1; 32]),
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
            source_device: device_digest("route-a").unwrap(),
            target_device: device_digest("route-b").unwrap(),
            transfer_id: Uuid::from_bytes([seed; 16]),
            source_root: "/source",
            target_root: "/target",
            deadline_ms: 60000,
            idempotency_prefix: &format!("routeplan{seed}"),
            chunk_bytes: 65536,
        },
    )
    .unwrap()
}
fn grants(p: &SyncPlan) -> Vec<ValidatedGrant> {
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
fn id(n: u8) -> String {
    format!("plan-{}", format!("{n:02x}").repeat(32))
}
#[test]
fn directory_route_requires_same_plan_order_dual_present_delivery_and_actual_owner_release() {
    let (c, local) = empty_local_control();
    let plan = plan(2, 3);
    let gs = grants(&plan);
    let parent = local
        .approve_directory(&id(1), &plan, "route-a", "route-b")
        .unwrap();
    assert!(
        parent
            .approve_next(Uuid::new_v4(), gs[1].clone(), Duration::from_secs(10))
            .is_err()
    );
    assert!(
        local
            .approve_fresh(
                Uuid::new_v4(),
                "route-a",
                "route-b",
                gs[0].clone(),
                Duration::from_secs(10)
            )
            .is_err()
    );
    let a = Uuid::new_v4();
    let b = Uuid::new_v4();
    parent
        .approve_next(a, gs[0].clone(), Duration::from_secs(10))
        .unwrap();
    assert!(
        parent
            .approve_next(b, gs[1].clone(), Duration::from_secs(10))
            .is_err()
    );
    let now = Instant::now();
    assert!(
        c.present(a, gs[0].digest(), peer("route-a"), now)
            .unwrap()
            .is_none()
    );
    let ds = c
        .present(a, gs[0].digest(), peer("route-b"), now)
        .unwrap()
        .unwrap();
    c.sent(&ds[0]);
    assert!(
        parent
            .approve_next(b, gs[1].clone(), Duration::from_secs(10))
            .is_err()
    );
    c.sent(&ds[1]);
    let held = c.fleet.test_hold_pair(&gs[0]);
    c.fleet.close_grant(&gs[0]);
    assert_eq!(c.fleet.test_pair_count(), 0);
    assert!(
        parent
            .approve_next(b, gs[1].clone(), Duration::from_secs(10))
            .is_err(),
        "removed table entry alone is not actual owner drain"
    );
    drop(held);
    parent
        .approve_next(b, gs[1].clone(), Duration::from_secs(10))
        .unwrap();
    assert_eq!(c.state.lock().unwrap().entries.len(), 2);
    assert!(c.present(a, gs[0].digest(), peer("route-a"), now).is_err());
    assert!(c.may_deliver(&ds[0], now).is_err());
    parent.stop().unwrap();
    assert!(c.present(b, gs[1].digest(), peer("route-a"), now).is_err());
    assert_eq!(c.state.lock().unwrap().entries.len(), 2);
}
#[test]
fn directory_route_seventeen_retains_spent_ordinary_sixteen_gate_and_parent_caps() {
    let (c, local) = empty_local_control();
    let plan = plan(17, 7);
    let gs = grants(&plan);
    let parent = local
        .approve_directory(&id(2), &plan, "route-a", "route-b")
        .unwrap();
    let mut old = vec![];
    for g in gs {
        let round = Uuid::new_v4();
        parent
            .approve_next(round, g.clone(), Duration::from_secs(10))
            .unwrap();
        c.present(round, g.digest(), peer("route-a"), Instant::now())
            .unwrap();
        let ds = c
            .present(round, g.digest(), peer("route-b"), Instant::now())
            .unwrap()
            .unwrap();
        for d in &ds {
            c.sent(d);
        }
        c.fleet.close_grant(&g);
        old.push((round, g));
    }
    assert_eq!(c.state.lock().unwrap().entries.len(), 17);
    for (round, g) in old {
        assert!(
            c.present(round, g.digest(), peer("route-a"), Instant::now())
                .is_err()
        );
    }
    for n in 100..116 {
        local
            .approve_fresh(
                Uuid::new_v4(),
                "route-a",
                "route-b",
                fixture(n).1,
                Duration::from_secs(10),
            )
            .unwrap();
    }
    assert!(
        local
            .approve_fresh(
                Uuid::new_v4(),
                "route-a",
                "route-b",
                fixture(117).1,
                Duration::from_secs(10)
            )
            .is_err()
    );
    assert_eq!(c.state.lock().unwrap().entries.len(), 33);
    assert!(
        local
            .approve_directory(&id(3), &plan, "route-a", "route-b")
            .is_err()
    );
    assert!(
        local
            .approve_directory(&id(2), &plan, "route-a", "route-b")
            .is_err()
    );
}
#[test]
fn directory_route_parent_caps_and_scoped65_preserve_ordinary64() {
    let (_parent_control, local) = empty_local_control();
    for n in 0..8 {
        local
            .approve_directory(&id(n + 20), &plan(0, n + 20), "route-a", "route-b")
            .unwrap();
    }
    assert!(
        local
            .approve_directory(&id(99), &plan(0, 99), "route-a", "route-b")
            .is_err()
    );
    let (_file_control, local) = empty_local_control();
    local
        .approve_directory(&id(30), &plan(4096, 30), "route-a", "route-b")
        .unwrap();
    assert!(
        local
            .approve_directory(&id(31), &plan(1, 31), "route-a", "route-b")
            .is_err()
    );
    let (_bytes_control, local) = empty_local_control();
    local
        .approve_directory(
            &id(40),
            &sized_plan(512, 40, 1024 * 1024 * 1024),
            "route-a",
            "route-b",
        )
        .unwrap();
    assert!(
        local
            .approve_directory(&id(41), &sized_plan(1, 41, 1), "route-a", "route-b")
            .is_err()
    );
    let (c, local) = empty_local_control();
    let p = plan(65, 50);
    let gs = grants(&p);
    let parent = local
        .approve_directory(&id(50), &p, "route-a", "route-b")
        .unwrap();
    for g in &gs[..64] {
        let round = Uuid::new_v4();
        parent
            .approve_next(round, g.clone(), Duration::from_secs(10))
            .unwrap();
        c.present(round, g.digest(), peer("route-a"), Instant::now())
            .unwrap();
        let ds = c
            .present(round, g.digest(), peer("route-b"), Instant::now())
            .unwrap()
            .unwrap();
        for d in &ds {
            c.sent(d);
        }
        c.fleet.close_grant(g);
    }
    let last = Uuid::new_v4();
    parent
        .approve_next(last, gs[64].clone(), Duration::from_secs(10))
        .unwrap();
    assert!(
        c.present(last, gs[64].digest(), peer("route-a"), Instant::now())
            .unwrap()
            .is_none()
    );
    let delivery = c
        .present(last, gs[64].digest(), peer("route-b"), Instant::now())
        .unwrap()
        .unwrap();
    for d in &delivery {
        c.sent(d);
    }
    c.fleet.close_grant(&gs[64]);
    assert!(!c.state.lock().unwrap().entries[&last].failed);
    let plain = FleetRelay::new();
    for n in 200..264 {
        let g = fixture(n).1;
        plain
            .approve_local(&g, "route-a", "route-b", Duration::from_secs(10))
            .unwrap();
        plain.close_grant(&g);
    }
    assert!(
        plain
            .approve_local(
                &fixture(264).1,
                "route-a",
                "route-b",
                Duration::from_secs(10)
            )
            .is_err()
    );
    assert_eq!(c.state.lock().unwrap().entries.len(), 65);
    assert_eq!(c.fleet.test_pair_count(), 0);
}
#[test]
fn directory_route_duplicate_race_has_one_winner_and_stop_keeps_history() {
    let (c, local) = empty_local_control();
    let p = plan(2, 60);
    let gs = grants(&p);
    let parent = local
        .approve_directory(&id(60), &p, "route-a", "route-b")
        .unwrap();
    let barrier = std::sync::Barrier::new(2);
    let round = Uuid::new_v4();
    let wins = std::thread::scope(|s| {
        let workers: Vec<_> = (0..2)
            .map(|_| {
                let g = gs[0].clone();
                let barrier = &barrier;
                let parent = &parent;
                s.spawn(move || {
                    barrier.wait();
                    parent
                        .approve_next(round, g, Duration::from_secs(10))
                        .is_ok()
                })
            })
            .collect();
        workers
            .into_iter()
            .map(|w| usize::from(w.join().unwrap()))
            .sum::<usize>()
    });
    assert_eq!(wins, 1);
    assert_eq!(c.state.lock().unwrap().entries.len(), 1);
    parent.stop().unwrap();
    assert!(
        parent
            .approve_next(Uuid::new_v4(), gs[1].clone(), Duration::from_secs(10))
            .is_err()
    );
    assert_eq!(c.state.lock().unwrap().entries.len(), 1);
}

#[test]
fn directory_route_failed_member_or_stopped_owner_never_advance() {
    let (c, local) = empty_local_control();
    let plan = plan(2, 9);
    let gs = grants(&plan);
    assert!(
        local
            .approve_directory(&id(4), &plan, "wrong-a", "route-b")
            .is_err()
    );
    let parent = local
        .approve_directory(&id(4), &plan, "route-a", "route-b")
        .unwrap();
    let round = Uuid::new_v4();
    parent
        .approve_next(round, gs[0].clone(), Duration::from_secs(10))
        .unwrap();
    c.failed(round);
    assert!(
        parent
            .approve_next(Uuid::new_v4(), gs[1].clone(), Duration::from_secs(10))
            .is_err()
    );
    parent.stop().unwrap();
    assert!(
        parent
            .approve_next(Uuid::new_v4(), gs[1].clone(), Duration::from_secs(10))
            .is_err()
    );
    local.stop().unwrap();
    assert!(
        local
            .approve_directory(&id(5), &plan, "route-a", "route-b")
            .is_err()
    );
}
