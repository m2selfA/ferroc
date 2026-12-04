use super::*;
use crate::fleet::{directory_catalog::DirectoryCatalog, directory_history, setup::SetupOffer};
use std::path::PathBuf;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CatalogFile {
    version: u16,
    catalog: PathBuf,
    catalog_id: String,
    ttl_ms: u64,
}

pub(crate) enum CatalogSelection {
    WaitingForDrain,
    Ready(directory_history::Member),
}

pub(super) struct RouteCatalog {
    membership: Arc<directory_history::Parent>,
    members: Vec<Approval>,
    next: usize,
    expires: Instant,
}

impl ApprovedDataRoutes {
    /// Only the relay operator can mount a fixed directory catalog. This is not
    /// either peer's file/clock approval and never signs a grant.
    pub fn load_directory(path: &Path) -> Result<Self> {
        super::super::fence::local_path(path)?;
        let raw = super::super::setup_config::read_bounded(path)?;
        let file: CatalogFile =
            serde_json::from_slice(&raw).context("invalid local relay catalog approval")?;
        ensure!(
            file.version == 1 && (1..=300_000).contains(&file.ttl_ms),
            "invalid relay catalog version/TTL"
        );
        let catalog = DirectoryCatalog::load(&file.catalog)?;
        ensure!(
            catalog.id() == file.catalog_id,
            "relay catalog id differs from local approval"
        );
        let wall = u64::try_from(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_millis(),
        )?;
        let options = catalog.options();
        ensure!(
            options.issued_at_ms <= wall && wall < options.deadline_ms,
            "relay catalog outside fixed time window"
        );
        let expires = Instant::now()
            .checked_add(Duration::from_millis(options.deadline_ms - wall))
            .context("relay catalog deadline overflow")?;
        let review = catalog.review();
        let devices = [
            review.constraints.source.device_id.clone(),
            review.constraints.target.device_id.clone(),
        ];
        let membership = directory_history::Parent::new(review.id(), catalog.plan())?;
        let mut members = Vec::with_capacity(catalog.plan().files().len());
        for i in 0..catalog.plan().files().len() {
            let (id, grant) = catalog.member(i)?;
            let approval = Approval {
                id,
                devices: devices.clone(),
                grant,
                ttl: Duration::from_millis(file.ttl_ms),
                resume_condition_digest: None,
            };
            approval.validate()?;
            members.push(approval);
        }
        Ok(Self {
            entries: Vec::new(),
            catalog: Some(RouteCatalog {
                membership,
                members,
                next: 0,
                expires,
            }),
        })
    }
}

impl RouteControl {
    pub(crate) fn catalog_configured(&self) -> bool {
        self.catalog_configured
    }

    /// Only the next preapproved round can be selected. No new entry or spent
    /// index is committed while the predecessor's original pair still exists.
    pub(crate) fn select_catalog_offer(
        &self,
        id: Uuid,
        source: &Peer,
        target: &Peer,
        offer: &SetupOffer,
        now: Instant,
    ) -> Result<CatalogSelection> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("DATA control poisoned"))?;
        ensure!(!state.closed, "DATA control stopped");
        let catalog = state
            .catalog
            .as_ref()
            .context("relay catalog not configured")?;
        ensure!(now < catalog.expires, "relay catalog expired");
        let next = catalog
            .members
            .get(catalog.next)
            .context("relay catalog exhausted")?;
        ensure!(
            next.id == id && next.devices == [source.device.clone(), target.device.clone()],
            "relay offer is not the next approved directory round/peer"
        );
        let supplied = offer.routing_grant()?;
        ensure!(
            supplied.lease_profile() == LeaseProfile::SingleOwner
                && supplied.job() == next.grant.job()
                && supplied.grant() == next.grant.grant(),
            "relay offer differs from the fixed directory grant"
        );
        if catalog.next > 0 {
            let previous = &state.entries[&catalog.members[catalog.next - 1].id];
            ensure!(
                !previous.failed && previous.activated,
                "prior directory route not activated or failed"
            );
            ensure!(
                previous
                    .catalog_peers
                    .as_ref()
                    .is_some_and(|p| &p[0] == source && &p[1] == target),
                "relay directory connection generation changed"
            );
            if previous.delivered != [true, true]
                || !previous.drain.as_ref().is_some_and(|d| d.drained())
            {
                return Ok(CatalogSelection::WaitingForDrain);
            }
        }
        let member = catalog.membership.select(catalog.next, id, &next.grant)?;
        let mut entry = Entry::new(Approval {
            id,
            devices: next.devices.clone(),
            grant: next.grant.clone(),
            ttl: next.ttl,
            resume_condition_digest: None,
        });
        entry.member = Some(member.clone());
        // A catalog is one parent in this explicit mount. The id keeps these
        // entries outside ordinary route accounting, as for native parents.
        entry.directory = Some(self.scope);
        entry.catalog_peers = Some([source.clone(), target.clone()]);
        entry.catalog_expires = Some(catalog.expires);
        ensure!(!state.entries.contains_key(&id), "directory route id spent");
        state.entries.insert(id, entry);
        state.catalog.as_mut().expect("checked catalog").next += 1;
        Ok(CatalogSelection::Ready(member))
    }
}
