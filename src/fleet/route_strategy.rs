//! Local route planning only. No sockets, grant, owner or automatic retry.
//! Not yet wired into the relay-only signed JobSpec or stock transfers.
use crate::network::Network;
use anyhow::{Context, Result, ensure};
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;
use tokio::time::Instant;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RoutePreference {
    RelayOnly,
    DirectOnly,
    #[default]
    Auto,
}

#[cfg(feature = "fleet-quic")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DirectAdmissionFailure {
    ProbeTimedOut,
    AuthenticationRejected,
    ListenerIdle,
    ListenerAdmissionIncomplete,
}

#[cfg(feature = "fleet-quic")]
impl std::fmt::Display for DirectAdmissionFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::ProbeTimedOut => "QUIC DATA connect deadline before certificate verification",
            Self::AuthenticationRejected => "QUIC peer authentication rejected",
            Self::ListenerIdle => "no incoming observed before cutoff",
            Self::ListenerAdmissionIncomplete => {
                "incoming observed but direct admission incomplete at cutoff"
            }
        })
    }
}

impl DirectFailure {
    /// Only the dialer can label a timeout as a connectivity failure.
    /// Listener-phase observations, unclassified timeouts and non-TLS
    /// transport violations fail closed.
    #[cfg(feature = "fleet-quic")]
    pub fn classify(error: &anyhow::Error) -> Self {
        use quinn::ConnectionError;
        let tls_alert = |code: quinn::TransportErrorCode| (0x100..0x200).contains(&u64::from(code));
        let admission = error.downcast_ref::<DirectAdmissionFailure>();
        if matches!(
            admission,
            Some(DirectAdmissionFailure::AuthenticationRejected)
        ) || error
            .chain()
            .any(|cause| match cause.downcast_ref::<ConnectionError>() {
                Some(ConnectionError::TransportError(transport)) => tls_alert(transport.code),
                Some(ConnectionError::ConnectionClosed(close)) => tls_alert(close.error_code),
                _ => false,
            })
        {
            return Self::AuthenticationRejected;
        }
        if matches!(admission, Some(DirectAdmissionFailure::ProbeTimedOut)) {
            Self::ProbeTimedOut
        } else {
            Self::ProtocolRejected
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DirectFailure {
    Unreachable,
    ProbeTimedOut,
    AuthenticationRejected,
    ProtocolRejected,
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoutePhase {
    ProbeOnly,
    DataAdmitted,
    FinishMayHaveReachedPeer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureAction {
    RelayBeforeData,
    Stop,
    Interrupted,
    SettlementUnknown,
}

/// One concrete local/peer pair approved for a direct probe or DATA carrier.
/// This local approval is bound to the issuing plan; it is not a peer claim.
/// The TLS leaf pin still proves peer identity; this only bounds destinations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DirectAddresses {
    plan_id: Uuid,
    local: SocketAddr,
    peer: SocketAddr,
}

impl DirectAddresses {
    pub fn local(self) -> SocketAddr {
        self.local
    }

    pub fn peer(self) -> SocketAddr {
        self.peer
    }
}

pub(super) fn unicast(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => !v4.is_unspecified() && !v4.is_multicast() && !v4.is_broadcast(),
        IpAddr::V6(v6) => !v6.is_unspecified() && !v6.is_multicast(),
    }
}

/// An absolute deadline shared by both route attempts. `direct_until()` is
/// only a probe budget; it never authorizes DATA or a relay handoff.
#[derive(Debug)]
pub struct RoutePlan {
    id: Uuid,
    preference: RoutePreference,
    deadline: Instant,
    direct_until: Option<Instant>,
}

impl RoutePlan {
    pub fn new(network: &Network, preference: RoutePreference, budget: Duration) -> Result<Self> {
        ensure!(
            (Duration::from_millis(1)..=Duration::from_secs(300)).contains(&budget),
            "invalid fleet route budget"
        );
        let now = Instant::now();
        let deadline = now
            .checked_add(budget)
            .context("fleet route deadline overflow")?;
        let direct_until = match (preference, network.allows_direct_udp()) {
            (RoutePreference::RelayOnly, _) | (RoutePreference::Auto, false) => None,
            (RoutePreference::DirectOnly, false) => {
                anyhow::bail!("direct fleet UDP is unavailable under the configured proxy policy")
            }
            (RoutePreference::DirectOnly, true) => Some(deadline),
            (RoutePreference::Auto, true) => Some(now + (budget / 2).min(Duration::from_secs(5))),
        };
        Ok(Self {
            id: Uuid::new_v4(),
            preference,
            deadline,
            direct_until,
        })
    }

    #[cfg(feature = "fleet-quic")]
    pub(super) fn local_id(&self) -> Uuid {
        self.id
    }

    pub fn deadline(&self) -> Instant {
        self.deadline
    }

    pub fn preference(&self) -> RoutePreference {
        self.preference
    }

    pub fn direct_until(&self) -> Option<Instant> {
        self.direct_until
    }

    fn direct_window_at(&self, now: Instant) -> Result<Instant> {
        let until = self
            .direct_until
            .context("local policy does not permit direct UDP")?;
        ensure!(now < until, "direct route probe deadline expired");
        Ok(until)
    }

    pub(super) fn require_direct_addresses(&self, addresses: DirectAddresses) -> Result<Instant> {
        self.require_direct_addresses_at(addresses, Instant::now())
    }

    fn require_direct_addresses_at(
        &self,
        addresses: DirectAddresses,
        now: Instant,
    ) -> Result<Instant> {
        ensure!(
            addresses.plan_id == self.id,
            "direct addresses were not approved by this plan"
        );
        self.direct_window_at(now)
    }

    /// Approve one concrete local/peer pair. A peer port of 0 means "any port
    /// from this exact peer IP", which is what an accepting listener can know
    /// before the client's ephemeral port exists.
    pub fn approve_direct_addresses(
        &self,
        local: SocketAddr,
        peer: SocketAddr,
    ) -> Result<DirectAddresses> {
        self.direct_window_at(Instant::now())?;
        ensure!(
            local.is_ipv4() == peer.is_ipv4(),
            "direct address family mismatch"
        );
        ensure!(
            unicast(local.ip()),
            "direct local address must be concrete unicast"
        );
        ensure!(
            unicast(peer.ip()),
            "direct peer address must be concrete unicast"
        );
        Ok(DirectAddresses {
            plan_id: self.id,
            local,
            peer,
        })
    }

    /// Describe failure without transferring authority. Once DATA is admitted,
    /// a replacement route would require a separate protocol and owner handoff.
    pub fn classify_direct_failure(
        &self,
        phase: RoutePhase,
        failure: DirectFailure,
    ) -> FailureAction {
        self.classify_at(phase, failure, Instant::now())
    }

    fn classify_at(
        &self,
        phase: RoutePhase,
        failure: DirectFailure,
        now: Instant,
    ) -> FailureAction {
        match phase {
            RoutePhase::FinishMayHaveReachedPeer => FailureAction::SettlementUnknown,
            RoutePhase::DataAdmitted => FailureAction::Interrupted,
            RoutePhase::ProbeOnly
                if self.preference == RoutePreference::Auto
                    && self.direct_until.is_some()
                    && now < self.deadline
                    && matches!(
                        failure,
                        DirectFailure::Unreachable | DirectFailure::ProbeTimedOut
                    ) =>
            {
                FailureAction::RelayBeforeData
            }
            RoutePhase::ProbeOnly => FailureAction::Stop,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use RoutePreference::{Auto, DirectOnly, RelayOnly};
    use std::time::Duration;

    #[cfg(feature = "fleet-quic")]
    #[test]
    fn protocol_error_and_diagnostic_text_do_not_allow_fallback() {
        let plan = RoutePlan::new(&Network::direct(), Auto, Duration::from_secs(10)).unwrap();
        for error in [
            anyhow::Error::new(quinn::ConnectionError::TransportError(
                quinn::TransportErrorCode::PROTOCOL_VIOLATION.into(),
            )),
            anyhow::anyhow!("QUIC DATA connect deadline"),
            anyhow::Error::new(quinn::ConnectionError::TimedOut),
        ] {
            let class = DirectFailure::classify(&error);
            assert_eq!(class, DirectFailure::ProtocolRejected, "{error:#}");
            assert_eq!(
                plan.classify_direct_failure(RoutePhase::ProbeOnly, class),
                FailureAction::Stop
            );
        }
    }

    #[test]
    fn explicit_proxies_never_probe_udp() {
        for network in [
            Network::proxy("http://127.0.0.1:8080").unwrap(),
            Network::proxy("socks5h://127.0.0.1:1080").unwrap(),
        ] {
            let budget = Duration::from_secs(20);
            let plan = RoutePlan::new(&network, Auto, budget).unwrap();
            assert_eq!(plan.direct_until(), None);
            assert_eq!(
                plan.classify_direct_failure(RoutePhase::ProbeOnly, DirectFailure::Unreachable),
                FailureAction::Stop
            );
            assert!(RoutePlan::new(&network, DirectOnly, budget).is_err());
            assert_eq!(
                RoutePlan::new(&network, RelayOnly, budget)
                    .unwrap()
                    .direct_until(),
                None
            );
        }
    }

    #[test]
    fn original_address_approval_expires_at_probe_cutoff() {
        let plan = RoutePlan::new(&Network::direct(), Auto, Duration::from_secs(10)).unwrap();
        let approval = plan
            .approve_direct_addresses(
                "127.0.0.1:0".parse().unwrap(),
                "127.0.0.1:43210".parse().unwrap(),
            )
            .unwrap();
        let cutoff = plan.direct_until().unwrap();
        assert_eq!(
            plan.require_direct_addresses_at(approval, cutoff - Duration::from_millis(1))
                .unwrap(),
            cutoff
        );
        assert!(plan.require_direct_addresses_at(approval, cutoff).is_err());
        assert!(
            plan.require_direct_addresses_at(approval, cutoff + Duration::from_millis(1))
                .is_err()
        );
        assert!(plan.deadline() > cutoff);
    }

    #[test]
    fn direct_addresses_require_concrete_same_family_unicast() {
        let plan = RoutePlan::new(&Network::direct(), Auto, Duration::from_secs(10)).unwrap();
        let lan = SocketAddr::from(([10, 100, 11, 1], 0));
        let peer = SocketAddr::from(([192, 168, 1, 105], 41_000));
        let pair = plan.approve_direct_addresses(lan, peer).unwrap();
        assert_eq!(pair.local(), lan);
        assert_eq!(pair.peer(), peer);
        assert!(
            plan.approve_direct_addresses(lan, SocketAddr::from(([192, 168, 1, 105], 0)))
                .is_ok()
        );
        for (local, peer) in [
            (lan, SocketAddr::from(([0, 0, 0, 0], 41_000))),
            (SocketAddr::from(([0, 0, 0, 0], 0)), peer),
            (lan, SocketAddr::from(([224, 0, 0, 1], 41_000))),
            (lan, SocketAddr::from(([255, 255, 255, 255], 41_000))),
            (lan, "[fe80::1]:41000".parse().unwrap()),
            ("[::1]:0".parse().unwrap(), peer),
        ] {
            assert!(
                plan.approve_direct_addresses(local, peer).is_err(),
                "{local} {peer}"
            );
        }
        let proxied = RoutePlan::new(
            &Network::proxy("http://127.0.0.1:8080").unwrap(),
            Auto,
            Duration::from_secs(10),
        )
        .unwrap();
        assert!(proxied.approve_direct_addresses(lan, peer).is_err());
    }

    #[test]
    fn default_auto_probes_only_under_direct_environment_policy() {
        const CHILD: &str = "FERROC_TEST_AUTO_ROUTE_CASE";
        let budget = Duration::from_secs(10);
        assert_eq!(RoutePreference::default(), Auto);
        if let Ok(case) = std::env::var(CHILD) {
            let network = Network::default();
            let allowed = matches!(case.as_str(), "no-proxy-config" | "global-bypass");
            let plan = RoutePlan::new(&network, RoutePreference::default(), budget).unwrap();
            assert_eq!(plan.direct_until().is_some(), allowed, "{case}");
            assert_eq!(
                RoutePlan::new(&network, DirectOnly, budget).is_ok(),
                allowed,
                "{case}"
            );
            assert!(
                RoutePlan::new(&Network::direct(), Auto, budget)
                    .unwrap()
                    .direct_until()
                    .is_some()
            );
            println!("AUTO-ROUTE-CHECKED: {case}");
            return;
        }
        for (case, vars) in [
            ("no-proxy-config", vec![]),
            (
                "https-proxy",
                vec![("HTTPS_PROXY", "http://127.0.0.1:8080")],
            ),
            (
                "socks-proxy",
                vec![("all_proxy", "socks5h://127.0.0.1:1080")],
            ),
            ("malformed-proxy", vec![("http_proxy", "not a proxy")]),
            (
                "host-exception",
                vec![
                    ("HTTPS_PROXY", "http://127.0.0.1:8080"),
                    ("NO_PROXY", "localhost"),
                ],
            ),
            (
                "global-bypass",
                vec![("HTTPS_PROXY", "http://127.0.0.1:8080"), ("NO_PROXY", "*")],
            ),
            (
                "dedicated-proxy",
                vec![("FERROC_PROXY", "http://127.0.0.1:8080"), ("NO_PROXY", "*")],
            ),
        ] {
            let mut child = std::process::Command::new(std::env::current_exe().unwrap());
            crate::network::test_without_proxy_env(&mut child);
            let result = child
                .args([
                    "fleet::route_strategy::tests::default_auto_probes_only_under_direct_environment_policy",
                    "--exact",
                    "--nocapture",
                ])
                .env(CHILD, case)
                .envs(vars)
                .output()
                .unwrap();
            let output = String::from_utf8_lossy(&result.stdout);
            assert!(
                result.status.success() && output.contains(&format!("AUTO-ROUTE-CHECKED: {case}")),
                "{case}: {output}\n{}",
                String::from_utf8_lossy(&result.stderr)
            );
        }
    }

    #[test]
    fn auto_falls_back_only_for_pre_data_connectivity_and_remaining_budget() {
        let network = Network::direct();
        let plan = RoutePlan::new(&network, Auto, Duration::from_secs(10)).unwrap();
        let probe = plan.direct_until().unwrap();
        assert_eq!(plan.deadline() - probe, Duration::from_secs(5));
        for failure in [
            DirectFailure::Unreachable,
            DirectFailure::ProbeTimedOut,
            DirectFailure::AuthenticationRejected,
            DirectFailure::ProtocolRejected,
            DirectFailure::Cancelled,
        ] {
            let expected = if matches!(
                failure,
                DirectFailure::Unreachable | DirectFailure::ProbeTimedOut
            ) {
                FailureAction::RelayBeforeData
            } else {
                FailureAction::Stop
            };
            assert_eq!(
                plan.classify_at(RoutePhase::ProbeOnly, failure, probe),
                expected
            );
            assert_eq!(
                plan.classify_at(RoutePhase::ProbeOnly, failure, plan.deadline()),
                FailureAction::Stop
            );
            assert_eq!(
                plan.classify_at(RoutePhase::DataAdmitted, failure, probe),
                FailureAction::Interrupted
            );
            assert_eq!(
                plan.classify_at(RoutePhase::FinishMayHaveReachedPeer, failure, probe),
                FailureAction::SettlementUnknown
            );
        }
    }

    #[test]
    fn forced_routes_do_not_switch_and_the_task_deadline_cannot_be_extended() {
        let network = Network::direct();
        let budget = Duration::from_secs(300);
        let relay = RoutePlan::new(&network, RelayOnly, budget).unwrap();
        assert_eq!(relay.direct_until(), None);
        let direct = RoutePlan::new(&network, DirectOnly, budget).unwrap();
        assert_eq!(direct.direct_until(), Some(direct.deadline()));
        assert_eq!(
            direct.classify_direct_failure(RoutePhase::ProbeOnly, DirectFailure::Unreachable),
            FailureAction::Stop
        );
        let short = RoutePlan::new(&network, Auto, Duration::from_millis(10)).unwrap();
        assert_eq!(
            short.deadline() - short.direct_until().unwrap(),
            Duration::from_millis(5)
        );
        for invalid in [Duration::ZERO, budget + Duration::from_millis(1)] {
            assert!(RoutePlan::new(&network, Auto, invalid).is_err());
        }
    }
}
