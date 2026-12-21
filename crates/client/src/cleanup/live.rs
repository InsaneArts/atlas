//! A cleanup's hands in the real helper: its app list and window list,
//! Atlas's own quit script, a window's close button, the environment
//! worker, and the copy root, under the control the cleanup holds.
use super::{
    plan::{Collection, Job},
    run::{Closed, Hands, JobEnd, Quitted, Where},
    targets::{still_in_installs, still_running},
};
use crate::{
    agent::{self, Quitting},
    app_selection::Process,
    client::{Actor, AppList, Client, Verified, WINDOW_LOOKUP},
    collect::{self, Intact},
    environment::{self, InstallState, PlanState, RemovalReply, Undone},
    handoff::Copies,
    host_session::Key,
};
use atlas_control::Ownership;
use atlas_core::{
    error::{Code, Error, Result},
    files::Token,
    process::Start,
    protocol::{JobId, Shown},
};
use std::time::{Duration, Instant};

/// How long a closed window is waited for to leave the helper's window
/// list.
const CLOSE_WAIT: Duration = Duration::from_secs(5);

/// How often the helper's windows are read while a cleanup waits.
const POLL: Duration = Duration::from_millis(200);

fn unknown_process() -> Error {
    Error::new(
        Code::Windows,
        "The helper could not verify which process owns the window. Try cleanup again.",
    )
}

pub(super) struct Live<'a> {
    client: &'a Client,
    /// The control a cleanup that acts holds; none for a preview, which
    /// only reads.
    ownership: Option<&'a Ownership>,
    copies: Copies,
    /// Whether an earlier outcome was unknown when control was taken.
    unknown: bool,
}

impl<'a> Live<'a> {
    /// Hands that only read, for a preview.
    pub(super) fn reading(client: &'a Client) -> Self {
        Self {
            client,
            ownership: None,
            copies: Copies::of(&client.desktop()),
            unknown: false,
        }
    }

    /// Hands that act under `ownership`.
    pub(super) fn acting(client: &'a Client, ownership: &'a Ownership, unknown: bool) -> Self {
        Self {
            ownership: Some(ownership),
            unknown,
            ..Self::reading(client)
        }
    }

    fn held(&self) -> Result<&Ownership> {
        self.ownership
            .ok_or_else(|| Error::new(Code::State, "A cleanup preview changes nothing"))
    }

    fn check_stop(&self) -> Result<()> {
        self.client.controller.interrupt().check()?;
        if self.stopped() {
            return Err(Error::stopped());
        }
        Ok(())
    }

    /// Where window `number` of process `pid` that started at `start` is
    /// in the helper `verified`: read in every ordinary window of the
    /// helper, on screen or not, then in those on screen.
    async fn whereabouts_in(
        &self,
        verified: &Verified,
        app: &str,
        pid: i64,
        start: Start,
        number: i64,
    ) -> Result<Where> {
        if !self.open_in(verified, pid, start, number).await? {
            return Ok(Where::Gone);
        }
        if self.ownership.is_some() {
            self.check_stop()?;
        }
        if !agent::browser_owns(&self.client.apps_in(verified).await?, app, pid, start) {
            return Err(unknown_process());
        }
        let shown = self
            .client
            .windows_in(Some(verified), false, WINDOW_LOOKUP)
            .await?;
        match shown.visible(pid, start, number) {
            Some(true) => Ok(Where::Shown),
            Some(false) => Ok(Where::OffScreen),
            None => Err(unknown_process()),
        }
    }

    /// Whether the helper `verified` has window `number` of process `pid`
    /// that started at `start` open, on screen or not.
    async fn open_in(
        &self,
        verified: &Verified,
        pid: i64,
        start: Start,
        number: i64,
    ) -> Result<bool> {
        self.client
            .ordinary_windows_in(verified, WINDOW_LOOKUP)
            .await?
            .holds(pid, start, number)
            .ok_or_else(unknown_process)
    }
}

impl Hands for Live<'_> {
    fn copies(&self) -> &Copies {
        &self.copies
    }

    async fn apps(&self) -> Result<AppList> {
        self.client.running_apps().await
    }

    async fn plan_states(&self, ids: &[Token]) -> Result<Vec<PlanState>> {
        environment::plan_states(self.client, ids).await
    }

    async fn installs(&self, ids: &[Token]) -> Result<Vec<InstallState>> {
        environment::install_states(self.client, ids, None).await
    }

    async fn quit(
        &self,
        processes: &[Process],
        folders: &[String],
        installs: &[Token],
    ) -> Result<Quitted> {
        let ownership = self.held()?;
        let started = Instant::now();
        // Done once nothing in a fresh list runs from the task's bundles,
        // whatever it is called.
        let left = |apps: &AppList, _: &[u64]| {
            still_running(apps, folders)
                .into_iter()
                .map(|app| match app.name() {
                    Some(name) if !name.is_empty() => name.to_owned(),
                    _ => format!("process {}", app.pid()),
                })
                .collect()
        };
        let quitting =
            agent::quit_until(self.client, ownership, processes, left, agent::QUIT_WAIT).await?;
        if let Quitting::TimedOut { still } = quitting {
            return Ok(Quitted::TimedOut(format!(
                "{} did not quit within {} seconds",
                still.join(", "),
                agent::QUIT_WAIT.as_secs()
            )));
        }

        // Processes that are not apps, such as helpers running from an
        // install, are seen only by the helper's own process list.
        loop {
            let answer = environment::install_states(self.client, installs, None).await?;
            let still = still_in_installs(&answer);
            if still == 0 {
                return Ok(Quitted::Gone);
            }
            if started.elapsed() >= agent::QUIT_WAIT {
                return Ok(Quitted::TimedOut(format!(
                    "{} running from an installed app did not quit within {} seconds",
                    atlas_core::name::count(still, "process"),
                    agent::QUIT_WAIT.as_secs()
                )));
            }
            tokio::time::sleep(POLL).await;
        }
    }

    async fn whereabouts(&self, app: &str, pid: i64, start: Start, window: i64) -> Result<Where> {
        let verified = self.client.verify().await?;
        self.whereabouts_in(&verified, app, pid, start, window)
            .await
    }

    async fn close_window(&self, app: &str, pid: i64, start: Start, window: i64) -> Result<Closed> {
        let ownership = self.held()?;
        self.check_stop()?;
        let verified = self.client.verify().await?;
        match self
            .whereabouts_in(&verified, app, pid, start, window)
            .await?
        {
            Where::Gone => return Ok(Closed::AlreadyGone),
            Where::OffScreen => {
                return Ok(Closed::NotShown(format!(
                    "Window {window} of {app} is open but not on screen (minimized, hidden or on \
                     another Space), so its close button was not pressed"
                )));
            }
            Where::Shown => {}
        }
        self.check_stop()?;
        // Even when initiated by the person, this is policy-checked
        // automation, never input under a viewer lease. The receipt
        // retains the actual requester.
        let mut automated = self.client.clone();
        automated.actor = Actor::Agent;
        automated.doing = Some(crate::doing::Doing::new("cleanup"));
        agent::press_close(&automated, ownership, &verified, pid, start, window).await?;

        // Only the read-only polling can be dropped at this deadline. The
        // press above must finish, including the release of its input grant.
        let wait = async {
            loop {
                self.check_stop()?;
                if !self.open_in(&verified, pid, start, window).await? {
                    return Ok(Closed::Gone);
                }
                tokio::time::sleep(POLL).await;
            }
        };
        if let Ok(result) = tokio::time::timeout(CLOSE_WAIT, wait).await {
            return result;
        }
        self.check_stop()?;
        Ok(Closed::StillOpen(format!(
            "Window {window} of {app} was not confirmed closed {} seconds after its close button \
             was pressed. It may be asking something first.",
            CLOSE_WAIT.as_secs()
        )))
    }

    async fn undo_plan(&self, plan: &Token) -> Result<Undone> {
        environment::undo_plan(self.client, self.held()?, plan).await
    }

    async fn remove_install(&self, install: &Token) -> Result<RemovalReply> {
        environment::remove_app(self.client, self.held()?, install)
            .await
            .map(RemovalReply::read)
    }

    fn intact(&self, collection: &Collection) -> Intact {
        match self.client.output_dir() {
            Ok(output) => collect::intact(output, Some(&collection.task), &collection.receipt),
            Err(_) => Intact {
                unknown: true,
                ..Intact::default()
            },
        }
    }

    async fn job(&self, task: &Key, id: &JobId) -> Result<Shown> {
        crate::jobs::show_for_cleanup(self.client, task, id).await
    }

    async fn jobs_of(
        &self,
        session: &Key,
        task: Option<&Key>,
    ) -> Result<crate::jobs::Inventory<Job>> {
        Ok(crate::jobs::of_session(self.client, session, task)
            .await?
            .select(|job| {
                Some(Job {
                    task: job.task?,
                    id: job.id,
                    name: job.name,
                })
            }))
    }

    async fn stop_job(&self, task: &Key, id: &JobId) -> Result<JobEnd> {
        self.held()?;
        let reply = crate::jobs::stop_for_cleanup(self.client, task, id).await?;
        Ok(JobEnd::read(&reply))
    }

    fn unknown(&self) -> bool {
        self.unknown
    }

    fn stopped(&self) -> bool {
        // A Stop is for agents: the person's own cleanup goes on.
        self.client.actor == Actor::Agent && self.client.stop_marked()
    }

    fn interrupted(&self) -> bool {
        self.client.controller.interrupt().asked().is_some()
    }
}
