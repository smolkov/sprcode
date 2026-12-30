//! Undo in the session task (RFC 0045): the snapshot of a turn, the plan,
//! applying it. The task waits for the file work, so messages that come
//! meanwhile stay in its channel and start turns afterwards.

use std::sync::Arc;

use crate::events::{SessionEvent, State};
use crate::permissions::Checker;
use crate::protocol::{UndoFailure, UndoPlan, Upload};
use crate::tools::Env;
use crate::turn::UserInput;

use super::snapshot::{Snapshot, Snapshots};
use super::undo::{self, Plan};
use super::{Actor, store};

/// What `undo_apply` did.
pub enum Applied {
    /// Something changed since the plan: nothing was done, here is a new
    /// one.
    Stale(Box<UndoPlan>),
    Undone(Undone),
}

/// The undone message, to be changed and sent again.
pub struct Undone {
    pub text: String,
    /// With their bytes: the client has only the hashes.
    pub images: Vec<Upload>,
    pub failed: Vec<UndoFailure>,
}

const BUSY: &str = "a turn is running; cancel it first";
const NOT_SAVED: &str = "this session is not saved, so its turns cannot be undone";

impl Actor {
    /// The snapshot of the turn that starts with `input`; `None` without
    /// anything to save it in.
    pub(super) fn snapshot(&self, input: &UserInput) -> Option<(Arc<Snapshots>, Snapshot)> {
        let snapshots = self.snapshots.clone()?;
        let store = self.store.as_ref()?;
        let records = match store.count_records() {
            Ok(records) => records,
            Err(e) => {
                tracing::error!("no snapshot of the turn: {e}");
                return None;
            }
        };
        let mut message = input.clone();
        if let Some(secrets) = &self.secrets {
            message.text = secrets.hide(&message.text);
        }
        let snapshot = Snapshot::new(
            self.meta.turns,
            undo::live_turns(&self.log).len(),
            records,
            message,
            crate::events::last_tasks(&self.log),
            self.stats.context_tokens,
        );
        Some((snapshots, snapshot))
    }

    async fn make_plan(&mut self, turns: u64) -> Result<Plan, String> {
        if self.turn.is_some() || self.agent.is_none() {
            return Err(BUSY.into());
        }
        if self.store.is_none() {
            return Err(NOT_SAVED.into());
        }
        let Some(snapshots) = self.snapshots.clone() else {
            return Err(NOT_SAVED.into());
        };
        self.undo_plans += 1;
        let id = format!("u{}-{}", self.meta.turns, self.undo_plans);
        let env = self.tools_env.clone();
        let running: Vec<(String, String)> = self
            .jobs
            .infos()
            .into_iter()
            .filter(|job| job.end.is_none())
            .map(|job| (job.id, job.command))
            .collect();
        let log = self.log.clone();
        blocking(move || undo::plan(id, turns, &snapshots, &log, &running, &checker(&env))).await?
    }

    /// What going back `turns` turns would do.
    pub(super) async fn undo_plan(&mut self, turns: u64) -> Result<UndoPlan, String> {
        let plan = self.make_plan(turns).await?;
        let view = plan.view.clone();
        self.undo_plan = Some(plan);
        Ok(view)
    }

    /// Does what the plan `id` says, if nothing changed since.
    pub(super) async fn undo_apply(&mut self, id: &str) -> Result<Applied, String> {
        if self.turn.is_some() {
            return Err(BUSY.into());
        }
        let Some(shown) = self.undo_plan.take().filter(|plan| plan.view.id == id) else {
            return Err("there is no such plan; ask for it again".into());
        };
        let mut plan = self.make_plan(shown.view.turns).await?;
        if !shown.same(&plan) {
            plan.view.stale = true;
            let view = Box::new(plan.view.clone());
            self.undo_plan = Some(plan);
            return Ok(Applied::Stale(view));
        }
        let (Some(store), Some(snapshots)) = (self.store.clone(), self.snapshots.clone()) else {
            return Err(NOT_SAVED.into());
        };
        let Some(mut agent) = self.agent.take() else {
            return Err(BUSY.into());
        };
        let mut pending = plan.pending;
        if let Err(e) = pending.write(store.dir()) {
            self.agent = Some(agent);
            return Err(format!("cannot save the undo: {e}; nothing was changed"));
        }
        self.publish(SessionEvent::State {
            state: State::Working,
        });
        for job in &plan.jobs {
            self.jobs.stop_one(job).await;
        }
        let env = self.tools_env.clone();
        let (dir, kept) = (store.dir().to_path_buf(), snapshots.clone());
        let work = blocking(move || {
            pending.put_back(&dir, &kept, &checker(&env));
            pending
        });
        let result = match work.await {
            Ok(pending) => self.undo_conversation(&store, &snapshots, &pending, &mut agent),
            Err(e) => Err(e),
        };
        match &result {
            Ok(_) => self.tell_language_servers(&plan.view),
            // It must not go on at the next load: the conversation goes on
            // from here, and its new turns would be cut.
            Err(_) => {
                if let Err(e) = undo::discard(store.dir()) {
                    tracing::error!("removing the undo that failed: {e}");
                }
            }
        }
        self.agent = Some(agent);
        self.publish(SessionEvent::State { state: State::Idle });
        self.git.trigger(false);
        // Messages that came meanwhile are still in the channel.
        result.map(Applied::Undone)
    }

    /// After the files: the history, the log, then the snapshots.
    fn undo_conversation(
        &mut self,
        store: &store::Store,
        snapshots: &Snapshots,
        pending: &undo::Pending,
        agent: &mut crate::turn::Runner,
    ) -> Result<Undone, String> {
        let records = store.cut_history(pending.records).map_err(|e| {
            format!("the files are put back, but the conversation could not be: {e}")
        })?;
        let home = self
            .tools_env
            .workspace
            .home()
            .map(std::path::Path::to_path_buf);
        for text in agent.rewind(records, home.as_deref()) {
            self.publish(SessionEvent::Notice { text });
        }
        // A shortening after the undone place goes with it (RFC 0062).
        self.meta.compacted = agent.compacted_info();
        self.publish(pending.event());
        if crate::events::last_tasks(&self.log) != pending.tasks {
            self.publish(SessionEvent::TodoChanged {
                items: pending.tasks.clone(),
            });
        }
        if let Some(text) = pending.failures() {
            self.publish(SessionEvent::Notice { text });
        }
        self.save_meta();
        if let Err(e) = pending.finish(store.dir(), snapshots) {
            tracing::warn!("removing the snapshots of undone turns: {e}");
        }
        let mut message = pending.message.clone();
        store.load_message_images(&mut message);
        Ok(Undone {
            text: message.text,
            images: message
                .images
                .iter()
                .filter(|n| n.image.loaded())
                .map(Upload::of)
                .collect(),
            failed: pending.failed.clone(),
        })
    }

    /// Language servers that know an undone file hear of it, as after an
    /// edit; nobody waits for what they say.
    fn tell_language_servers(&self, view: &UndoPlan) {
        let env = self.tools_env.clone();
        let mut paths = view.put_back.clone();
        for by in &view.by_commands {
            paths.extend(by.put_back.iter().cloned());
        }
        tokio::spawn(async move {
            for path in &paths {
                let path = env.workspace.resolve(path);
                if path.abs.is_file() {
                    let _ = crate::tools::lsp::after_edit(&env, &path).await;
                }
            }
        });
    }
}

/// The rules and the workspace of the session. The agent's rules do not
/// count: they limit the model, and the user asked.
pub fn checker(env: &Env) -> Checker<'_> {
    env.checker()
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, String> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|e| format!("the undo failed: {e}"))
}
