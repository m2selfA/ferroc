//! Experimental fleet/1 peer-record primitives, NOT an enabled transfer service.
//!
//! Explicitly provisioned agents can drive DATA and local MCP task tools;
//! default builds/agents and unconfigured GUI do not enable them. Record crypto uses
//! approved pins; identity persists protected keys/explicit approvals, and journal
//! attaches to existing SQLite for metadata. Operational enrollment/pairing and
//! production transport/lifecycle integration are pending. Local receiver commit
//! and typed source observations remain candidate components. A published stage alone
//! is not a durable protocol receipt.
//! See the P0 contract for remaining integration gates.
pub mod admin_cli;
pub mod adopt_stage;
pub mod allocation;
pub mod auth;
pub mod checkpoint_readback;
pub mod control;
pub mod crypto;
#[cfg(any(windows, target_os = "linux"))]
pub mod directory_apply;
#[cfg(any(windows, target_os = "linux"))]
pub(crate) mod directory_capacity;
#[cfg(any(windows, target_os = "linux"))]
mod directory_capacity_index;
#[cfg(any(windows, target_os = "linux"))]
mod directory_capacity_set;
#[cfg(any(windows, target_os = "linux"))]
pub mod directory_catalog;
pub mod directory_cli;
pub(crate) mod directory_history;
pub mod directory_observation;
pub mod directory_plan;
#[cfg(any(windows, target_os = "linux"))]
pub mod directory_scope;
pub mod directory_service;
#[cfg(windows)]
pub(crate) mod discard_empty;
#[cfg(windows)]
pub(crate) mod discard_received;
pub(crate) mod disposal_plan;
pub mod fence;
#[cfg(any(windows, target_os = "linux"))]
pub mod file_mtime;
#[cfg(all(test, windows, feature = "gui"))]
#[path = "gui_peer_tests.rs"]
mod gui_peer_tests;
pub(crate) mod history_mcp;
pub mod history_query;
pub mod history_query_backend;
pub mod host;
pub mod identity;
mod identity_protection;
#[cfg(windows)]
mod identity_windows;
pub mod inventory;
#[cfg(feature = "fleet-core")]
pub mod inventory_cli;
pub mod issuance;
pub mod job;
pub mod journal;
pub mod lease;
#[cfg(target_os = "linux")]
pub(crate) mod linux_stage;
pub mod local_rounds;
pub mod manifest;
pub mod manifest_scan;
pub mod manifest_view;
pub(crate) mod mcp_transfer;
// Also used by the GUI-independent controller in fleet-core-only builds.
pub mod operator_approval;
pub mod peer_stop;
pub mod protocol;
pub mod ranges;
pub mod reconcile;
pub mod recovery_proposal;
pub mod relay_channel;
pub mod relay_io;
#[cfg(feature = "fleet-core")]
pub mod release_cli;
pub mod renewal;
#[cfg(feature = "fleet-core")]
pub mod resume_admission;
pub mod resume_condition;
pub mod resume_lease;
pub(crate) mod resume_route;
pub mod route_control;
pub mod setup;
pub mod setup_agent;
pub(crate) mod setup_broker;
pub mod setup_config;
pub mod setup_lease;
pub mod setup_resume;
pub mod source;
pub mod source_file;
pub mod source_history_cli;
pub mod source_task_journal;
pub mod source_window;
pub mod stage;
pub mod state;
pub mod sync_exec;
pub mod sync_grant;
pub mod sync_plan;
pub mod sync_run;
pub(crate) mod target_directories;
pub mod target_preflight;
pub mod transfer_tasks;
pub(crate) mod transport_driver;

#[cfg(test)]
mod tests;

#[cfg(feature = "fleet-core")]
pub mod candidate;
#[cfg(feature = "fleet-quic")]
pub mod candidate_exchange;
#[cfg(feature = "fleet-quic")]
pub mod quic_probe;
#[cfg(feature = "fleet-quic")]
pub mod retirement_vote;
#[cfg(feature = "fleet-core")]
pub mod route_strategy;
#[cfg(feature = "fleet-core")]
pub mod route_switch;
#[cfg(feature = "fleet-core")]
pub mod stun;

#[cfg(all(test, feature = "fleet-core"))]
#[path = "route_policy_tests.rs"]
mod route_policy_tests;
