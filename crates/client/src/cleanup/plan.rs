//! The steps that undo what a task made, and the order they run in: check
//! that the files it collected are still kept, before anything is removed;
//! quit what runs from the task's own installs and copies, and close the
//! browser windows its pages opened in; stop its background jobs; undo its
//! copies into the helper, newest first; remove its installs, which a copy
//! into the helper may have written into; remove its copy folders. Each
//! step names the steps it waits for.
use super::receipt::{Entry, StepState};
use crate::{collect::ReceiptId, handoff::Copies, host_session::Key, task::Owned};
use atlas_core::{files::Token, process::Start, protocol::JobId};
use serde::{Deserialize, Serialize};

/// One step of a cleanup: what it does, and to which recorded thing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "kebab-case")]
pub(super) enum Step {
    /// Check that every copy these collections kept still has its size and
    /// digest. It is checked again whenever the cleanup runs, and a step
    /// that would remove the source of a copy that is not kept is blocked.
    CheckOutputs { outputs: Vec<Collection> },
    /// Quit every process running from these bundles, chosen by where it
    /// runs from, never by its name.
    Quit { bundles: Vec<Bundle> },
    /// Close one window a browser opened for the task's web pages, by its
    /// process (its ID and start time) and number, through its close button;
    /// the recorded name also identifies the expected browser bundle.
    CloseWindow {
        app: String,
        pid: i64,
        start: Start,
        window: i64,
    },
    /// Stop one background job of a task by its identity; its name is for
    /// replies only.
    StopJob { job: JobId, task: Key, name: String },
    /// List the helper's own jobs of the tasks again, after a listing
    /// failed: done once the list is read and a step stops each job on it.
    /// Until then, every step that removes something waits for it, since a
    /// job nobody knows of may still run from or write there.
    FindJobs,
    /// Undo one copy into the helper, by its plan ID.
    UndoPlan {
        #[serde(rename = "planId")]
        plan: Token,
    },
    /// Remove one app installed into the helper's Applications, by its
    /// install ID; its name is for replies only.
    RemoveInstall {
        #[serde(rename = "installId")]
        install: Token,
        app: String,
    },
    /// Remove one copy folder, by its token.
    RemoveCopy { copy: Token },
}

impl Step {
    /// Where a step of this kind runs among the others: lower first.
    fn rank(&self) -> u8 {
        match self {
            Self::CheckOutputs { .. } => 0,
            Self::Quit { .. } | Self::CloseWindow { .. } => 1,
            Self::StopJob { .. } | Self::FindJobs => 2,
            Self::UndoPlan { .. } => PLANS,
            Self::RemoveInstall { .. } => 4,
            Self::RemoveCopy { .. } => 5,
        }
    }

    /// Whether it recovers nothing and changes no app, so it may run while
    /// an earlier outcome is unknown.
    pub(super) fn contained(&self) -> bool {
        match self {
            Self::CheckOutputs { .. } | Self::StopJob { .. } | Self::FindJobs => true,
            Self::Quit { .. }
            | Self::CloseWindow { .. }
            | Self::UndoPlan { .. }
            | Self::RemoveInstall { .. }
            | Self::RemoveCopy { .. } => false,
        }
    }

    /// The app a copy folder this step removes is for, under `copies`.
    pub(super) fn copied_app(&self, copies: &Copies) -> Option<String> {
        match self {
            Self::RemoveCopy { copy } => copies.app(copy),
            Self::CheckOutputs { .. }
            | Self::Quit { .. }
            | Self::CloseWindow { .. }
            | Self::StopJob { .. }
            | Self::FindJobs
            | Self::UndoPlan { .. }
            | Self::RemoveInstall { .. } => None,
        }
    }

    /// The thing this step removes or undoes, when it is one.
    pub(super) fn owned(&self) -> Option<Owned> {
        match self {
            Self::CheckOutputs { .. }
            | Self::Quit { .. }
            | Self::StopJob { .. }
            | Self::FindJobs => None,
            Self::CloseWindow {
                app,
                pid,
                start,
                window,
            } => Some(Owned::Window {
                app: app.clone(),
                pid: *pid,
                start: *start,
                number: *window,
            }),
            Self::UndoPlan { plan } => Some(Owned::Plan { id: plan.clone() }),
            Self::RemoveInstall { install, app } => Some(Owned::Install {
                id: install.clone(),
                app: app.clone(),
            }),
            Self::RemoveCopy { copy } => Some(Owned::Copy { id: copy.clone() }),
        }
    }
}

/// Where plans rank among the kinds of step.
const PLANS: u8 = 3;

/// A collection one of the tasks made: whose, and its receipt.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Collection {
    pub(super) task: Key,
    pub(super) receipt: ReceiptId,
}

/// A background job one of the tasks started and that may still run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Job {
    pub(super) id: JobId,
    pub(super) task: Key,
    pub(super) name: String,
}

/// What a cleanup covers beside the things the tasks claim: the jobs they
/// started and the collections they made.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Others {
    pub(super) jobs: Vec<Job>,
    /// Jobs currently listed as live by the helper, even if a previous
    /// cleanup step or the task's own record reported them gone.
    pub(super) running: std::collections::HashSet<JobId>,
    pub(super) outputs: Vec<Collection>,
    /// The helper could not rule out further work in this scope.
    pub(super) unlisted: bool,
}

/// A bundle the task owns, which processes may run from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Bundle {
    /// An app installed into the helper's Applications, by its install ID.
    Install(Token),
    /// A copy folder, by its token.
    Copy(Token),
}

/// After an interruption a browser can have restarted from a bundle
/// whose quit finished but whose removal did not. Observe only those
/// bundles again, without replaying a finished quit.
pub(super) fn recheck(steps: &[Entry]) -> Vec<Bundle> {
    let mut bundles = Vec::new();
    for entry in steps.iter().filter(|entry| !entry.state.finished()) {
        let bundle = match &entry.step {
            Step::RemoveCopy { copy } => Bundle::Copy(copy.clone()),
            Step::RemoveInstall { install, .. } => Bundle::Install(install.clone()),
            _ => continue,
        };
        if steps.iter().any(|prior| {
            prior.state.finished()
                && matches!(&prior.step, Step::Quit { bundles } if bundles.contains(&bundle))
        }) {
            bundles.push(bundle);
        }
    }
    bundles
}

/// Something a task made that a cleanup undoes, and when it was claimed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Undoable {
    pub(super) owned: Owned,
    /// When its claim was made or last settled, in milliseconds since 1970:
    /// plans are undone newest first by it.
    pub(super) claimed: u64,
}

/// [`merge_with`] for `work` alone, with no other jobs or collections.
#[cfg(test)]
pub(super) fn merge(steps: &mut Vec<Entry>, work: &[Undoable]) {
    merge_with(steps, work, &Others::default());
}

/// Add to `steps` (a receipt's, possibly empty) a step for each of `work`
/// that no step covers yet, each placed by the order steps run in: a new
/// quit before any new removal, new plans newest first ahead of those
/// already planned. Steps already planned keep their numbers and places,
/// and nothing a step already covers is planned twice. A step to stop each
/// of `others`' jobs that no step covers yet comes after the quits, and one
/// check of every collection first; a check that already ran is run again
/// whenever another step is left to run, since a copy may have gone since.
/// Then every step not yet done or kept waits for what its kind waits for
/// among all the steps, old and new. Pure: it decides from what it is given
/// only.
pub(super) fn merge_with(steps: &mut Vec<Entry>, work: &[Undoable], others: &Others) {
    add(steps, work);
    add_others(steps, others);
    rewire(steps);
}

/// Make every step not yet done or kept wait for every step it must: a
/// check of outputs, a quit and a window's close for nothing, a job's stop
/// for every quit, a plan and a copy for every quit and every job's stop,
/// an install for all of those and every plan. Steps done or kept keep what
/// they waited for, and every step keeps its number.
fn rewire(steps: &mut [Entry]) {
    let (mut quits, mut jobs, mut plans) = (Vec::new(), Vec::new(), Vec::new());
    for entry in steps.iter() {
        match entry.step {
            Step::Quit { .. } => quits.push(entry.n),
            Step::StopJob { .. } | Step::FindJobs => jobs.push(entry.n),
            Step::UndoPlan { .. } => plans.push(entry.n),
            Step::CheckOutputs { .. }
            | Step::CloseWindow { .. }
            | Step::RemoveInstall { .. }
            | Step::RemoveCopy { .. } => {}
        }
    }
    for entry in steps.iter_mut().filter(|entry| !entry.state.finished()) {
        entry.after = match entry.step {
            Step::CheckOutputs { .. } | Step::Quit { .. } | Step::CloseWindow { .. } => Vec::new(),
            Step::StopJob { .. } => quits.clone(),
            Step::FindJobs => Vec::new(),
            Step::UndoPlan { .. } | Step::RemoveCopy { .. } => {
                quits.iter().chain(&jobs).copied().collect()
            }
            Step::RemoveInstall { .. } => {
                quits.iter().chain(&jobs).chain(&plans).copied().collect()
            }
        };
    }
}

/// Add a step for each of `others` no step covers yet: one check of every
/// collection, first, and a stop of each job, after the quits.
fn add_others(steps: &mut Vec<Entry>, others: &Others) {
    let mut number = numbering(steps);

    if !others.outputs.is_empty() {
        let unfinished = steps.iter().any(|entry| {
            !entry.state.finished() && !matches!(entry.step, Step::CheckOutputs { .. })
        });
        let check = steps
            .iter_mut()
            .find(|entry| matches!(entry.step, Step::CheckOutputs { .. }));
        match check {
            Some(entry) => {
                if let Step::CheckOutputs { outputs } = &mut entry.step {
                    for collection in &others.outputs {
                        if !outputs.contains(collection) {
                            outputs.push(collection.clone());
                        }
                    }
                }
                if entry.state.finished() && unfinished {
                    entry.set(StepState::Pending, None);
                }
            }
            None => {
                let step = Step::CheckOutputs {
                    outputs: others.outputs.clone(),
                };
                steps.insert(0, Entry::new(number(), step));
            }
        }
    }

    // Even a task with no files may have started a job whose reply was lost.
    // Retry discovery while continuing to stop every identifiable job.
    if others.unlisted {
        match steps
            .iter_mut()
            .find(|entry| matches!(entry.step, Step::FindJobs))
        {
            Some(entry) if entry.state.finished() => entry.set(StepState::Pending, None),
            Some(_) => {}
            None => place(steps, Entry::new(number(), Step::FindJobs)),
        }
    }

    for job in &others.jobs {
        if let Some(entry) = steps.iter_mut().find(
            |entry| matches!(&entry.step, Step::StopJob { job: known, .. } if *known == job.id),
        ) {
            if entry.state.finished() && others.running.contains(&job.id) {
                entry.set(StepState::Pending, None);
            }
        } else {
            let step = Step::StopJob {
                job: job.id.clone(),
                task: job.task.clone(),
                name: job.name.clone(),
            };
            place(steps, Entry::new(number(), step));
        }
    }
}

fn add(steps: &mut Vec<Entry>, work: &[Undoable]) {
    let covered = |owned: &Owned, steps: &[Entry]| {
        steps
            .iter()
            .any(|entry| entry.step.owned().is_some_and(|known| known.same(owned)))
    };
    let mut new: Vec<(&Undoable, Step)> = Vec::new();
    for undoable in work {
        let step = match &undoable.owned {
            Owned::Plan { id } => Step::UndoPlan { plan: id.clone() },
            Owned::Install { id, app } => Step::RemoveInstall {
                install: id.clone(),
                app: app.clone(),
            },
            Owned::Copy { id } => Step::RemoveCopy { copy: id.clone() },
            Owned::Window {
                app,
                pid,
                start,
                number,
            } => Step::CloseWindow {
                app: app.clone(),
                pid: *pid,
                start: *start,
                window: *number,
            },
            Owned::Launch { .. } => continue,
        };
        if !new
            .iter()
            .any(|(known, _)| known.owned.same(&undoable.owned))
            && !covered(&undoable.owned, steps)
        {
            new.push((undoable, step));
        }
    }
    if new.is_empty() {
        return;
    }

    let mut number = numbering(steps);

    let bundles: Vec<Bundle> = new
        .iter()
        .filter_map(|(undoable, _)| match &undoable.owned {
            Owned::Install { id, .. } => Some(Bundle::Install(id.clone())),
            Owned::Copy { id } => Some(Bundle::Copy(id.clone())),
            Owned::Plan { .. } | Owned::Launch { .. } | Owned::Window { .. } => None,
        })
        .collect();
    if !bundles.is_empty() {
        place(steps, Entry::new(number(), Step::Quit { bundles }));
    }
    new.sort_by_key(|(work, step)| {
        let recency = if step.rank() == PLANS {
            work.claimed
        } else {
            0
        };
        (step.rank(), std::cmp::Reverse(recency))
    });
    // New plans go ahead of those already planned, once every new step
    // that runs before plans is placed.
    let mut plans_at = None;
    for (_, step) in new {
        let entry = Entry::new(number(), step);
        if entry.step.rank() != PLANS {
            place(steps, entry);
            continue;
        }
        let at = plans_at.unwrap_or_else(|| {
            steps
                .iter()
                .position(|entry| entry.step.rank() >= PLANS)
                .unwrap_or(steps.len())
        });
        steps.insert(at, entry);
        plans_at = Some(at + 1);
    }
}

/// What numbers the steps added to `steps`: each after the highest yet.
fn numbering(steps: &[Entry]) -> impl FnMut() -> u32 + use<> {
    let mut next = steps.iter().map(|entry| entry.n).max().unwrap_or(0) + 1;
    move || {
        let n = next;
        next += 1;
        n
    }
}

/// Put `entry` after every step that runs before or with it.
fn place(steps: &mut Vec<Entry>, entry: Entry) {
    let rank = entry.step.rank();
    let at = steps
        .iter()
        .rposition(|known| known.step.rank() <= rank)
        .map_or(0, |last| last + 1);
    steps.insert(at, entry);
}
