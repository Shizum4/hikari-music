use std::time::Duration;

use gpui::{App, Context, Entity, EventEmitter, Task};

use crate::session::Session;
use crate::{Io, Sonora};

const PROBE: [Duration; 4] = [
    Duration::from_secs(3),
    Duration::from_secs(5),
    Duration::from_secs(10),
    Duration::from_secs(30),
];
const PATIENCE: Duration = Duration::from_secs(4);
const PORT: u16 = 443;

pub struct Reconnected;

pub struct Network {
    session: Entity<Session>,
    io: Io,
    lost: bool,
    probe: Option<Task<()>>,
}

impl EventEmitter<Reconnected> for Network {}

impl Network {
    pub fn new(session: Entity<Session>, io: Io) -> Self {
        Self {
            session,
            io,
            lost: false,
            probe: None,
        }
    }

    pub fn global(cx: &App) -> Entity<Self> {
        Sonora::global(cx).network.clone()
    }

    pub fn lost(cx: &App) -> bool {
        match cx.try_global::<Sonora>() {
            Some(sonora) => sonora.network.read(cx).lost,
            None => false,
        }
    }

    pub fn failed(reason: &str, cx: &mut App) {
        if !music::trouble::offline(reason) {
            return;
        }
        let Some(network) = cx
            .try_global::<Sonora>()
            .map(|sonora| sonora.network.clone())
        else {
            return;
        };
        network.update(cx, |this, cx| {
            if this.lost {
                return;
            }
            log::warn!("network: the connection is gone: {reason}");
            this.lost = true;
            this.watch(cx);
            cx.notify();
            cx.refresh_windows();
        });
    }

    pub fn reached(cx: &mut App) {
        let Some(network) = cx
            .try_global::<Sonora>()
            .map(|sonora| sonora.network.clone())
        else {
            return;
        };
        network.update(cx, |this, cx| this.found(cx));
    }

    fn found(&mut self, cx: &mut Context<Self>) {
        if !self.lost {
            return;
        }
        log::info!("network: the connection is back");
        self.lost = false;
        self.probe = None;
        cx.notify();
        cx.refresh_windows();
        cx.emit(Reconnected);
    }

    fn watch(&mut self, cx: &mut Context<Self>) {
        let io = self.io.clone();

        self.probe = Some(cx.spawn(async move |this, cx| {
            for tried in 0.. {
                let wait = PROBE[tried.min(PROBE.len() - 1)];
                cx.background_executor().timer(wait).await;

                let Ok(host) = this.update(cx, |this, cx| this.session.read(cx).reach()) else {
                    return;
                };
                let Some(host) = host else {
                    continue;
                };
                let reached = io
                    .spawn(async move {
                        let connect = tokio::net::TcpStream::connect((host.as_str(), PORT));
                        match tokio::time::timeout(PATIENCE, connect).await {
                            Ok(answer) => answer.is_ok(),
                            Err(_) => false,
                        }
                    })
                    .await;
                if matches!(reached, Ok(true)) {
                    this.update(cx, |this, cx| this.found(cx)).ok();
                    return;
                }
            }
        }));
    }
}
