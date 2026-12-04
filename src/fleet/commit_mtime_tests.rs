use super::*;
use crate::fleet::{
    control::{ControlBody, Finish},
    file_mtime::FileMtime,
};
use std::time::UNIX_EPOCH;

const REQUESTED: i64 = 1_700_000_000_123_456_789;
const SELECTED: i64 = 1_700_000_000_123_456_700;

fn prepared<'h, 'r>(
    h: &'h FleetHost<'r>,
    path: &Path,
    content: &[u8],
) -> (LeasedRecords, SealedReceiver<'h, 'r>) {
    h.resume().unwrap();
    let (mut source, target) = Offer::new(path, content, 0).pair();
    #[cfg(windows)]
    let mut receiver = h.admit_receiver(target).unwrap();
    #[cfg(target_os = "linux")]
    let mut receiver = h.admit_linux_anonymous_receiver(target).unwrap();
    for (index, chunk) in content.chunks(65536).enumerate() {
        receiver
            .write_record(&source.seal_data((index * 65536) as u64, chunk).unwrap())
            .unwrap();
    }
    let fin = source
        .seal_control(ControlBody::Finish(Finish {
            size: content.len() as u64,
            sha256: Sha256::digest(content).into(),
        }))
        .unwrap();
    (source, receiver.seal_finish(&fin).unwrap())
}

fn positive(selected: FileMtime, expected: i64) {
    let (_root, db, rt) = fixture();
    let host = rt.open_fleet_host(&db, InventoryLimits::default()).unwrap();
    let bytes = vec![0x37; 131073];
    let (mut source, sealed) = prepared(&host, &db, &bytes);
    let key = JobKey::from_job(sealed.snapshot().job());
    let done = sealed
        .prepare_commit_with_mtime(selected)
        .unwrap()
        .attempt_local_publication()
        .unwrap()
        .record_target_observation()
        .unwrap()
        .settle_local()
        .unwrap();
    assert_eq!(
        host.get(&key).unwrap().unwrap().receipt(),
        Some(done.receipt())
    );
    let ack = source.open_record(done.local_commit_ack()).unwrap();
    match ack {
        PeerRecord::Control { message, .. } => {
            assert_eq!(message.body, ControlBody::CommitAck(done.receipt().clone()))
        }
        _ => panic!("expected authenticated source ACK"),
    }
    let path = PathBuf::from(&done.snapshot().job().destination_path);
    let expected = UNIX_EPOCH + Duration::from_nanos(expected as u64);
    assert_eq!(
        std::fs::metadata(&path).unwrap().modified().unwrap(),
        expected
    );
    drop(done);
    assert_eq!(
        std::fs::metadata(&path).unwrap().modified().unwrap(),
        expected,
        "post-close timestamp differs"
    );
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert_eq!(host.inventory().unwrap().recorded_usage(), (0, 0));
    host.close().unwrap();
}

#[test]
fn chosen_mtime_is_exact_after_original_handle_closes() {
    positive(FileMtime::exact(SELECTED), SELECTED);
}

#[test]
fn approved_round_down_is_exact_after_original_handle_closes() {
    positive(FileMtime::round_down(REQUESTED, 100).unwrap(), SELECTED);
}

#[cfg(target_os = "linux")]
#[test]
fn linux_keeps_unrounded_nanoseconds() {
    positive(FileMtime::exact(REQUESTED), REQUESTED);
}

#[cfg(windows)]
#[test]
fn windows_unrepresentable_exact_mtime_refuses_before_publication_marker() {
    let (_root, db, rt) = fixture();
    let host = rt.open_fleet_host(&db, InventoryLimits::default()).unwrap();
    let (_, sealed) = prepared(&host, &db, b"abc");
    let key = JobKey::from_job(sealed.snapshot().job());
    let candidate = sealed
        .prepare_commit_with_mtime(FileMtime::exact(REQUESTED))
        .unwrap();
    let error = candidate
        .attempt_local_publication()
        .err()
        .expect("rounded time cannot satisfy exact");
    assert!(
        error
            .to_string()
            .contains("cannot be represented exactly by target SystemTime"),
        "{error:#}"
    );
    let row = host.get(&key).unwrap().unwrap();
    assert_eq!(row.phase(), Phase::Committing);
    assert!(!row.is_publication_attempt());
    assert!(row.receipt().is_none());
    assert!(!Path::new(&row.job().destination_path).exists());
    assert_eq!(host.inventory().unwrap().recorded_usage(), (3, 1));
    host.close().unwrap();
}

#[test]
fn changed_mtime_after_marker_does_not_publish_or_release_debt() {
    let (_root, db, rt) = fixture();
    let host = rt.open_fleet_host(&db, InventoryLimits::default()).unwrap();
    let (_, sealed) = prepared(&host, &db, b"abc");
    let key = JobKey::from_job(sealed.snapshot().job());
    let candidate = sealed
        .prepare_commit_with_mtime(FileMtime::exact(SELECTED))
        .unwrap();
    let error = candidate
        .rename_between(
            |c| c.test_override_mtime(FileMtime::exact(SELECTED + 100)),
            |_| Ok(()),
            |_, _| Ok(()),
        )
        .err()
        .expect("mtime changed after marker");
    assert!(
        error.to_string().contains("mtime readback differs"),
        "{error:#}"
    );
    let row = host.get(&key).unwrap().unwrap();
    assert_eq!(row.phase(), Phase::CommitUnknown);
    assert!(
        row.is_publication_attempt()
            && row.target_observation().is_none()
            && row.receipt().is_none()
    );
    assert!(!Path::new(&row.job().destination_path).exists());
    assert_eq!(host.inventory().unwrap().recorded_usage(), (3, 1));
    host.close().unwrap();
}

#[test]
fn changed_mtime_after_rename_leaves_unknown_publication_with_full_debt() {
    let (_root, db, rt) = fixture();
    let host = rt.open_fleet_host(&db, InventoryLimits::default()).unwrap();
    let (_, sealed) = prepared(&host, &db, b"abc");
    let key = JobKey::from_job(sealed.snapshot().job());
    let candidate = sealed
        .prepare_commit_with_mtime(FileMtime::exact(SELECTED))
        .unwrap();
    let error = candidate
        .rename_between(
            |_| Ok(()),
            |c| c.test_override_mtime(FileMtime::exact(SELECTED + 100)),
            |_, _| Ok(()),
        )
        .err()
        .expect("mtime changed after rename");
    assert!(
        error.to_string().contains("mtime readback differs"),
        "{error:#}"
    );
    let row = host.get(&key).unwrap().unwrap();
    assert_eq!(row.phase(), Phase::CommitUnknown);
    assert!(
        row.is_publication_attempt()
            && row.target_observation().is_none()
            && row.receipt().is_none()
    );
    assert_eq!(std::fs::read(&row.job().destination_path).unwrap(), b"abc");
    assert_eq!(host.inventory().unwrap().recorded_usage(), (3, 1));
    host.close().unwrap();
}
