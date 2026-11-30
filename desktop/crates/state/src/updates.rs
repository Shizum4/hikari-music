#[cfg(target_os = "linux")]
mod linux;

#[cfg(target_os = "linux")]
use anyhow::Result;
#[cfg(target_os = "linux")]
use gpui::Task;
use gpui::{Context, Entity};
#[cfg(target_os = "linux")]
use std::future::Future;

use crate::{AppSettings, Io};

const VERSION: &str = include_str!("../../../../scripts/VERSION");

/// How often an open window asks the feed again, like the Android app.
#[cfg(target_os = "linux")]
const POLL: std::time::Duration = std::time::Duration::from_secs(15 * 60);

/// One "What's new" line of a release, as `scripts/publish.sh -H icon|title|text` wrote it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
pub struct Highlight {
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub page: String,
    pub highlights: Vec<Highlight>,
    #[cfg(target_os = "linux")]
    linux: linux::LinuxAsset,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateState {
    Quiet,
    Checking,
    Current,
    Offered(Release),
    Installing,
    RollingBack,
    Ready { hub_restarted: bool },
    Failed,
}

impl UpdateState {
    pub fn busy(&self) -> bool {
        matches!(self, Self::Checking | Self::Installing | Self::RollingBack)
    }
}

/// Owns the check and installation across navigation, including the restart prompt.
pub struct Updates {
    state: UpdateState,
    notice: bool,
    settings: Entity<AppSettings>,
    /// The running release's highlights, from the feed while it still describes it.
    whats_new: Vec<Highlight>,
    #[cfg(target_os = "linux")]
    _poll: Task<()>,
    #[cfg(target_os = "linux")]
    installation: Option<linux::Installation>,
    #[cfg(target_os = "linux")]
    io: Io,
    #[cfg(target_os = "linux")]
    task: Option<Task<()>>,
}

impl Updates {
    /// The release version shared by the publisher and both clients.
    pub fn version() -> &'static str {
        VERSION.trim()
    }

    pub fn new(settings: Entity<AppSettings>, io: Io, cx: &mut Context<Self>) -> Self {
        #[cfg(not(target_os = "linux"))]
        let _ = (io, cx);
        #[cfg(target_os = "linux")]
        let (installation, state) = match linux::Installation::running() {
            Some(installation) => (Some(installation), UpdateState::Quiet),
            // A newer build was installed under the open window: offer the restart into it.
            None => match linux::Installation::replaced() {
                Some(installation) => (
                    Some(installation),
                    UpdateState::Ready {
                        hub_restarted: true,
                    },
                ),
                None => (None, UpdateState::Quiet),
            },
        };
        #[cfg(not(target_os = "linux"))]
        let state = UpdateState::Quiet;
        let updates = Self {
            notice: matches!(state, UpdateState::Ready { .. }),
            state,
            settings,
            whats_new: Vec::new(),
            #[cfg(target_os = "linux")]
            _poll: cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(POLL).await;
                    let checked = this.update(cx, |this, cx| {
                        if this.settings.read(cx).check_updates() {
                            this.check(cx);
                        }
                    });
                    if checked.is_err() {
                        return;
                    }
                }
            }),
            #[cfg(target_os = "linux")]
            installation,
            #[cfg(target_os = "linux")]
            io,
            #[cfg(target_os = "linux")]
            task: None,
        };
        #[cfg(target_os = "linux")]
        {
            let mut updates = updates;
            if updates.settings.read(cx).check_updates() {
                updates.check(cx);
            }
            updates
        }
        #[cfg(not(target_os = "linux"))]
        updates
    }

    pub fn state(&self) -> &UpdateState {
        &self.state
    }

    pub fn notice(&self) -> bool {
        self.notice
    }

    pub fn installed(&self) -> bool {
        #[cfg(target_os = "linux")]
        return self.installation.is_some();
        #[cfg(not(target_os = "linux"))]
        false
    }

    pub fn can_rollback(&self) -> bool {
        #[cfg(target_os = "linux")]
        return !self.state.busy()
            && !matches!(self.state, UpdateState::Ready { .. })
            && self
                .installation
                .as_ref()
                .is_some_and(linux::Installation::has_backup);
        #[cfg(not(target_os = "linux"))]
        false
    }

    /// The offered release while its prompt has not been answered yet: once per version.
    pub fn prompt(&self, cx: &gpui::App) -> Option<&Release> {
        match &self.state {
            UpdateState::Offered(release)
                if self.settings.read(cx).update_prompted() != release.version =>
            {
                Some(release)
            }
            _ => None,
        }
    }

    /// Later on the prompt: the release stays offered on Home and in Settings.
    pub fn later(&mut self, cx: &mut Context<Self>) {
        if let UpdateState::Offered(release) = &self.state {
            let version = release.version.clone();
            self.settings
                .update(cx, |settings, cx| settings.set_update_prompted(version, cx));
        }
        self.notice = false;
        cx.notify();
    }

    /// The running release's What's new lines until the card is closed.
    pub fn whats_new(&self, cx: &gpui::App) -> &[Highlight] {
        match self.settings.read(cx).whats_new_closed() == Self::version() {
            true => &[],
            false => &self.whats_new,
        }
    }

    pub fn close_whats_new(&mut self, cx: &mut Context<Self>) {
        self.settings.update(cx, |settings, cx| {
            settings.set_whats_new_closed(Self::version().to_owned(), cx);
        });
        cx.notify();
    }

    pub fn dismiss(&mut self, cx: &mut Context<Self>) {
        self.notice = false;
        cx.notify();
    }

    pub fn check(&mut self, cx: &mut Context<Self>) {
        #[cfg(target_os = "linux")]
        if self.installed()
            && !self.state.busy()
            && !matches!(self.state, UpdateState::Ready { .. })
        {
            let latest = self.io.spawn(linux::latest());
            self.state = UpdateState::Checking;
            cx.notify();
            self.task = Some(cx.spawn(async move |this, cx| {
                let result = crate::join(latest).await;
                this.update(cx, |this, cx| {
                    this.task = None;
                    this.state = match result {
                        Ok((offered, running)) => {
                            if !running.is_empty() {
                                this.whats_new = running;
                            }
                            match offered {
                                Some(release) => UpdateState::Offered(release),
                                None => UpdateState::Current,
                            }
                        }
                        Err(error) => {
                            log::warn!("updates: {error:#}");
                            UpdateState::Failed
                        }
                    };
                    // a failed background check is shown in Settings, not over the page
                    this.notice = matches!(this.state, UpdateState::Offered(_));
                    cx.notify();
                })
                .ok();
            }));
        }
        #[cfg(not(target_os = "linux"))]
        let _ = cx;
    }

    pub fn install(&mut self, cx: &mut Context<Self>) {
        #[cfg(target_os = "linux")]
        if let (Some(installation), UpdateState::Offered(release)) =
            (self.installation.clone(), self.state.clone())
        {
            self.run(UpdateState::Installing, cx, async move {
                Ok(UpdateState::Ready {
                    hub_restarted: installation.install(release).await?,
                })
            });
        }
        #[cfg(not(target_os = "linux"))]
        let _ = cx;
    }

    pub fn rollback(&mut self, cx: &mut Context<Self>) {
        #[cfg(target_os = "linux")]
        if self.can_rollback()
            && let Some(installation) = self.installation.clone()
        {
            let rollback = self.io.spawn_blocking(move || installation.rollback());
            self.run(UpdateState::RollingBack, cx, async {
                Ok(UpdateState::Ready {
                    hub_restarted: crate::join(rollback).await?,
                })
            });
        }
        #[cfg(not(target_os = "linux"))]
        let _ = cx;
    }

    pub fn restart(&mut self, cx: &mut Context<Self>) {
        #[cfg(target_os = "linux")]
        if let (Some(installation), UpdateState::Ready { .. }) = (&self.installation, &self.state) {
            cx.set_restart_path(installation.target());
            cx.restart();
        }
        #[cfg(not(target_os = "linux"))]
        let _ = cx;
    }

    #[cfg(target_os = "linux")]
    fn run(
        &mut self,
        pending: UpdateState,
        cx: &mut Context<Self>,
        work: impl Future<Output = Result<UpdateState>> + Send + 'static,
    ) {
        self.state = pending;
        self.notice = false;
        cx.notify();
        let task = self.io.spawn(work);
        self.task = Some(cx.spawn(async move |this, cx| {
            let result = crate::join(task).await;
            this.update(cx, |this, cx| {
                this.task = None;
                this.state = result.unwrap_or_else(|error| {
                    log::warn!("updates: {error:#}");
                    UpdateState::Failed
                });
                this.notice = matches!(
                    this.state,
                    UpdateState::Offered(_) | UpdateState::Ready { .. } | UpdateState::Failed
                );
                cx.notify();
            })
            .ok();
        }));
    }
}
