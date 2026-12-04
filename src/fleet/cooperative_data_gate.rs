//! Test-only deterministic post-DATA gate; never compiled into production.
use std::{
    collections::BTreeMap,
    sync::{Mutex, OnceLock},
};
use tokio::sync::oneshot;
type Entry = (oneshot::Sender<u64>, oneshot::Receiver<()>);
fn gates() -> &'static Mutex<BTreeMap<[u8; 32], Entry>> {
    static G: OnceLock<Mutex<BTreeMap<[u8; 32], Entry>>> = OnceLock::new();
    G.get_or_init(|| Mutex::new(BTreeMap::new()))
}
pub(crate) struct Guard([u8; 32]);
impl Drop for Guard {
    fn drop(&mut self) {
        gates().lock().unwrap().remove(&self.0);
    }
}
pub(crate) fn hold(digest: [u8; 32]) -> (Guard, oneshot::Receiver<u64>, oneshot::Sender<()>) {
    let (hit, rx) = oneshot::channel();
    let (release, wait) = oneshot::channel();
    assert!(
        gates()
            .lock()
            .unwrap()
            .insert(digest, (hit, wait))
            .is_none()
    );
    (Guard(digest), rx, release)
}
pub(crate) async fn after_write(
    digest: [u8; 32],
    bytes: u64,
    until: tokio::time::Instant,
) -> anyhow::Result<()> {
    let entry = gates().lock().unwrap().remove(&digest);
    if let Some((hit, wait)) = entry {
        let _ = hit.send(bytes);
        tokio::time::timeout_at(until, wait).await??;
    }
    Ok(())
}
