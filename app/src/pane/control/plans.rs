//! Validate on a workspace copy, then commit once. No window or Shell calls here.
use super::*;
use luciddesk_api::{Context, Operation, Plan};
use std::collections::{HashSet, VecDeque};
const TTL: Duration = Duration::from_secs(300);
const MAX_STAGED_BYTES: u64 = 128 * 1024 * 1024;
pub(super) struct Prepared {
    token: String,
    base: Context,
    expires: Instant,
    refs: HashMap<String, String>,
    diff: serde_json::Value,
    action: PreparedAction,
}

enum PreparedAction {
    Workspace(WorkspaceChange),
    Settings {
        updates: std::collections::BTreeMap<String, luciddesk_storage::SettingValue>,
        changed: bool,
    },
    Runtime {
        operation: Operation,
        backup: Option<super::backups::Prepared>,
    },
    // Retain the token after commit, without retaining the preview payload.
    Applied,
}

struct WorkspaceChange {
    operation_count: usize,
    next: Workspace,
    membership: bool,
    reordered: HashSet<String>,
    layout: Option<(String, Vec<(PanelId, RectDip)>)>,
    layout_observation: Option<super::geometry::LayoutObservation>,
    folders: Vec<(PanelId, luciddesk_storage::FolderPreferences)>,
    folders_changed: bool,
    physical_moves: HashSet<PanelId>,
}

impl PreparedAction {
    fn changed(&self, workspace: &Workspace) -> bool {
        match self {
            Self::Workspace(change) => change.folders_changed || !change.physical_moves.is_empty() || change.next != *workspace,
            Self::Settings { changed, .. } => *changed,
            Self::Runtime { .. } => true,
            Self::Applied => false,
        }
    }

    // Keep the prepared action intact on write failure so the same apply can retry.
    fn commit(
        &mut self,
        state: &mut PaneApp,
        changed: bool,
    ) -> Result<(serde_json::Value, Effect), String> {
        let mut data = json!({
            "changed": changed,
            "commit_status": if changed { "committed" } else { "unchanged" },
            "presentation_status": "pending",
        });
        let effect = match self {
            Self::Workspace(change) => {
                data["scope"] = json!("workspace");
                data["operation_count"] = json!(change.operation_count);
                if changed {
                    Effect::Workspace(Box::new(change.commit(state)?), std::mem::take(&mut change.physical_moves))
                } else {
                    data["presentation_status"] = json!("applied");
                    Effect::None
                }
            }
            Self::Settings { updates, .. } => {
                if changed {
                    super::settings::save(&state.store, updates)?;
                    if updates.contains_key(hybrid::CLASSIFICATION_KEY) {
                        hybrid::classification_settings_changed(state);
                    }
                }
                data["scope"] = json!("settings");
                if let Some(luciddesk_storage::SettingValue::Boolean(enabled)) =
                    updates.get("cli.enabled")
                {
                    data["cli_enabled"] = json!(enabled);
                }
                // Reapplying unchanged settings can retry runtime activation.
                Effect::Settings
            }
            Self::Runtime { operation, backup } => {
                data["scope"] = json!("runtime");
                data["commit_status"] = json!("not_persisted");
                match backup.take() {
                    Some(prepared) => Effect::Backup(Box::new(prepared)),
                    None => Effect::Runtime(operation.clone()),
                }
            }
            Self::Applied => unreachable!("applied plans cannot be committed again"),
        };
        *self = Self::Applied;
        Ok((data, effect))
    }
}

impl WorkspaceChange {
    fn commit(&mut self, state: &mut PaneApp) -> Result<Workspace, String> {
        let layout = self.layout.as_ref().map(|(key, entries)| (key.as_str(), entries.as_slice()));
        state.store
            .save_workspace_with_folder_preferences(&self.next, layout, &self.folders)
            .map_err(|error| error.to_string())?;
        let before = std::mem::replace(&mut state.workspace, std::mem::take(&mut self.next));
        if let Some(undo) = &mut state.last_organize {
            undo.forget_moves(&self.reordered);
        }
        if self.membership {
            hybrid::record_released_items(state, &before);
        }
        if let Some(runtime) = &mut state.runtime {
            runtime.layouts.positions.retain(|id, _| state.workspace.panel(*id).is_some());
            if let Some((_, entries)) = &self.layout {
                runtime.layouts.positions.extend(entries.iter().copied());
            }
        }
        Ok(before)
    }
}

// Only a fresh commit can return work for the UI thread. Never cache this
// alongside a response: replaying a receipt must not dispatch another effect.
pub(super) enum Effect {
    None,
    Workspace(Box<Workspace>, HashSet<PanelId>),
    Settings,
    Runtime(Operation),
    Backup(Box<super::backups::Prepared>),
}

pub(super) type Reply = (Response, Effect);

struct Receipt {
    desktop_membership: Option<Vec<String>>,
    id: String,
    signature: String,
    response: Response,
    expires: Instant,
}
#[derive(Default)]
pub(super) struct Plans {
    metadata: super::sort_metadata::Cache,
    pending: VecDeque<Prepared>,
    receipts: VecDeque<Receipt>,
}
fn invalid(message: impl Into<String>) -> (String, String) {
    ("INVALID_REQUEST".into(), message.into())
}
fn id(raw: &str) -> Result<PanelId, (String, String)> {
    panel_id(raw).map_err(invalid)
}
fn editable(workspace: &Workspace, id: PanelId) -> Result<(), (String, String)> {
    let panel = workspace
        .panel(id)
        .ok_or_else(|| ("NOT_FOUND".into(), "panel does not exist".into()))?;
    if !panel.supports_tabs() {
        return Err(invalid("only desktop panels are supported"));
    }
    Ok(())
}
mod items;
mod panes;
use items::{ItemIndex, ordered};
mod preview;
use preview::prepare;

fn receipt_pending(receipt: &Receipt) -> bool {
    receipt
        .response
        .data
        .as_ref()
        .is_some_and(|data| data["presentation_status"] == "pending")
}
mod receipts;

// Config writes never replace the workspace or consume live content measurements.
// All other operations default to full conflict protection.
fn context_matches(base: &Context, current: &Context, config_only: bool) -> bool {
    if config_only {
        base.instance_id == current.instance_id && base.state_version == current.state_version
    } else {
        base == current
    }
}

impl Plans {
    pub(super) fn expire(&mut self, now: Instant) {
        self.pending.retain(|p| p.expires > now);
        self.receipts
            .retain(|r| r.expires > now || receipt_pending(r));
    }

    pub(super) fn next_expiry(&self) -> Option<Instant> {
        self.pending
            .iter()
            .map(|p| p.expires)
            .chain(
                self.receipts
                    .iter()
                    .filter(|r| !receipt_pending(r))
                    .map(|r| r.expires),
            )
            .min()
    }

    fn retain_preview(&mut self, plan: Prepared) {
        let staged = |p: &Prepared| match &p.action {
            PreparedAction::Runtime {
                backup: Some(backup),
                ..
            } => backup.staged_bytes,
            _ => 0,
        };
        // This is an eviction budget, not a source-size limit. A large preview
        // may hold the budget alone until it expires, is applied or is replaced.
        let incoming = staged(&plan);
        let mut bytes: u128 = self.pending.iter().map(|p| u128::from(staged(p))).sum();
        while incoming > 0 && bytes > u128::from(MAX_STAGED_BYTES.saturating_sub(incoming)) {
            let Some(index) = self.pending.iter().position(|p| staged(p) > 0) else {
                break;
            };
            bytes -= u128::from(staged(&self.pending.remove(index).unwrap()));
        }
        if self.pending.len() == 64 {
            self.pending.pop_front();
        }
        self.pending.push_back(plan);
    }

    pub(super) fn handle(
        &mut self,
        state: &mut PaneApp,
        context: &Context,
        ids: &HashMap<String, String>,
        (request, command): (&Request, luciddesk_api::PlanCommand<'_>),
        monitors: &[luciddesk_window::MonitorDescriptor],
        staged: Option<super::backups::PreviewResult>,
    ) -> Reply {
        let now = Instant::now();
        self.expire(now);
        use luciddesk_api::PlanCommand;
        let response = match command {
            PlanCommand::Receipt(id) => {
                self.receipts.iter().find(|r| r.id == id).map(|r| {
                    Response::success(&request.request_id, json!(context), json!({"result":r.response}))
                }).unwrap_or_else(|| Response::failure(&request.request_id, "RESULT_UNKNOWN",
                    "request was not retained in this instance; inspect workspace before retrying"))
            }
            PlanCommand::Apply(token) => return self.apply(state, context, request, token, now),
            PlanCommand::Preview(plan) => self.preview(state, context, ids, request, plan, monitors, staged),
        };
        (response, Effect::None)
    }

    fn preview(
        &mut self,
        state: &PaneApp,
        context: &Context,
        ids: &HashMap<String, String>,
        request: &Request,
        plan: &Plan,
        monitors: &[luciddesk_window::MonitorDescriptor],
        staged: Option<super::backups::PreviewResult>,
    ) -> Response {
        let fail = |code: &str, msg: &str| Response::failure(&request.request_id, code, msg);
        let config_only = matches!(
            plan.operations.as_slice(),
            [Operation::SettingsUpdate { .. } | Operation::StartupSet { .. }]
        );
        if !context_matches(&plan.base, context, config_only) {
            self.metadata.remove(&request.request_id);
            return fail("CONFLICT", "workspace changed; query and preview again");
        }
        let metadata = match self.metadata.prepare(
            &state.workspace,
            plan,
            &request.request_id,
            ids,
        ) {
            Ok(metadata) => metadata,
            Err((code, message)) => {
                let mut response = fail(code, &message);
                if code == "SORT_METADATA_PENDING" {
                    response.data = Some(
                        json!({"pending_preview":{"request_id":request.request_id,"plan":plan}}),
                    );
                }
                return response;
            }
        };
        let prepared = prepare(state, plan, ids, monitors, metadata);
        self.metadata.remove(&request.request_id);
        match prepared {
            Err((code, message)) => fail(&code, &message),
            Ok(mut plan) => {
                if let PreparedAction::Runtime { operation, backup } = &mut plan.action {
                    if super::backups::supported(operation) {
                        match super::backups::finish_preview(state, operation, staged) {
                            Ok(mut prepared) => {
                                plan.diff = prepared.summary.take();
                                *backup = Some(prepared);
                            }
                            Err(error) => return error.response(&request.request_id),
                        }
                    }
                }
                let mut data = json!({
                    "plan_token": plan.token,
                    "expires_in_seconds": TTL.as_secs(),
                    "changed": plan.action.changed(&state.workspace),
                    "provisional_refs": plan.refs,
                });
                data["diff"] = plan.diff.take();
                let response = Response::success(&request.request_id, json!(context), data);
                if !luciddesk_api::transport::response_fits_frame(&response) {
                    return fail("RESULT_TOO_LARGE", "preview exceeds response limit");
                }
                self.retain_preview(plan);
                response
            }
        }
    }

    fn apply(&mut self, state: &mut PaneApp, context: &Context, request: &Request,
        token: &str, now: Instant) -> Reply {
        let fail = |code: &str, msg: &str| (Response::failure(&request.request_id, code, msg), Effect::None);
        let signature = serde_json::to_string(request).unwrap();
        if let Some(receipt) = self.receipts.iter().find(|r| r.id == request.request_id) {
            return if receipt.signature == signature {
                (receipt.response.clone(), Effect::None)
            } else {
                fail("REQUEST_ID_REUSED", "request ID has different content")
            };
        }
        let Some(plan) = self
            .pending
            .iter_mut()
            .find(|p| p.token == token)
        else {
            return fail(
                "PLAN_EXPIRED",
                "plan expired or belongs to another instance",
            );
        };
        if matches!(plan.action, PreparedAction::Applied) {
            return fail("PLAN_ALREADY_APPLIED", "plan has already been committed");
        }
        let config_only = matches!(
            plan.action,
            PreparedAction::Settings { .. }
                | PreparedAction::Runtime {
                    operation: Operation::StartupSet { .. },
                    ..
                }
        );
        if !context_matches(&plan.base, context, config_only) {
            return fail("CONFLICT", "workspace changed; preview again");
        }
        if let PreparedAction::Workspace(change) = &plan.action {
            if change
                .layout_observation
                .as_ref()
                .is_some_and(|before| *before != super::geometry::observe_layout(state))
            {
                return fail("CONFLICT", "visible panel bounds changed; preview again");
            }
        }
        let changed = plan.action.changed(&state.workspace);
        let membership =
            matches!(&plan.action, PreparedAction::Workspace(change) if change.membership);
        if changed && membership && !state.session.as_ref().is_some_and(hybrid::Session::is_alive) {
            return fail(
                "CAPABILITY_UNAVAILABLE",
                "desktop integration must be connected for item operations",
            );
        }
        if self.receipts.len() >= 1024 && self.receipts.iter().all(receipt_pending) {
            return fail(
                "BUSY",
                "all retained requests are still awaiting completion",
            );
        }
        let previous_membership =
            (membership && changed).then(|| hybrid::desired_membership(state));
        let (mut data, effect) = match plan.action.commit(state, changed) {
            Ok(result) => result,
            Err(error) => return fail("PERSISTENCE_ERROR", &error),
        };
        data["refs"] = json!(std::mem::take(&mut plan.refs));
        let response = Response::success(&request.request_id, json!(context), data);
        if self.receipts.len() >= 1024 {
            if let Some(index) = self
                .receipts
                .iter()
                .position(|receipt| !receipt_pending(receipt))
            {
                self.receipts.remove(index);
            }
        }
        let desktop_membership = previous_membership.and_then(|before_membership| {
            let next_membership = hybrid::desired_membership(state);
            (next_membership != before_membership).then_some(next_membership)
        });
        self.receipts.push_back(Receipt {
            desktop_membership,
            id: request.request_id.clone(),
            signature,
            response: response.clone(),
            expires: now + Duration::from_secs(600),
        });
        (response, effect)
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
impl Prepared {
    fn workspace(&self) -> &WorkspaceChange {
        let PreparedAction::Workspace(change) = &self.action else {
            panic!("expected a workspace plan");
        };
        change
    }

    fn workspace_mut(&mut self) -> &mut WorkspaceChange {
        let PreparedAction::Workspace(change) = &mut self.action else {
            panic!("expected a workspace plan");
        };
        change
    }
}
