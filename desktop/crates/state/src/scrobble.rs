
use std::time::{Duration, SystemTime};

use gpui::{App, Context, Entity, SharedString, Task};
use music::scrobble::{self, Account, Link, Play, Secret, Service};
use music::{MusicApi, Report, Track};
use std::sync::Arc;
use tokio::sync::mpsc;
use tokio::task::AbortHandle;

use crate::playback::PlaybackEvent;
use crate::{AppSettings, Io, Playback, PlaybackState, Session, join};

const FAILED: &str = "settings-scrobble-failed";

type Reported = (Arc<dyn MusicApi>, String, Report, Duration);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScrobbleState {
    Off,
    Linking,
    On(SharedString),
    Failed(&'static str),
}

pub struct ScrobbleRow {
    service: Arc<dyn Service>,
    account: Account,
    state: ScrobbleState,
    sent: bool,
}

impl ScrobbleRow {
    pub fn id(&self) -> &'static str {
        self.service.id()
    }

    pub fn link(&self) -> Link {
        self.service.link()
    }

    pub fn signup(&self) -> Option<&'static str> {
        self.service.signup()
    }

    pub fn state(&self) -> &ScrobbleState {
        &self.state
    }

    pub fn linked(&self) -> bool {
        matches!(self.state, ScrobbleState::On(_))
    }

    pub fn linking(&self) -> bool {
        matches!(self.state, ScrobbleState::Linking)
    }

    pub fn enabled(&self) -> bool {
        self.account.enabled
    }

    fn live(&self) -> bool {
        self.account.linked() && self.account.enabled
    }
}

pub struct Scrobbling {
    playback: Entity<Playback>,
    session: Entity<Session>,
    settings: Entity<AppSettings>,
    io: Io,
    rows: Vec<ScrobbleRow>,
    play: Option<Play>,
    current: Option<String>,
    started: SystemTime,
    reported: bool,
    position: Duration,
    reports: mpsc::UnboundedSender<Reported>,
    link: Option<Task<()>>,
    waiting: Option<AbortHandle>,
}

impl Scrobbling {
    pub fn new(
        playback: Entity<Playback>,
        session: Entity<Session>,
        settings: Entity<AppSettings>,
        io: Io,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.subscribe(&playback, |this, _, event, cx| match event {
            PlaybackEvent::StartedPlayback => this.begin(cx),
            PlaybackEvent::EndedPlayback => this.end(cx),
            PlaybackEvent::Paused | PlaybackEvent::Seeked => this.moved(cx),
        })
        .detach();
        cx.observe(&playback, |this, _, cx| this.tick(cx)).detach();

        let rows = scrobble::services()
            .into_iter()
            .map(|service| ScrobbleRow {
                service,
                account: Account::default(),
                state: ScrobbleState::Off,
                sent: false,
            })
            .collect();

        let mut scrobbling = Self {
            playback,
            session,
            settings,
            io: io.clone(),
            rows,
            play: None,
            current: None,
            started: SystemTime::now(),
            reported: false,
            position: Duration::ZERO,
            reports: send_reports(&io),
            link: None,
            waiting: None,
        };
        scrobbling.rebuild(cx);
        scrobbling
    }

    pub fn rows(&self) -> &[ScrobbleRow] {
        &self.rows
    }

    pub fn set_enabled(&mut self, service: &str, enabled: bool, cx: &mut Context<Self>) {
        self.settings.update(cx, |settings, cx| {
            settings.set_scrobbling(service, enabled, cx)
        });
        self.rebuild(cx);
    }

    pub fn connect(&mut self, service: &str, secret: Secret, cx: &mut Context<Self>) {
        let Some(index) = self.rows.iter().position(|row| row.id() == service) else {
            return;
        };

        self.stop();
        let service = self.rows[index].service.clone();
        self.rows[index].state = ScrobbleState::Linking;
        cx.notify();

        let connecting = self.io.spawn(async move { service.connect(secret).await });
        self.waiting = Some(connecting.abort_handle());

        self.link = Some(cx.spawn(async move |this, cx| {
            let linked = join(connecting).await;

            this.update(cx, |this, cx| {
                this.link = None;
                this.waiting = None;
                match linked {
                    Ok(account) => {
                        let id = this.rows[index].id();
                        this.rows[index].state = ScrobbleState::Off;
                        this.settings
                            .update(cx, |settings, cx| settings.set_account(id, account, cx));
                        this.rebuild(cx);
                    }
                    Err(error) => {
                        log::warn!("scrobble: cannot link {}: {error:#}", this.rows[index].id());
                        this.rows[index].state = ScrobbleState::Failed(FAILED);
                    }
                }
                cx.notify();
            })
            .ok();
        }));
    }

    pub fn disconnect(&mut self, service: &str, cx: &mut Context<Self>) {
        self.stop();
        self.settings.update(cx, |settings, cx| {
            settings.set_account(service, Account::default(), cx)
        });
        self.rebuild(cx);
    }

    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        self.stop();
        for row in &mut self.rows {
            if row.linking() {
                row.state = ScrobbleState::Off;
            }
        }
        self.rebuild(cx);
    }

    fn stop(&mut self) {
        self.link = None;
        if let Some(waiting) = self.waiting.take() {
            waiting.abort();
        }
    }

    fn rebuild(&mut self, cx: &mut Context<Self>) {
        let accounts = self.settings.read(cx).scrobbling().clone();

        for row in &mut self.rows {
            row.account = accounts.get(row.id()).cloned().unwrap_or_default();
            if row.linking() {
                continue;
            }
            row.state = match row.account.linked() {
                true => ScrobbleState::On(SharedString::from(row.account.name.clone())),
                false => ScrobbleState::Off,
            };
        }
        cx.notify();
    }

    fn begin(&mut self, cx: &mut Context<Self>) {
        let playback = self.playback.read(cx);
        let Some(track) = playback.track() else {
            return;
        };
        let resumed = track.id.is_some() && self.current == track.id;
        if !resumed {
            self.current = track.id.clone();
            self.started = SystemTime::now();
            self.reported = false;
            for row in &mut self.rows {
                row.sent = false;
            }
        }
        self.play = played(track, self.started);
        self.position = playback.position();
        self.report(Report::Playing, cx);
        let Some(play) = self.play.clone() else {
            return;
        };

        for row in &self.rows {
            if !row.live() {
                continue;
            }
            let (service, account, play) = (row.service.clone(), row.account.clone(), play.clone());
            self.io.spawn(async move {
                if let Err(error) = service.now_playing(&account, &play).await {
                    log::warn!(
                        "scrobble: cannot report the current track to {}: {error:#}",
                        service.id()
                    );
                }
            });
        }
    }

    fn moved(&mut self, cx: &mut Context<Self>) {
        let playback = self.playback.read(cx);
        let id = playback.track().and_then(|track| track.id.as_ref());
        if self.current.is_none() || id != self.current.as_ref() {
            return;
        }
        let report = match playback.state() {
            PlaybackState::Playing => Report::Playing,
            _ => Report::Paused,
        };
        self.position = playback.position();
        self.report(report, cx);
    }

    fn end(&mut self, cx: &mut Context<Self>) {
        self.report(Report::Stopped, cx);
        self.play = None;
        self.current = None;
        self.reported = false;
        for row in &mut self.rows {
            row.sent = false;
        }
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        let Some(play) = self.play.clone() else {
            return;
        };
        let playback = self.playback.read(cx);
        if playback.track().and_then(|track| track.id.as_ref()) == self.current.as_ref() {
            self.position = playback.position();
        }
        if *playback.state() != PlaybackState::Playing || !play.earned(playback.position()) {
            return;
        }

        if !self.reported
            && let Some((client, id)) = self.provider(cx)
        {
            self.reported = true;
            let at = play.at;
            self.io.spawn(async move {
                if let Err(error) = client.played(&id, at).await {
                    log::warn!("scrobble: cannot submit the track to its provider: {error:#}");
                }
            });
        }

        for row in &mut self.rows {
            if row.sent || !row.live() {
                continue;
            }
            row.sent = true;

            let (service, account, play) = (row.service.clone(), row.account.clone(), play.clone());
            self.io.spawn(async move {
                if let Err(error) = service
                    .scrobble(&account, std::slice::from_ref(&play))
                    .await
                {
                    log::warn!(
                        "scrobble: cannot submit the track to {}: {error:#}",
                        service.id()
                    );
                }
            });
        }
    }

    fn report(&self, report: Report, cx: &App) {
        let Some((client, id)) = self.provider(cx) else {
            return;
        };
        self.reports.send((client, id, report, self.position)).ok();
    }

    fn provider(&self, cx: &App) -> Option<(Arc<dyn MusicApi>, String)> {
        let id = self.current.clone()?;
        let session = self.session.read(cx);
        let client = match music::is_local_id(&id) {
            true => session.local_client(),
            false => session.client(),
        }?;
        Some((client, id))
    }
}

fn played(track: &Track, at: SystemTime) -> Option<Play> {
    let artist = track
        .artist_refs
        .first()
        .map(|artist| artist.name.clone())
        .unwrap_or_else(|| track.artists.clone());
    if artist.is_empty() || track.name.is_empty() {
        return None;
    }

    Some(Play {
        artist,
        title: track.name.clone(),
        album: Some(track.album.clone()).filter(|album| !album.is_empty()),
        duration: track.duration,
        at,
    })
}

fn send_reports(io: &Io) -> mpsc::UnboundedSender<Reported> {
    let (sender, mut queued) = mpsc::unbounded_channel::<Reported>();
    io.spawn(async move {
        while let Some((client, id, report, position)) = queued.recv().await {
            if let Err(error) = client.report(&id, report, position).await {
                log::warn!("scrobble: cannot report the track to its provider: {error:#}");
            }
        }
    });
    sender
}
