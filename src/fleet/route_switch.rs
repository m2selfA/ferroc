//! Pre-DATA route choice for one job. At most one direct attempt and at most
//! one relay handoff; once DATA is admitted a replacement route is not
//! representable here, so a failure stays Interrupted or SettlementUnknown.
use super::route_strategy::{DirectAddresses, DirectFailure, FailureAction, RoutePhase, RoutePlan};
use anyhow::{Result, ensure};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwitchState {
    Start,
    DirectProbing,
    DirectAdmitted,
    RelayDecided,
    RelayCarrying,
    Stopped,
    Interrupted,
    SettlementUnknown,
}

#[derive(Debug)]
pub struct RouteSwitch {
    plan: RoutePlan,
    state: SwitchState,
    finish_sent: bool,
    direct_attempts: u8,
    handoffs: u8,
}

impl RouteSwitch {
    pub fn new(plan: RoutePlan) -> Self {
        Self {
            plan,
            state: SwitchState::Start,
            finish_sent: false,
            direct_attempts: 0,
            handoffs: 0,
        }
    }

    pub fn state(&self) -> SwitchState {
        self.state
    }

    pub fn plan(&self) -> &RoutePlan {
        &self.plan
    }

    pub fn direct_attempts(&self) -> u8 {
        self.direct_attempts
    }

    pub fn handoffs(&self) -> u8 {
        self.handoffs
    }

    /// Approve the first and only direct attempt. The pair is re-checked against
    /// this plan so a switch cannot adopt addresses approved by another plan.
    pub fn offer_direct(&mut self, addresses: DirectAddresses) -> Result<()> {
        ensure!(
            self.state == SwitchState::Start,
            "direct offer is only accepted before any attempt"
        );
        self.plan.require_direct_addresses(addresses)?;
        self.direct_attempts = 1;
        self.state = SwitchState::DirectProbing;
        Ok(())
    }

    /// The direct carrier reached READY. From here a failure is never a switch.
    pub fn direct_established(&mut self) -> Result<()> {
        ensure!(
            self.state == SwitchState::DirectProbing,
            "no direct attempt is active"
        );
        self.state = SwitchState::DirectAdmitted;
        Ok(())
    }

    /// Classify a failure before DATA. Only a pre-DATA connectivity failure may
    /// hand this job to the relay, and only once.
    pub fn direct_failed(&mut self, failure: DirectFailure) -> Result<FailureAction> {
        ensure!(
            self.state == SwitchState::DirectProbing,
            "no direct attempt is active"
        );
        let action = self
            .plan
            .classify_direct_failure(RoutePhase::ProbeOnly, failure);
        self.state = match action {
            FailureAction::RelayBeforeData => {
                ensure!(self.handoffs == 0, "relay handoff already used");
                self.handoffs = 1;
                SwitchState::RelayDecided
            }
            FailureAction::Stop => SwitchState::Stopped,
            FailureAction::Interrupted => SwitchState::Interrupted,
            FailureAction::SettlementUnknown => SwitchState::SettlementUnknown,
        };
        Ok(action)
    }

    /// The relay carrier is now the path for this job.
    pub fn relay_started(&mut self) -> Result<()> {
        ensure!(
            self.state == SwitchState::RelayDecided,
            "relay handoff was not decided"
        );
        self.state = SwitchState::RelayCarrying;
        Ok(())
    }

    /// DATA is on the wire. A later failure keeps its bytes and its debt.
    pub fn data_failed(&mut self, failure: DirectFailure) -> Result<FailureAction> {
        ensure!(
            matches!(
                self.state,
                SwitchState::DirectAdmitted
                    | SwitchState::RelayCarrying
                    | SwitchState::SettlementUnknown
            ),
            "DATA has not been admitted"
        );
        let phase = if self.finish_sent {
            RoutePhase::FinishMayHaveReachedPeer
        } else {
            RoutePhase::DataAdmitted
        };
        let action = self.plan.classify_direct_failure(phase, failure);
        self.state = match action {
            FailureAction::Interrupted => SwitchState::Interrupted,
            FailureAction::SettlementUnknown => SwitchState::SettlementUnknown,
            FailureAction::Stop => SwitchState::Stopped,
            FailureAction::RelayBeforeData => SwitchState::Interrupted,
        };
        Ok(action)
    }

    /// FINISH may already be with the peer: the result is unknown, not retried.
    pub fn finish_sent(&mut self) -> Result<()> {
        ensure!(
            matches!(
                self.state,
                SwitchState::DirectAdmitted | SwitchState::RelayCarrying
            ),
            "FINISH requires an admitted carrier"
        );
        self.finish_sent = true;
        self.state = SwitchState::SettlementUnknown;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fleet::route_strategy::RoutePreference;
    use crate::network::Network;
    use std::net::SocketAddr;
    use std::time::Duration;

    fn auto_plan(budget: Duration) -> RoutePlan {
        RoutePlan::new(&Network::direct(), RoutePreference::Auto, budget).unwrap()
    }

    fn direct_plan() -> RoutePlan {
        RoutePlan::new(
            &Network::direct(),
            RoutePreference::DirectOnly,
            Duration::from_secs(30),
        )
        .unwrap()
    }

    fn pair(plan: &RoutePlan) -> DirectAddresses {
        plan.approve_direct_addresses(
            SocketAddr::from(([10, 100, 11, 1], 0)),
            SocketAddr::from(([10, 100, 9, 114], 45_560)),
        )
        .unwrap()
    }

    #[test]
    fn auto_switches_to_relay_once_and_never_back() {
        let plan = auto_plan(Duration::from_secs(30));
        let addresses = pair(&plan);
        let mut switch = RouteSwitch::new(plan);
        switch.offer_direct(addresses).unwrap();
        assert_eq!(switch.state(), SwitchState::DirectProbing);
        assert_eq!(
            switch.direct_failed(DirectFailure::Unreachable).unwrap(),
            FailureAction::RelayBeforeData
        );
        assert_eq!(switch.state(), SwitchState::RelayDecided);
        assert_eq!(switch.handoffs(), 1);
        switch.relay_started().unwrap();
        assert_eq!(switch.state(), SwitchState::RelayCarrying);
        assert!(switch.direct_failed(DirectFailure::Unreachable).is_err());
        assert!(switch.offer_direct(addresses).is_err());
        assert_eq!(switch.handoffs(), 1);
    }

    #[test]
    fn direct_only_plan_stops_instead_of_switching() {
        let plan = direct_plan();
        let addresses = pair(&plan);
        let mut switch = RouteSwitch::new(plan);
        switch.offer_direct(addresses).unwrap();
        assert_eq!(
            switch.direct_failed(DirectFailure::Unreachable).unwrap(),
            FailureAction::Stop
        );
        assert_eq!(switch.state(), SwitchState::Stopped);
        assert_eq!(switch.handoffs(), 0);
    }

    #[test]
    fn relay_only_plan_never_accepts_direct_addresses() {
        let plan = RoutePlan::new(
            &Network::direct(),
            RoutePreference::RelayOnly,
            Duration::from_secs(10),
        )
        .unwrap();
        let mut switch = RouteSwitch::new(plan);
        let addresses = RoutePlan::new(
            &Network::direct(),
            RoutePreference::DirectOnly,
            Duration::from_secs(10),
        )
        .unwrap()
        .approve_direct_addresses(
            SocketAddr::from(([10, 100, 11, 1], 0)),
            SocketAddr::from(([10, 100, 9, 114], 45_560)),
        )
        .unwrap();
        assert!(switch.offer_direct(addresses).is_err());
        assert_eq!(switch.state(), SwitchState::Start);
        assert_eq!(switch.direct_attempts(), 0);
    }

    #[test]
    fn authentication_failure_is_never_a_connectivity_switch() {
        let plan = auto_plan(Duration::from_secs(30));
        let addresses = pair(&plan);
        let mut switch = RouteSwitch::new(plan);
        switch.offer_direct(addresses).unwrap();
        assert_eq!(
            switch
                .direct_failed(DirectFailure::AuthenticationRejected)
                .unwrap(),
            FailureAction::Stop
        );
        assert_eq!(switch.state(), SwitchState::Stopped);
        assert_eq!(switch.handoffs(), 0);
    }

    #[test]
    fn exhausted_probe_budget_stops_instead_of_switching() {
        let plan = auto_plan(Duration::from_millis(20));
        let addresses = pair(&plan);
        let mut switch = RouteSwitch::new(plan);
        switch.offer_direct(addresses).unwrap();
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(
            switch.direct_failed(DirectFailure::ProbeTimedOut).unwrap(),
            FailureAction::Stop
        );
        assert_eq!(switch.state(), SwitchState::Stopped);
    }

    #[test]
    fn admitted_data_failure_keeps_bytes_and_is_not_a_switch() {
        let plan = auto_plan(Duration::from_secs(30));
        let addresses = pair(&plan);
        let mut switch = RouteSwitch::new(plan);
        switch.offer_direct(addresses).unwrap();
        switch.direct_established().unwrap();
        assert_eq!(
            switch.data_failed(DirectFailure::Unreachable).unwrap(),
            FailureAction::Interrupted
        );
        assert_eq!(switch.state(), SwitchState::Interrupted);
        assert!(switch.relay_started().is_err());
    }

    #[test]
    fn finish_after_admitted_data_reports_unknown_settlement() {
        let plan = auto_plan(Duration::from_secs(30));
        let addresses = pair(&plan);
        let mut switch = RouteSwitch::new(plan);
        switch.offer_direct(addresses).unwrap();
        switch.direct_established().unwrap();
        switch.finish_sent().unwrap();
        assert_eq!(switch.state(), SwitchState::SettlementUnknown);
        assert_eq!(
            switch.data_failed(DirectFailure::Cancelled).unwrap(),
            FailureAction::SettlementUnknown
        );
    }

    #[test]
    fn approval_from_another_plan_does_not_consume_attempt() {
        let budget = Duration::from_secs(30);
        let foreign = pair(&auto_plan(budget));
        let local_plan = auto_plan(budget);
        let local = pair(&local_plan);
        let mut switch = RouteSwitch::new(local_plan);
        assert!(switch.offer_direct(foreign).is_err());
        assert_eq!(switch.state(), SwitchState::Start);
        assert_eq!(switch.direct_attempts(), 0);
        switch.offer_direct(local).unwrap();
        assert_eq!(switch.direct_attempts(), 1);
    }

    #[test]
    fn direct_attempt_is_single_and_requires_this_plans_approval() {
        let plan = auto_plan(Duration::from_secs(30));
        let addresses = pair(&plan);
        let mut switch = RouteSwitch::new(plan);
        switch.offer_direct(addresses).unwrap();
        assert!(switch.offer_direct(addresses).is_err());
        assert_eq!(switch.direct_attempts(), 1);

        let proxy = RoutePlan::new(
            &Network::proxy("http://127.0.0.1:8080").unwrap(),
            RoutePreference::Auto,
            Duration::from_secs(30),
        )
        .unwrap();
        let mut proxied = RouteSwitch::new(proxy);
        assert!(proxied.offer_direct(addresses).is_err());
        assert_eq!(proxied.direct_attempts(), 0);
    }
}
