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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub page: String,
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
        let _ = (settings, io, cx);
        let updates = Self {
            state: UpdateState::Quiet,
            notice: false,
            #[cfg(target_os = "linux")]
            installation: linux::Installation::running(),
            #[cfg(target_os = "linux")]
            io,
            #[cfg(target_os = "linux")]
            task: None,
        };
        #[cfg(target_os = "linux")]
        {
            let mut updates = updates;
            if settings.read(cx).check_updates() {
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
            self.run(UpdateState::Checking, cx, async {
                Ok(match linux::latest().await? {
                    Some(release) => UpdateState::Offered(release),
                    None => UpdateState::Current,
                })
            });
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
