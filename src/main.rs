use anyhow::{Context, Result, bail, ensure};
use clap::{Parser, Subcommand};
#[cfg(feature = "fleet-core")]
use ferroc::fleet::{
    history_query::{HistoryQueryPeer, HistorySource, HistoryTaskSelector},
    source_task_journal::SourceTaskJournal,
};
use ferroc::{
    config::Policy,
    network::Network,
    runtime::Runtime,
    transport::{self, Credentials},
};
use std::{path::PathBuf, sync::Arc};

#[derive(Parser)]
#[command(
    version,
    about = "ferroc — Ferrum + Commander. Native Rust MCP tools and BRC-compatible outbound agent."
)]
struct Cli {
    /// Allowed file roots (repeatable). Defaults to the current directory, never all disks.
    #[arg(long, global = true)]
    allow_dir: Vec<PathBuf>,
    /// Enable unrestricted user-level shell execution. Directory policy is NOT a shell sandbox.
    #[arg(long, global = true)]
    allow_shell: bool,
    /// Explicitly enable encrypted transfers (already the default). Provider sees size/timing.
    #[arg(long, global = true, conflicts_with = "no_transfers")]
    allow_transfers: bool,
    /// Disable all encrypted transfer tools for this process.
    #[arg(long, global = true)]
    no_transfers: bool,
    #[command(subcommand)]
    command: Commands,
}
#[derive(Subcommand)]
enum Commands {
    /// LOCAL fleet identity/peer/endpoint setup only (no transfer or network).
    #[cfg(feature = "fleet-core")]
    Fleet(ferroc::fleet::admin_cli::FleetArgs),
    /// LOCAL generate unapproved review cards, relay config and send_file arguments.
    #[cfg(feature = "fleet-core")]
    FleetOperatorDraft {
        /// Existing exact description; its grant and deadline are preserved.
        #[arg(long, required_unless_present = "request", conflicts_with = "request")]
        description: Option<PathBuf>,
        /// Simple local job request; generate internal IDs once and share the output.
        #[arg(
            long,
            required_unless_present = "description",
            conflicts_with = "description"
        )]
        request: Option<PathBuf>,
    },
    /// LOCAL read-only directory scan/checksum dry-run; no apply or network.
    #[cfg(feature = "fleet-core")]
    FleetDir(ferroc::fleet::directory_cli::DirectoryArgs),
    /// LOCAL read-only fleet obligation view; no admission, release or network.
    #[cfg(feature = "fleet-core")]
    FleetInventory(ferroc::fleet::inventory_cli::InventoryArgs),
    /// LOCAL source recovery-history selection; no transfer, state update or network.
    #[cfg(feature = "fleet-core")]
    FleetSourceHistory(ferroc::fleet::source_history_cli::SourceHistoryArgs),
    /// LOCAL explicit recovery of a STOPPED owner's absent allocation; no network.
    #[cfg(feature = "fleet-core")]
    FleetRelease(ferroc::fleet::release_cli::ReleaseArgs),
    /// Serve local MCP over newline-delimited JSON-RPC on stdio.
    Stdio {
        /// Explicitly load a local query-only History MCP provision. No pairing or auto-query.
        #[cfg(feature = "fleet-core")]
        #[arg(long, requires = "home")]
        fleet_setup: Option<PathBuf>,
        /// Existing paired home containing device.json; read-only in stdio mode.
        #[cfg(feature = "fleet-core")]
        #[arg(long, requires = "fleet_setup")]
        home: Option<PathBuf>,
    },
    /// Native Rust relay preview: SQLite, OAuth/PKCE, remote MCP and Web admin.
    Relay {
        #[arg(long, default_value = "127.0.0.1:3210")]
        bind: std::net::SocketAddr,
        #[arg(long, env = "FERROC_PUBLIC_URL")]
        public_url: String,
        #[arg(long, default_value = "ferroc-relay.sqlite")]
        db: PathBuf,
        #[arg(long, env = "FERROC_ADMIN_PASSWORD", hide_env_values = true)]
        admin_password: String,
        /// Enable candidate setup control on existing /ws only (no DATA routes).
        #[cfg(feature = "fleet-core")]
        #[arg(long)]
        fleet_setup: bool,
        /// Explicit LOCAL DATA routing approvals on this same relay. No file authority.
        #[cfg(feature = "fleet-core")]
        #[arg(long, requires = "fleet_setup")]
        fleet_data_config: Option<PathBuf>,
        /// LOCAL fixed directory catalog routing approval, not file or grant authority.
        #[cfg(all(feature = "fleet-core", any(windows, target_os = "linux")))]
        #[arg(long, requires = "fleet_setup", conflicts_with = "fleet_data_config")]
        fleet_directory_routes: Option<PathBuf>,
        /// Explicit history-query forwarding on this same relay/listener.
        #[cfg(feature = "fleet-core")]
        #[arg(long)]
        fleet_history: bool,
    },
    /// Print the implemented tool definitions (not the upstream full feature set).
    Tools,
    /// Execute one tool locally. Output is an MCP ToolResult; tool errors exit 1.
    Call {
        tool: String,
        #[arg(default_value = "{}")]
        args: String,
    },
    /// Connect outbound to an existing BRC relay. No listening port or extra relay service.
    Agent {
        #[arg(long, env = "FERROC_RELAY")]
        relay: Option<String>,
        #[arg(long, env = "FERROC_NAME", default_value = "ferroc")]
        name: String,
        /// Prefer FERROC_TOKEN over command-line secrets. Explicit tokens are not persisted.
        #[arg(long, env = "FERROC_TOKEN", hide_env_values = true)]
        token: Option<String>,
        #[arg(long, env = "FERROC_DEVICE_ID")]
        device_id: Option<String>,
        /// Separate credential directory; never reads or writes ~/.brc.
        #[arg(long, env = "FERROC_HOME")]
        home: Option<PathBuf>,
        /// Outbound HTTP/HTTPS/SOCKS5/SOCKS5h proxy for pairing, WS and transfers. Prefer FERROC_PROXY for credentials.
        #[arg(long, conflicts_with = "no_proxy")]
        proxy: Option<String>,
        /// Force direct connections; overrides FERROC_PROXY and standard proxy environment variables.
        #[arg(long)]
        no_proxy: bool,
        /// Additional PEM CA bundle trusted for BOTH proxy TLS and relay/provider TLS; validation stays enabled.
        #[arg(long, env = "FERROC_CA_CERT", hide_env_values = true)]
        ca_cert: Option<PathBuf>,
        /// Fail on first disconnect, useful for supervised execution and diagnostics.
        #[arg(long)]
        once: bool,
        /// Explicit LOCAL setup provisioning (fleet-core builds only). Absent means
        /// the stock agent: no capability flag and no setup backend.
        #[cfg(feature = "fleet-core")]
        #[arg(long, env = "FERROC_FLEET_SETUP")]
        fleet_setup: Option<PathBuf>,
        /// LOCAL approved read-only directory aliases; no remote path selection.
        #[cfg(feature = "fleet-core")]
        #[arg(long, conflicts_with = "fleet_setup")]
        fleet_directory_config: Option<PathBuf>,
        /// LOCAL directory target confirmation file. Existing setup trust is required.
        #[cfg(all(feature = "fleet-core", any(windows, target_os = "linux")))]
        #[arg(
            long,
            requires = "fleet_setup",
            conflicts_with = "fleet_directory_config"
        )]
        fleet_directory_target: Option<PathBuf>,
        /// Start one locally approved directory source run; Ctrl+C requests stop.
        #[cfg(all(feature = "fleet-core", any(windows, target_os = "linux")))]
        #[arg(long, requires = "fleet_setup", conflicts_with_all = ["fleet_directory_target", "fleet_directory_config"])]
        fleet_directory_source: Option<PathBuf>,
    },
}

/// Absent provisioning keeps the stock agent byte-identical in behaviour.
async fn run_agent(
    runtime: Arc<Runtime>,
    creds: &transport::Credentials,
    once: bool,
    #[cfg(feature = "fleet-core")] fleet_setup: Option<PathBuf>,
    _history_stop: tokio::sync::watch::Receiver<bool>,
    _graceful_agent_active: &std::sync::atomic::AtomicBool,
) -> Result<()> {
    #[cfg(feature = "fleet-core")]
    if let Some(path) = fleet_setup {
        let provision = std::sync::Arc::new(ferroc::fleet::setup_config::SetupProvision::load(
            &path,
            &creds.device_id,
        )?);
        ensure!(
            !provision.mcp_history_requested(),
            "history MCP mode requires the configured GUI local HTTP MCP host"
        );
        if let Some(plan) = provision.history_retry_plan() {
            ensure!(!once, "--once cannot be combined with a history retry plan");
            let ids = plan.request_ids().to_vec();
            let budget = plan.budget();
            _graceful_agent_active.store(true, std::sync::atomic::Ordering::SeqCst);
            return transport::run_history_v2_with_retry_until(
                &runtime.policy,
                creds,
                &ids,
                budget,
                move |attempt_runtime, _request_id| {
                    let provision = provision.clone();
                    async move {
                        let (_, role, _, database, local) = provision
                            .history_round()?
                            .context("history retry requires a configured history round")?;
                        let peer = HistoryQueryPeer {
                            device: local.peer.device.clone(),
                            fingerprint: local.peer.fingerprint.clone(),
                            slot: local.peer.slot,
                        };
                        let scope =
                            attempt_runtime.open_fleet_history_queries(local.identity, peer)?;
                        let job = local.job;
                        match role {
                            ferroc::fleet::setup_config::RoleFile::Source => {
                                let approval = scope.approve_source(
                                    job.clone(),
                                    HistoryTaskSelector::Job {
                                        transfer_id: job.transfer_id,
                                        file_id: job.file_id,
                                    },
                                    HistorySource::Existing(&database),
                                )?;
                                let journal = Arc::new(SourceTaskJournal::open(&database)?);
                                Ok(transport::HistoryRetryApproval::Source {
                                    scope,
                                    approval,
                                    journal,
                                })
                            }
                            ferroc::fleet::setup_config::RoleFile::Target => {
                                let approval = scope.approve_target_history(job, &database)?;
                                Ok(transport::HistoryRetryApproval::Target { scope, approval })
                            }
                        }
                    }
                },
                _history_stop,
            )
            .await;
        }
        if provision.mcp_transfer_requested() {
            runtime.open_fleet_mcp(provision.clone(), 8)?;
        }
        let history = if let Some((_round_id, role, request_id, database, local)) =
            provision.history_round()?
        {
            let peer = HistoryQueryPeer {
                device: local.peer.device.clone(),
                fingerprint: local.peer.fingerprint.clone(),
                slot: local.peer.slot,
            };
            let scope = runtime.open_fleet_history_queries(local.identity.clone(), peer)?;
            let job = local.job;
            let approval = match role {
                ferroc::fleet::setup_config::RoleFile::Source => scope.approve_source(
                    job.clone(),
                    HistoryTaskSelector::Job {
                        transfer_id: job.transfer_id,
                        file_id: job.file_id,
                    },
                    HistorySource::Existing(&database),
                )?,
                ferroc::fleet::setup_config::RoleFile::Target => {
                    scope.approve_target_history(job, &database)?
                }
            };
            let source_journal = match role {
                ferroc::fleet::setup_config::RoleFile::Source => {
                    let journal = Arc::new(SourceTaskJournal::open(&database)?);
                    approval.reserve_source_request(request_id, &journal)?;
                    Some(journal)
                }
                ferroc::fleet::setup_config::RoleFile::Target => None,
            };
            let (backend, outbox) = runtime.open_fleet_history_backend(scope)?;
            let consumption_proof = provision.history_consumption_proof();
            let result = match (role, consumption_proof) {
                (ferroc::fleet::setup_config::RoleFile::Source, false) => {
                    backend.start_source(request_id, approval)?
                }
                (ferroc::fleet::setup_config::RoleFile::Target, false) => {
                    backend.arm_target(request_id, approval)?
                }
                (ferroc::fleet::setup_config::RoleFile::Source, true) => {
                    backend.start_source_with_consumption(request_id, approval)?
                }
                (ferroc::fleet::setup_config::RoleFile::Target, true) => {
                    backend.arm_target_with_consumption(request_id, approval)?
                }
            };
            let mut session = if consumption_proof {
                transport::HistorySession::new_with_consumption(backend, outbox)?
            } else {
                transport::HistorySession::new(backend, outbox)?
            }
            .with_completion(result)
            .with_report_request_id(request_id);
            if let Some(journal) = source_journal {
                session = session.with_source_history(journal);
            }
            Some(session)
        } else {
            None
        };
        if let Some(history) = history {
            return transport::run_with_history(runtime, creds, history, once).await;
        }
        return transport::run_with_setup(runtime, creds, &provision, once).await;
    }
    transport::run(runtime, creds, once).await
}
#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let roots = if cli.allow_dir.is_empty() {
        vec![std::env::current_dir()?]
    } else {
        cli.allow_dir
    };
    let mut policy = Policy::new(roots, cli.allow_shell)?;
    policy.allow_transfers = cli.allow_transfers || !cli.no_transfers;
    if let Commands::Agent {
        proxy,
        no_proxy,
        ca_cert,
        ..
    } = &cli.command
    {
        let dedicated = if *no_proxy || proxy.is_some() {
            None
        } else {
            match std::env::var("FERROC_PROXY") {
                Ok(v) => Some(v),
                Err(std::env::VarError::NotPresent) => None,
                Err(std::env::VarError::NotUnicode(_)) => {
                    bail!("FERROC_PROXY must be valid Unicode (value omitted)")
                }
            }
        };
        let mut network = Network::select(proxy.as_deref(), *no_proxy, dedicated.as_deref())?;
        if let Some(path) = ca_cert {
            network = network.with_ca_file(path)?;
        }
        policy.network = network;
    }
    let runtime = Arc::new(Runtime::new(policy));
    let is_relay = matches!(&cli.command, Commands::Relay { .. });
    let (history_stop, history_stop_rx) = tokio::sync::watch::channel(false);
    let graceful_agent_active = std::sync::atomic::AtomicBool::new(false);
    let run = async {
        match cli.command {
            #[cfg(feature = "fleet-core")]
            Commands::Fleet(args) => {
                ensure!(
                    runtime.policy.allow_transfers,
                    "fleet configuration disabled by --no-transfers"
                );
                println!(
                    "{}",
                    serde_json::to_string_pretty(&ferroc::fleet::admin_cli::run(args)?)?
                );
            }
            #[cfg(feature = "fleet-core")]
            Commands::FleetOperatorDraft {
                description,
                request,
            } => {
                let value = match (description, request) {
                    (Some(path), None) => ferroc::fleet::operator_approval::draft_pair(&path)?,
                    (None, Some(path)) => ferroc::fleet::operator_approval::draft_request(&path)?,
                    _ => anyhow::bail!("choose exactly one operator description or request"),
                };
                println!("{}", serde_json::to_string_pretty(&value)?);
            }
            #[cfg(feature = "fleet-core")]
            Commands::FleetDir(args) => {
                ferroc::fleet::directory_cli::run(&runtime, args, &mut std::io::stdout().lock())?;
            }
            #[cfg(feature = "fleet-core")]
            Commands::FleetRelease(args) => {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&ferroc::fleet::release_cli::run(
                        &runtime, args
                    )?)?
                );
            }
            #[cfg(feature = "fleet-core")]
            Commands::FleetInventory(args) => {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&ferroc::fleet::inventory_cli::run(
                        &runtime, args
                    )?)?
                );
            }
            #[cfg(feature = "fleet-core")]
            Commands::FleetSourceHistory(args) => {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&ferroc::fleet::source_history_cli::run(
                        &runtime, args
                    )?)?
                );
            }
            Commands::Tools => println!(
                "{}",
                serde_json::to_string_pretty(&ferroc::runtime::tools())?
            ),
            Commands::Stdio {
                #[cfg(feature = "fleet-core")]
                fleet_setup,
                #[cfg(feature = "fleet-core")]
                home,
            } => {
                #[cfg(feature = "fleet-core")]
                if let Some(path) = fleet_setup {
                    let home = home.context("--home is required for explicit history MCP")?;
                    let credentials = transport::load_credentials(&home.join("device.json"))
                        .await?
                        .context("existing paired credentials are required; stdio does not pair")?;
                    let provision = Arc::new(ferroc::fleet::setup_config::SetupProvision::load(
                        &path,
                        &credentials.device_id,
                    )?);
                    ensure!(
                        provision.mcp_history_requested(),
                        "stdio --fleet-setup requires history.mcp enabled in the local provision"
                    );
                    runtime.open_fleet_history_mcp(provision, Arc::new(credentials))?;
                }
                // The common main epilogue stops and drains Runtime-owned work
                // after EOF, a broken stdio pipe, or a tool-server error.
                ferroc::stdio::serve(runtime.clone()).await?;
            }
            Commands::Relay {
                bind,
                public_url,
                db,
                admin_password,
                #[cfg(feature = "fleet-core")]
                fleet_setup,
                #[cfg(feature = "fleet-core")]
                fleet_data_config,
                #[cfg(all(feature = "fleet-core", any(windows, target_os = "linux")))]
                fleet_directory_routes,
                #[cfg(feature = "fleet-core")]
                fleet_history,
            } => {
                #[cfg(feature = "fleet-core")]
                let routes = fleet_data_config
                    .as_deref()
                    .map(ferroc::fleet::route_control::ApprovedDataRoutes::load)
                    .transpose()?;
                #[cfg(all(feature = "fleet-core", any(windows, target_os = "linux")))]
                let routes = match fleet_directory_routes {
                    Some(path) => Some(
                        ferroc::fleet::route_control::ApprovedDataRoutes::load_directory(&path)?,
                    ),
                    None => routes,
                };
                let relay = ferroc::relay::Relay::new(&db, &public_url, &admin_password)?;
                let listener = tokio::net::TcpListener::bind(bind).await?;
                eprintln!(
                    "ferroc native relay preview listening on {}",
                    listener.local_addr()?
                );
                let shutdown = relay.clone();
                #[cfg(feature = "fleet-core")]
                let router = if let Some(routes) = routes {
                    relay.router_with_approved_routes(routes)
                } else if fleet_history {
                    relay.router_with_history()
                } else if fleet_setup {
                    relay.router_with_setup()
                } else {
                    relay.router()
                };
                #[cfg(not(feature = "fleet-core"))]
                let router = relay.router();
                axum::serve(listener, router)
                    .with_graceful_shutdown(async move {
                        let _ = tokio::signal::ctrl_c().await;
                        shutdown.disconnect_all();
                    })
                    .await?;
            }
            Commands::Call { tool, args } => {
                let result = runtime.call(&tool, serde_json::from_str(&args)?).await;
                println!("{}", serde_json::to_string_pretty(&result)?);
                if result.is_error == Some(true) {
                    bail!("tool failed");
                }
            }
            Commands::Agent {
                relay,
                name,
                token,
                device_id,
                home,
                once,
                proxy: _,
                no_proxy: _,
                ca_cert: _,
                #[cfg(feature = "fleet-core")]
                fleet_setup,
                #[cfg(feature = "fleet-core")]
                fleet_directory_config,
                #[cfg(all(feature = "fleet-core", any(windows, target_os = "linux")))]
                fleet_directory_target,
                #[cfg(all(feature = "fleet-core", any(windows, target_os = "linux")))]
                fleet_directory_source,
            } => {
                eprintln!(
                    "agent outbound network: {}",
                    runtime.policy.network.describe()
                );
                let home = home
                    .or_else(|| {
                        std::env::var_os("USERPROFILE")
                            .or_else(|| std::env::var_os("HOME"))
                            .map(|p| PathBuf::from(p).join(".ferroc"))
                    })
                    .context("set --home or FERROC_HOME")?;
                let path = home.join("device.json");
                let creds = if let Some(token) = token {
                    let relay = relay.context("--token requires --relay")?;
                    let id = device_id.context("--token requires --device-id")?;
                    ensure!(
                        !token.is_empty() && !id.is_empty(),
                        "token and device id must not be empty"
                    );
                    Credentials {
                        relay_url: transport::relay_url(&relay)?.to_string(),
                        device_id: id,
                        device_token: token,
                        name,
                        paired_at: "manual".into(),
                    }
                } else if let Some(saved) = transport::load_credentials(&path).await? {
                    if let Some(relay) = relay {
                        ensure!(
                            transport::relay_url(&relay)?
                                == transport::relay_url(&saved.relay_url)?,
                            "saved credentials belong to another relay; use another --home"
                        );
                    }
                    transport::relay_url(&saved.relay_url)?;
                    saved
                } else {
                    #[cfg(feature = "fleet-core")]
                    ensure!(
                        fleet_setup.is_none(),
                        "--fleet-setup requires existing paired credentials; pair without setup first"
                    );
                    #[cfg(feature = "fleet-core")]
                    ensure!(
                        fleet_directory_config.is_none(),
                        "directory provisioning requires existing paired credentials; pair first"
                    );
                    let relay =
                        relay.context("no saved credentials; specify --relay <HTTPS URL>")?;
                    transport::pair_with_network(&relay, &name, &path, &runtime.policy.network)
                        .await?
                };
                #[cfg(feature = "fleet-core")]
                if let Some(path) = fleet_directory_config {
                    let config = ferroc::fleet::directory_service::DirectoryConfig::load(
                        &path,
                        &creds.device_id,
                    )?;
                    runtime.open_fleet_directory(config)?;
                }
                #[cfg(all(feature = "fleet-core", any(windows, target_os = "linux")))]
                if let Some(approval) = fleet_directory_source {
                    use ferroc::fleet::{
                        directory_catalog::ConfirmedDirectorySource, setup_config::SetupProvision,
                        sync_run::RunState,
                    };
                    use std::io::Write;
                    ensure!(
                        runtime.policy.allow_transfers,
                        "directory source disabled by --no-transfers"
                    );
                    let setup = fleet_setup
                        .as_deref()
                        .context("directory source requires --fleet-setup")?;
                    let provision = Arc::new(SetupProvision::load_directory_source(
                        setup,
                        &creds.device_id,
                    )?);
                    runtime.open_fleet_directory_source(provision.clone())?;
                    let source = ConfirmedDirectorySource::load_local(
                        &approval,
                        &runtime,
                        &creds.device_id,
                    )?;
                    let planned_directories = source.planned_directories();
                    graceful_agent_active.store(true, std::sync::atomic::Ordering::SeqCst);
                    return transport::run_with_directory_source_until(runtime.clone(), &creds, &provision, source, |status| {
                        let state = match status.state {
                            RunState::Running => "running", RunState::Blocked => "blocked",
                            RunState::Cancelled => "cancelled", RunState::Complete => "complete",
                        };
                        let mut stdout = std::io::stdout().lock();
                        writeln!(stdout, "{}", serde_json::json!({
                            "event":"fleetDirectorySourceStatus", "version":1, "state":state,
                            "planned":status.planned, "settled":status.settled, "failed":status.failed,
                            "cancelled":status.cancelled, "settledBytes":status.settled_bytes,
                            "plannedDirectories":planned_directories,
                            "targetDirectoryPreparationObserved":false,
                            "remoteCleanupConfirmed":false,
                        }))?;
                        stdout.flush()?;
                        Ok(())
                    }, history_stop_rx).await;
                }
                #[cfg(all(feature = "fleet-core", any(windows, target_os = "linux")))]
                if let Some(approval) = fleet_directory_target {
                    ensure!(
                        runtime.policy.allow_transfers,
                        "directory target disabled by --no-transfers"
                    );
                    let setup = fleet_setup
                        .as_deref()
                        .context("directory target requires --fleet-setup")?;
                    let provision =
                        ferroc::fleet::setup_config::SetupProvision::load_directory_target(
                            setup,
                            &creds.device_id,
                        )?;
                    let target =
                        ferroc::fleet::directory_catalog::ConfirmedDirectoryTarget::load_local(
                            &approval,
                            &runtime,
                            &creds.device_id,
                        )?;
                    graceful_agent_active.store(true, std::sync::atomic::Ordering::SeqCst);
                    return transport::run_with_directory_target_until(
                        runtime.clone(),
                        &creds,
                        &provision,
                        target,
                        &|event| match event {
                            transport::AgentEvent::Connected => {
                                eprintln!("fleet directory target connected")
                            }
                            transport::AgentEvent::DirectoryTargetPrepared { created } => {
                                eprintln!(
                                    "fleet directory target prepared locally: {created} directories"
                                )
                            }
                            transport::AgentEvent::DirectoryTargetMtimeObserved { directories } => {
                                eprintln!("fleet directory target mtime verified locally: {directories} directories")
                            }
                            transport::AgentEvent::DirectoryTargetDrained => {
                                eprintln!("fleet directory target drained locally")
                            }
                            _ => {}
                        },
                        history_stop_rx,
                    )
                    .await;
                }
                run_agent(
                    runtime.clone(),
                    &creds,
                    once,
                    #[cfg(feature = "fleet-core")]
                    fleet_setup,
                    history_stop_rx,
                    &graceful_agent_active,
                )
                .await?;
            }
        }
        Ok::<_, anyhow::Error>(())
    };
    let result = {
        tokio::pin!(run);
        if is_relay {
            run.await
        } else {
            tokio::select! {
                r = &mut run => r,
                _ = tokio::signal::ctrl_c() => {
                    if graceful_agent_active.load(std::sync::atomic::Ordering::SeqCst) {
                        let _ = history_stop.send(true);
                        run.await
                    } else { Ok(()) }
                }
            }
        }
    };
    runtime.shutdown().await;
    result
}
