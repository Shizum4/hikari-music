use std::time::{Duration, Instant};

use gpui::{App, Context, Entity, Task};
use music::progress::Progress;

use crate::Session;

const TICK: Duration = Duration::from_millis(100);

pub struct Scan {
    running: bool,
    started: Option<Instant>,
    asked: bool,
    done: Option<Duration>,
    seen: bool,
    poll: Option<Task<()>>,
}

impl Scan {
    pub fn new(session: Entity<Session>, cx: &mut Context<Self>) -> Self {
        cx.observe(&session, |this, session, cx| {
            this.follow(session.read(cx).scanning(), cx);
        })
        .detach();

        let scanning = session.read(cx).scanning();
        let mut scan = Self {
            running: false,
            started: None,
            asked: false,
            done: None,
            seen: false,
            poll: None,
        };
        scan.follow(scanning, cx);
        scan
    }

    pub fn global(cx: &App) -> Entity<Self> {
        crate::Sonora::global(cx).scan.clone()
    }

    pub fn progress(&self) -> Option<Progress> {
        self.running.then(music::progress::scanning).flatten()
    }

    pub fn done(&self) -> Option<Duration> {
        self.done
    }

    pub fn asked(&mut self) {
        self.asked = true;
    }

    pub fn viewing_settings(&mut self, viewing: bool, cx: &mut Context<Self>) {
        match viewing {
            true => self.seen = self.done.is_some(),
            false if self.seen => {
                self.done = None;
                self.seen = false;
                cx.notify();
            }
            false => {}
        }
    }

    fn follow(&mut self, scanning: bool, cx: &mut Context<Self>) {
        if scanning == self.running {
            return;
        }
        self.running = scanning;
        match scanning {
            true => {
                self.started = Some(Instant::now());
                self.done = None;
                self.seen = false;
                self.poll = Some(cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor().timer(TICK).await;
                        if this.update(cx, |_, cx| cx.notify()).is_err() {
                            return;
                        }
                    }
                }));
            }
            false => {
                self.poll = None;
                let took = self.started.take().map(|started| started.elapsed());
                if self.asked && !music::progress::interrupted() {
                    self.done = took;
                }
                self.asked = false;
            }
        }
        cx.notify();
    }
}
