//! `atlas cleanup`: undo what one session's tasks made in the helper, in an
//! order that keeps every step safe, with a receipt on disk that a later
//! run finishes from. A session or task key only chooses which records are
//! looked at: every removal checks the thing itself, its label, that
//! nothing runs from it, and that it is still what Atlas made, and moves
//! it aside and checks it again there before it deletes it. Apps opened by
//! name are listed, never quit; the one window such a browser opened for a
//! task's web pages is closed.
mod live;
mod plan;
mod receipt;
mod reply;
mod run;
mod scope;
mod targets;
#[cfg(test)]
mod tests;
mod windows;

use crate::{
    client::{Actor, AppList, Client},
    environment::PlanState,
    host_session::{
        Key,
        store::{Read as SessionRead, Store as Sessions},
    },
    task::{Owned, State, Task, record::Adoption, store::Store as Tasks},
};
use atlas_core::{error::Result, files::Token, protocol::Shown, time::now_ms};
use plan::{Bundle, Step, merge_with};
use receipt::{Entry, Reason, Receipt, Receipts, StepState};
use reply::{described, said_state};
use run::{Hands, Where};
use scope::{Adopter, Loaded, Scope, may_adopt};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path};
use targets::{install_in, targets};

/// Whether a cleanup only says what it would do or does it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Read only, without control.
    Preview,
    Apply,
}

/// See what a session's tasks left in the helper, or clean it up, as
/// `mode` says. For an agent, another session's work is cleaned up only
/// once that session has ended.
///
/// # Errors
///
/// Rejects unavailable scope, active foreign ownership or unreadable authority records.
/// Apply can fail after earlier cleanup steps; receipts retain incomplete or unknown work
/// for recovery.
pub async fn cleanup(
    client: &Client,
    session: Option<&Key>,
    task: Option<&Key>,
    mode: Mode,
) -> Result<Value> {
    let scope = Scope::of(client, session, task)?;
    match mode {
        Mode::Apply => apply_scope(client, &scope).await,
        Mode::Preview => preview_scope(client, &scope).await,
    }
}

/// The person's cleanup of `session`'s work through Atlas.app: the
/// preview, with whether that session may still be working, or the
/// cleanup itself, which passes every proof an agent's does and is not
/// held back by the session looking alive.
///
/// # Errors
///
/// Returns the failure to read the session's work or to run its cleanup.
pub async fn for_person(client: &Client, session: &Key, mode: Mode) -> Result<Value> {
    let scope = Scope::for_person(session);
    if mode == Mode::Apply {
        return apply_scope(client, &scope).await;
    }
    let mut reply = preview_scope(client, &scope).await?;
    let output = client.output_dir()?;
    let loaded = Loaded::of(output, &scope)?;
    reply["active"] = json!(may_adopt(&loaded.record, &loaded.tasks).is_err());
    Ok(reply)
}

async fn preview_scope(client: &Client, scope: &Scope) -> Result<Value> {
    let output = client.output_dir()?;
    let loaded = Loaded::of(output, scope)?;
    preview(&live::Live::reading(client), output, scope, &loaded).await
}

/// The preview of `scope`'s cleanup: the steps a run would take now, those
/// an unfinished receipt already took with how far each got, and what each
/// would act on. It takes no control and changes no work or receipt. Discovery
/// may create the existing record folders' private lock files.
async fn preview(
    hands: &impl Hands,
    output: &Path,
    scope: &Scope,
    loaded: &Loaded,
) -> Result<Value> {
    let receipt = loaded.unfinished(scope);
    let mut steps = receipt
        .as_ref()
        .map(|receipt| receipt.steps.clone())
        .unwrap_or_default();
    merge_with(
        &mut steps,
        &loaded.undoable(),
        &others(hands, scope, loaded).await,
    );
    if steps.is_empty() {
        return Ok(nothing_left(hands, output, scope, loaded, Mode::Preview).await);
    }

    let protected = windows::protected(output, scope, &steps).await?;
    let observed = observe(hands, &steps, scope, &protected).await?;
    let (shown, untraced): (Vec<Value>, Vec<Vec<String>>) = steps
        .iter()
        .map(|entry| {
            let (mut value, untraced) = observed.step(hands, entry);
            if let Some(reason) = protected.kept.get(&entry.n) {
                value["keep"] = json!(reason);
            }
            (value, untraced)
        })
        .unzip();
    let running = running_named(hands, loaded, observed.apps.as_ref()).await;
    let mut left = reply::left(loaded, receipt.as_ref(), running.as_ref());
    reply::add_untraced(&mut left, untraced.iter().flatten());
    Ok(json!({
        "ok": true,
        "preview": true,
        "session": reply::session_named(output, &scope.session),
        "task": reply::task_named(loaded, scope),
        "steps": shown,
        "left": left,
        "receipt": receipt.map(|receipt| receipt.id),
    }))
}

/// The helper and local observations for one preview, taken before describing it.
struct Preview {
    apps: Option<AppList>,
    quits: BTreeMap<u32, targets::Targets>,
    deferred: BTreeMap<u32, Reason>,
    plans: Vec<(Token, PlanState)>,
    installs: Vec<crate::environment::InstallState>,
    jobs: Vec<(atlas_core::protocol::JobId, Value)>,
    /// Where each window a step closes is, by the step's number; none when
    /// it can't be read.
    windows: Vec<(u32, Where)>,
}

async fn observe(
    hands: &impl Hands,
    steps: &[Entry],
    scope: &Scope,
    protected: &windows::Protection,
) -> Result<Preview> {
    let to_run: Vec<&Entry> = steps
        .iter()
        .filter(|entry| !entry.state.finished())
        .collect();
    let recheck = plan::recheck(steps);
    let mut looks_at_apps = !recheck.is_empty();
    let mut plans = Vec::new();
    let mut bundles = Vec::new();
    for entry in &to_run {
        match &entry.step {
            Step::Quit { bundles: quitting } => {
                looks_at_apps = true;
                bundles.extend_from_slice(quitting);
            }
            Step::RemoveCopy { .. } => looks_at_apps = true,
            Step::UndoPlan { plan } => plans.push(plan.clone()),
            Step::RemoveInstall { install, .. } => bundles.push(Bundle::Install(install.clone())),
            Step::CheckOutputs { .. }
            | Step::CloseWindow { .. }
            | Step::StopJob { .. }
            | Step::FindJobs => {}
        }
    }
    let apps = if looks_at_apps {
        Some(hands.apps().await?)
    } else {
        None
    };
    let states = hands.plan_states(&plans).await?;
    let installs = run::installs_answer(hands, &bundles).await?;
    let empty = AppList::empty();
    let quitting = |bundles: &[Bundle]| {
        targets(
            hands,
            &scope.session,
            bundles,
            &installs,
            apps.as_ref().unwrap_or(&empty),
            protected,
        )
    };
    let reopened = !recheck.is_empty() && quitting(&recheck).browser;
    let mut quits = BTreeMap::new();
    let mut deferred = BTreeMap::new();
    let (mut jobs, mut windows) = (Vec::new(), Vec::new());
    for entry in &to_run {
        // Steps are in execution order. A step dependent on a deferred
        // rollback or job stays pending even after a successful earlier quit.
        if entry.after.iter().any(|n| deferred.contains_key(n)) {
            deferred.insert(entry.n, Reason::NeedsStep);
        } else if reopened && !entry.after.is_empty() {
            deferred.insert(entry.n, Reason::BrowserInUse);
        }
        match &entry.step {
            Step::StopJob { job, task, .. } => {
                let state = match hands.job(task, job).await {
                    Ok(Shown::Later(row)) => row["state"].clone(),
                    Ok(shown) => shown
                        .state()
                        .map_or_else(|| json!("unknown"), |state| json!(state)),
                    Err(_) => json!("unknown"),
                };
                jobs.push((job.clone(), state));
            }
            Step::CloseWindow {
                app,
                pid,
                start,
                window,
            } => {
                if let Ok(found) = hands.whereabouts(app, *pid, *start, *window).await {
                    windows.push((entry.n, found));
                }
            }
            Step::Quit { bundles } => {
                let found = quitting(bundles);
                if found.browser {
                    deferred.insert(entry.n, Reason::BrowserInUse);
                }
                quits.insert(entry.n, found);
            }
            Step::CheckOutputs { .. }
            | Step::FindJobs
            | Step::UndoPlan { .. }
            | Step::RemoveInstall { .. }
            | Step::RemoveCopy { .. } => {}
        }
    }

    Ok(Preview {
        apps,
        quits,
        deferred,
        plans: plans.into_iter().zip(states).collect(),
        installs,
        jobs,
        windows,
    })
}

impl Preview {
    /// `entry` as the preview shows it, with what is observed of it now
    /// when it has yet to finish, and the apps its quit found running from
    /// a copy macOS moved them to that cannot be traced to it.
    fn step(&self, hands: &impl Hands, entry: &Entry) -> (Value, Vec<String>) {
        let copies = hands.copies();
        let mut value = described(copies, entry, entry.step.copied_app(copies));
        if entry.state != StepState::Pending {
            said_state(&mut value, entry);
        }
        if entry.state.finished() {
            return (value, Vec::new());
        }
        if let Some(reason) = self.deferred.get(&entry.n) {
            value["keep"] = json!(reason);
        }
        match &entry.step {
            Step::Quit { .. } => {
                // observe filled this map for every unfinished quit in these same steps.
                let found = &self.quits[&entry.n];
                if found.browser {
                    value["apps"] = json!([]);
                } else {
                    value["apps"] = found
                        .processes
                        .iter()
                        .map(|process| json!({"app": process.name, "pid": process.pid}))
                        .collect();
                }
                return (value, found.untraced.clone());
            }
            Step::RemoveInstall { install, .. } => {
                if let Some(found) = install_in(&self.installs, install) {
                    let placed = found.placed.as_ref();
                    value["installPhase"] = json!(found.phase);
                    value["present"] = json!(found.verified());
                    value["unchanged"] = json!(placed.and_then(|placed| placed.unchanged));
                    if let Some(placed) = placed {
                        value["path"] = json!(placed.path);
                    }
                }
            }
            Step::UndoPlan { plan } => {
                if let Some((_, PlanState { phase, targets })) =
                    self.plans.iter().find(|(id, _)| id == plan)
                {
                    value["planState"] = json!(phase);
                    value["targets"] = json!(targets);
                }
            }
            Step::RemoveCopy { copy } => {
                value["present"] = json!(copies.exists(copy));
            }
            Step::CheckOutputs { outputs } => {
                let found: Vec<_> = outputs.iter().map(|output| hands.intact(output)).collect();
                value["intact"] = json!(found.iter().all(crate::collect::Intact::whole));
            }
            Step::StopJob { job, .. } => {
                if let Some((_, state)) = self.jobs.iter().find(|(known, _)| known == job) {
                    value["jobState"] = state.clone();
                }
            }
            Step::CloseWindow { .. } => {
                if let Some((_, found)) = self.windows.iter().find(|(n, _)| *n == entry.n) {
                    value["present"] = json!(*found != Where::Gone);
                    value["shown"] = json!(*found == Where::Shown);
                }
            }
            Step::FindJobs => {}
        }
        (value, Vec::new())
    }
}

async fn apply_scope(client: &Client, scope: &Scope) -> Result<Value> {
    let output = client.output_dir()?;
    let agent_adopts = scope.adopting && client.actor == Actor::Agent;
    if agent_adopts {
        let loaded = Loaded::of(output, scope)?;
        may_adopt(&loaded.record, &loaded.tasks)?;
    }
    // Held to the end, as close holds it, so no other open, close or
    // cleanup interleaves with one. While an earlier outcome is unknown, it
    // only stops background jobs and checks collected copies.
    let (ownership, unknown) = client.controller.acquire_for_cleanup()?;
    // The session may have acted while this one waited for control: it is
    // judged again, on what its records say now.
    let loaded = Loaded::of(output, scope)?;
    if agent_adopts {
        may_adopt(&loaded.record, &loaded.tasks)?;
    }
    let adopter = scope.adopting.then(|| match &client.host_session {
        Some(host) if client.actor == Actor::Agent => Adopter::Session(host.key().clone()),
        _ => Adopter::Person,
    });
    let applied = apply(
        &live::Live::acting(client, &ownership, unknown),
        output,
        scope,
        &loaded,
        client.actor,
        adopter,
    )
    .await?;
    // The pictures taken before its actions go with its work.
    crate::before::forget(output, &scope.session, scope.task.as_ref());
    Ok(applied)
}

/// Clean up `scope`'s work: settle what earlier cleanups finished, then
/// finish the scope's unfinished receipt, or start one, with a step for
/// everything in scope no step covers yet, and run the steps not yet done
/// or kept. `adopter` is who takes another session's work over; none when
/// the session cleans up its own. The caller holds control.
async fn apply(
    hands: &impl Hands,
    output: &Path,
    scope: &Scope,
    loaded: &Loaded,
    actor: Actor,
    adopter: Option<Adopter>,
) -> Result<Value> {
    let receipts = Receipts::at(output);
    let tasks = Tasks::at(output);
    let sessions = Sessions::at(output);
    let covered = loaded.covered(scope);
    reconcile(&receipts, &tasks, &sessions, loaded)?;

    let mut receipt = match loaded.unfinished(scope) {
        // Reconciliation can acknowledge finished steps in this receipt. Read
        // those writes back instead of saving the caller's stale snapshot.
        Some(previous) => receipts.load(&previous.id).ok_or_else(|| {
            atlas_core::error::Error::new(
                atlas_core::error::Code::State,
                "The cleanup receipt could not be read after reconciliation",
            )
        })?,
        None => Receipt::new(scope.session.clone(), scope.task.clone(), actor),
    };
    merge_with(
        &mut receipt.steps,
        &loaded.undoable(),
        &others(hands, scope, loaded).await,
    );
    if receipt.steps.is_empty() {
        return Ok(nothing_left(hands, output, scope, loaded, Mode::Apply).await);
    }
    receipt.actor = actor;
    if let Some(adopter) = &adopter {
        receipt.adopted_by = adopter.key();
    }

    receipts.save(&mut receipt)?;
    receipts.prune(&receipt.id, |session| {
        !matches!(sessions.read_file(session), SessionRead::Missing)
            || !tasks.of_session(session).is_empty()
    });
    let adoption = adopter.map(|adopter| Adoption {
        key: adopter.key(),
        at: now_ms(),
    });
    note(&tasks, &covered, &receipt, adoption.as_ref())?;

    let own_scope = (scope.session.clone(), scope.task.clone());
    // Recovery may only stop jobs and check collected outputs. An unreadable
    // browser claim cannot prevent containment. Unknown is fixed at admission.
    let (protected, unread) = if hands.unknown() {
        (windows::Protection::default(), None)
    } else {
        match windows::protected(output, scope, &receipt.steps).await {
            Ok(protected) => (protected, None),
            Err(error) => (windows::Protection::unread(), Some(error)),
        }
    };
    run::run(
        hands,
        &mut receipt,
        &scope.session,
        &protected,
        |receipt| receipts.save(receipt),
        |step, state| settle(&tasks, &sessions, &own_scope, step, state),
    )
    .await?;
    receipts.save(&mut receipt)?;
    let _ = note(&tasks, &covered, &receipt, None);
    // A job or output step left unfinished, or the person's Stop, says more
    // than the claims do.
    let contained_unfinished = receipt
        .steps
        .iter()
        .any(|entry| entry.step.contained() && !entry.state.finished());
    if let Some(error) = unread
        && !contained_unfinished
        && !hands.stopped()
    {
        return Err(error);
    }

    let running = running_named(hands, loaded, None).await;
    Ok(reply::applied(
        hands.copies(),
        output,
        scope,
        loaded,
        &receipt,
        running.as_ref(),
    ))
}

/// The reply when no step is left to take.
async fn nothing_left(
    hands: &impl Hands,
    output: &Path,
    scope: &Scope,
    loaded: &Loaded,
    mode: Mode,
) -> Value {
    let running = running_named(hands, loaded, None).await;
    reply::nothing(output, scope, loaded, mode, running.as_ref())
}

/// The helper's app list, read only when the scope's tasks opened an app by
/// name, so only those still running are left to the agent: `listed` when
/// one was just read, else a fresh one. None when there is none to read or
/// it cannot be read, and each such app is then left, as it may still run.
async fn running_named(
    hands: &impl Hands,
    loaded: &Loaded,
    listed: Option<&AppList>,
) -> Option<AppList> {
    if loaded.opened_by_name().is_empty() {
        return None;
    }
    match listed {
        Some(listed) => Some(listed.clone()),
        None => hands.apps().await.ok(),
    }
}

/// What `scope`'s cleanup covers beside the things its tasks claim: the
/// jobs and collections its records name, and the jobs the helper's own
/// records give its tasks that the task records never noted.
/// A listing that fails is said, and every removal then waits for a step
/// that lists them again.
async fn others(hands: &impl Hands, scope: &Scope, loaded: &Loaded) -> plan::Others {
    let mut others = loaded.others();
    match hands.jobs_of(&scope.session, scope.task.as_ref()).await {
        Ok(listed) => {
            others.unlisted = listed.incomplete.is_some();
            for job in listed.jobs {
                others.running.insert(job.id.clone());
                if !others.jobs.iter().any(|known| known.id == job.id) {
                    others.jobs.push(job);
                }
            }
        }
        Err(_) => others.unlisted = true,
    }
    others
}

/// Settle every step of the session's receipts that finished but whose
/// settling was not acknowledged, as after a crash between the two, each
/// in the records of its own receipt's scope: what a receipt says was
/// moved aside, removed, undone or kept is never planned again, and its
/// claims say so too.
fn reconcile(
    receipts: &Receipts,
    tasks: &Tasks,
    sessions: &Sessions,
    loaded: &Loaded,
) -> Result<()> {
    for receipt in &loaded.receipts {
        let mut receipt = receipt.clone();
        let mut changed = false;
        let scope = (receipt.session.clone(), receipt.task.clone());
        for entry in receipt
            .steps
            .iter_mut()
            .filter(|entry| entry.state.finished() && !entry.settled)
        {
            entry.settled = settle(tasks, sessions, &scope, &entry.step, entry.state);
            changed |= entry.settled;
        }
        if changed {
            receipts.save(&mut receipt)?;
        }
    }
    Ok(())
}

/// Note what a step that ended `state` did to its thing, in the records of
/// the receipt's own scope (`scope`: its session, and its one task when it
/// covers one): gone wherever any record claims it, once moved aside,
/// removed or undone; kept, in each record of that scope that claims it,
/// once left on purpose. A plan undone leaves the session records too.
/// Whether every record that must say so does, read back after writing:
/// a step not acknowledged is settled again before anything is planned.
fn settle(
    tasks: &Tasks,
    sessions: &Sessions,
    scope: &(Key, Option<Key>),
    step: &Step,
    state: StepState,
) -> bool {
    let Some(owned) = step.owned() else {
        return true;
    };
    let now = now_ms();
    let (session, task) = scope;
    let acknowledged = match state {
        StepState::Done => tasks
            .settle_everywhere_checked(&owned, State::Gone, now)
            .is_ok(),
        StepState::Kept => tasks
            .settle_in_scope_checked(session, task.as_ref(), &owned, State::Kept, now)
            .is_ok(),
        StepState::Pending
        | StepState::Started
        | StepState::Failed
        | StepState::Blocked
        | StepState::Uncertain => return false,
    };
    let forgotten = match &owned {
        Owned::Plan { id } => sessions.forget_plan_checked(id).is_ok(),
        Owned::Copy { .. }
        | Owned::Install { .. }
        | Owned::Launch { .. }
        | Owned::Window { .. } => true,
    };
    acknowledged && forgotten
}

/// Note `receipt`, as it stands, in each of `covered`'s records, and who
/// adopted their work when someone did.
fn note(
    tasks: &Tasks,
    covered: &[Task],
    receipt: &Receipt,
    adoption: Option<&Adoption>,
) -> Result<()> {
    let now = now_ms();
    for task in covered {
        tasks.update(task, now, |record| {
            record.noted_cleanup(&receipt.id, receipt.state, now);
            if let Some(adoption) = adoption {
                record.adopted_by = Some(adoption.clone());
            }
            Ok(())
        })?;
    }
    Ok(())
}
