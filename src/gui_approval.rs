//! Native GUI command handling; deliberately absent from HTTP/MCP dispatch.
use super::{Running, State};
use crate::{
    fleet::{
        local_rounds::LocalRoundActivation,
        operator_approval::{ApprovalCandidate, ApprovalSummary},
    },
    runtime::Runtime,
};
use anyhow::{Context, Result, ensure};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::task::JoinSet;
use uuid::Uuid;
const REVIEW_TTL: Duration = Duration::from_secs(60);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FleetApprovalPhase {
    Ready,
    Activating,
    SourceSelectable,
    TargetArmed,
    Rejected,
    Expired,
    Unknown,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FleetApprovalSnapshot {
    pub review_id: Uuid,
    pub summary: ApprovalSummary,
    pub phase: FleetApprovalPhase,
}
pub(super) enum Request {
    Review(PathBuf),
    Confirm(Uuid),
}
struct Reviewed {
    id: Uuid,
    scope: Uuid,
    until: Instant,
    candidate: ApprovalCandidate,
}
#[derive(Default)]
pub(super) struct Controller {
    reviewed: Option<Reviewed>,
    pending: Option<Uuid>,
    waiters: JoinSet<FleetApprovalPhase>,
}
impl Controller {
    pub(super) async fn wait(&mut self) -> Option<(Uuid, FleetApprovalPhase)> {
        let joined = self.waiters.join_next().await?;
        let id = self.pending.take()?;
        Some((
            id,
            match joined {
                Ok(phase) => phase,
                _ => FleetApprovalPhase::Unknown,
            },
        ))
    }
    pub(super) async fn handle(
        &mut self,
        runtime: &Arc<Runtime>,
        state: &Arc<Mutex<State>>,
        request: Request,
    ) {
        let result = match request {
            Request::Review(path) => self.review(runtime, state, path).await,
            Request::Confirm(id) => self.confirm(runtime, state, id),
        };
        if let Err(error) = result {
            state.lock().expect("GUI state").fleet_approval_notice = error.to_string();
        }
    }
    async fn review(
        &mut self,
        runtime: &Arc<Runtime>,
        state: &Arc<Mutex<State>>,
        path: PathBuf,
    ) -> Result<()> {
        ensure!(
            self.pending.is_none(),
            "正在等待本机激活结果，请稍后审阅其他作业。"
        );
        self.reviewed = None;
        {
            let mut s = state.lock().expect("GUI state");
            s.fleet_approval = None;
            s.fleet_approval_notice = "正在只读审阅作业文件；尚未批准。".into();
        }
        let scope = runtime
            .fleet_setup()?
            .context("请先启动已配置 fleet 的中继连接。")?
            .scope();
        let candidate = tokio::task::spawn_blocking(move || ApprovalCandidate::load(&path))
            .await
            .context("作业审阅线程未完成。")?
            .context("作业文件无效或当前不可用；未批准。")?;
        ensure!(
            runtime.fleet_setup()?.is_some_and(|s| s.scope() == scope),
            "连接已更换，请重新审阅。"
        );
        let id = Uuid::new_v4();
        let summary = candidate.summary().clone();
        self.reviewed = Some(Reviewed {
            id,
            scope,
            until: Instant::now() + REVIEW_TTL,
            candidate,
        });
        let mut s = state.lock().expect("GUI state");
        s.fleet_approval = Some(FleetApprovalSnapshot {
            review_id: id,
            summary,
            phase: FleetApprovalPhase::Ready,
        });
        s.fleet_approval_notice="请核对本机角色、双方设备、路径、内容摘要及覆盖方式，再批准本机角色；对端仍需独立批准。".into();
        Ok(())
    }
    fn confirm(
        &mut self,
        runtime: &Arc<Runtime>,
        state: &Arc<Mutex<State>>,
        id: Uuid,
    ) -> Result<()> {
        ensure!(
            self.pending.is_none(),
            "本机激活结果尚待确认，请勿重复批准。"
        );
        let review = self
            .reviewed
            .as_ref()
            .context("没有可确认的审阅，请先读取作业文件。")?;
        ensure!(review.id == id, "审阅标识已变化；旧确认没有生效。");
        if Instant::now() >= review.until {
            self.reviewed = None;
            set_phase(
                state,
                id,
                FleetApprovalPhase::Expired,
                "审阅已过期，请重新读取并核对作业文件。",
            );
            anyhow::bail!("审阅已过期，未批准本机角色。");
        }
        if !runtime
            .fleet_setup()?
            .is_some_and(|s| s.scope() == review.scope)
        {
            self.reviewed = None;
            set_phase(
                state,
                id,
                FleetApprovalPhase::Rejected,
                "连接已更换，请重新审阅；未向新连接沿用批准。",
            );
            anyhow::bail!("连接已更换，旧审阅未批准。");
        }
        let reviewed = self.reviewed.take().expect("checked review");
        let admitted = match reviewed.candidate.admit(runtime) {
            Ok(value) => value,
            Err(_) => {
                set_phase(
                    state,
                    id,
                    FleetApprovalPhase::Rejected,
                    "本机策略、信任、租期或当前会话拒绝批准；没有自动重试。",
                );
                return Ok(());
            }
        };
        set_phase(
            state,
            id,
            FleetApprovalPhase::Activating,
            "本机登记已受理，正在等待当前会话激活；不表示对端批准或传输完成。",
        );
        self.pending = Some(id);
        // No optimistic timeout: the same session must acknowledge activation.
        // Disconnect/drop of the bounded command closes the observer; the parent
        // controller can still process Stop while this task remains pending.
        self.waiters.spawn(async move {
            match admitted.wait().await {
                Ok(LocalRoundActivation::SourceSelectable) => FleetApprovalPhase::SourceSelectable,
                Ok(LocalRoundActivation::TargetArmed) => FleetApprovalPhase::TargetArmed,
                Err(_) => FleetApprovalPhase::Rejected,
            }
        });
        Ok(())
    }
    pub(super) async fn stop(&mut self) {
        self.reviewed = None;
        self.pending = None;
        self.waiters.shutdown().await;
    }
}
pub(super) async fn next(active: &mut Option<Running>) -> (Uuid, FleetApprovalPhase) {
    if let Some(running) = active
        && !running.approval.waiters.is_empty()
    {
        return running
            .approval
            .wait()
            .await
            .expect("nonempty activation observer");
    }
    std::future::pending().await
}
pub(super) fn completed(state: &Arc<Mutex<State>>, id: Uuid, phase: FleetApprovalPhase) {
    let notice = match phase {
        FleetApprovalPhase::SourceSelectable => {
            "本机源端已可选；请通过 send_file 发起此作业。对端与中继仍需独立批准。"
        }
        FleetApprovalPhase::TargetArmed => {
            "本机目标已武装，等待匹配的已批准源端；尚无传输完成结论。"
        }
        FleetApprovalPhase::Rejected => "本机激活被拒绝或连接已停止；已受理的记录不会自动重试。",
        _ => "本机激活结果未确认，已受理操作可能有影响；请查看状态，不要盲目重复批准。",
    };
    set_phase(state, id, phase, notice)
}
fn set_phase(state: &Arc<Mutex<State>>, id: Uuid, phase: FleetApprovalPhase, notice: &str) {
    let mut s = state.lock().expect("GUI state");
    if let Some(review) = s.fleet_approval.as_mut()
        && review.review_id == id
    {
        review.phase = phase;
        s.fleet_approval_notice = notice.into();
    }
}
