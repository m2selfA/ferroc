//! Route-policy predicates and canonical coverage for DirectPreferred.
use super::job::{JOB_VERSION, JobSpec, RoutePolicy};
use crate::fleet::protocol::device_digest;
use sha2::{Digest, Sha256};
use uuid::Uuid;

fn job(route: RoutePolicy) -> JobSpec {
    JobSpec {
        version: JOB_VERSION,
        fleet_id: Uuid::from_bytes([1; 16]),
        source_device: device_digest("source-A").unwrap(),
        target_device: device_digest("target-B").unwrap(),
        transfer_id: Uuid::from_bytes([2; 16]),
        file_id: Uuid::from_bytes([3; 16]),
        source_path: "/src/input.bin".into(),
        destination_path: "/dst/output.bin".into(),
        bytes_total: 8,
        sha256: [9; 32],
        overwrite: false,
        pre_image_sha256: None,
        route,
        deadline_ms: 60_100,
        idempotency_key: "route-policy-test".into(),
    }
}

#[test]
fn relay_and_direct_policies_are_explicitly_separated() {
    assert!(RoutePolicy::RelayOnly.relay_permitted());
    assert!(!RoutePolicy::RelayOnly.direct_permitted());
    assert!(RoutePolicy::DirectOnly.direct_permitted());
    assert!(!RoutePolicy::DirectOnly.relay_permitted());
    assert!(RoutePolicy::DirectPreferred.direct_permitted());
    assert!(
        RoutePolicy::DirectPreferred.relay_permitted(),
        "a preferred job may still hand off before DATA"
    );
}

#[test]
fn preferred_route_changes_the_canonical_request() {
    let relay = job(RoutePolicy::RelayOnly).request_bytes().unwrap();
    let direct = job(RoutePolicy::DirectOnly).request_bytes().unwrap();
    let preferred = job(RoutePolicy::DirectPreferred).request_bytes().unwrap();
    assert_ne!(relay, preferred);
    assert_ne!(direct, preferred);
    let expected: [u8; 32] = Sha256::digest(&preferred).into();
    assert_eq!(
        expected,
        job(RoutePolicy::DirectPreferred)
            .parameter_digest()
            .unwrap()
    );
    assert_ne!(
        job(RoutePolicy::DirectPreferred).digest().unwrap(),
        job(RoutePolicy::DirectOnly).digest().unwrap()
    );
}

#[test]
fn route_names_round_trip_and_unknown_variants_fail_closed() {
    let preferred = serde_json::to_string(&RoutePolicy::DirectPreferred).unwrap();
    assert_eq!(preferred, "\"directPreferred\"");
    assert_eq!(
        serde_json::from_str::<RoutePolicy>(&preferred).unwrap(),
        RoutePolicy::DirectPreferred
    );
    for unknown in ["\"directOrRelay\"", "\"auto\"", "\"DirectPreferred\""] {
        assert!(
            serde_json::from_str::<RoutePolicy>(unknown).is_err(),
            "unknown route {unknown} must be rejected"
        );
    }
}
