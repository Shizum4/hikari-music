use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{App, Context, Entity, Task};
use music::{GenreItem, GenreSection, HomeFeed, MusicApi, Track};

use crate::{
    Io, Library, LibraryPart, Network, Session, SessionEvent, Shelf, Sonora, Vault,
    join,
};

const GROUP_SIZE: usize = 10;
const LIMIT: usize = GROUP_SIZE * 3;
const RETRIES: [Duration; 3] = [
    Duration::from_secs(3),
    Duration::from_secs(10),
    Duration::from_secs(30),
];

const PICKS_LIMIT: usize = 30;

const RECENT_LIMIT: usize = 10;

const TASTE: [&str; 3] = [
    "home-from-your-likes",
    "home-played-most",
    "home-back-in-rotation",
];

pub struct Home {
    library: Entity<Library>,
    session: Entity<Session>,
    io: Io,
    recent: Rc<Vec<GenreItem>>,
    picks: Rc<Vec<Track>>,
    quick_picks: Rc<Vec<GenreItem>>,
    picks_seed: u64,
    sections: Rc<Vec<GenreSection>>,
    feeding: bool,
    error: Option<String>,
    failures: usize,
    visible: bool,
    pending: Option<HomeFeed>,
    task: Option<Task<()>>,
    discovery: Option<Task<()>>,
    related: Option<GenreSection>,
    naming: Option<Task<()>>,
    vault: Entity<Vault>,
    taste: Rc<Vec<(&'static str, Vec<GenreItem>)>>,
}

impl Home {
    pub fn new(
        library: Entity<Library>,
        session: Entity<Session>,
        io: Io,
        cx: &mut Context<Self>,
    ) -> Self {
        let picks_seed = fastrand::u64(..);

        cx.subscribe(&session, |this, _, event, cx| match event {
            SessionEvent::SignedIn => this.reload(cx),
            SessionEvent::SignedOut => {
                this.clear();
                cx.notify();
            }
            SessionEvent::LocalChanged => {
                if this.is_local(cx) {
                    this.reload(cx);
                }
            }
            SessionEvent::Reconnected => {}
        })
        .detach();

        cx.observe(&library, |this, _, cx| this.mix(cx)).detach();
        cx.observe(&session, |this, _, cx| {
            this.mix(cx);
            cx.notify();
        })
        .detach();

        let vault = Sonora::global(cx).vault.clone();
        cx.observe(&vault, |this, _, cx| this.taste(cx)).detach();

        let mut home = Self {
            library,
            session,
            io,
            recent: Rc::new(Vec::new()),
            picks: Rc::new(Vec::new()),
            quick_picks: Rc::new(Vec::new()),
            picks_seed,
            sections: Rc::new(Vec::new()),
            feeding: false,
            error: None,
            failures: 0,
            visible: false,
            pending: None,
            task: None,
            discovery: None,
            related: None,
            naming: None,
            vault,
            taste: Rc::default(),
        };
        home.taste(cx);
        home.feed(cx);
        home
    }

    pub fn sections(&self) -> Rc<Vec<GenreSection>> {
        match &self.related {
            Some(related) => Rc::new(std::iter::once(related.clone()).chain(self.sections.iter().cloned()).collect()),
            None => self.sections.clone(),
        }
    }

    pub fn taste_sections(&self) -> Rc<Vec<(&'static str, Vec<GenreItem>)>> {
        self.taste.clone()
    }

    fn taste(&mut self, cx: &mut Context<Self>) {
        let lists = self.vault.update(cx, |vault, cx| vault.taste(cx));
        let taste: Vec<_> = TASTE
            .into_iter()
            .zip(lists)
            .filter(|(_, tracks)| !tracks.is_empty())
            .map(|(key, tracks)| (key, tracks.into_iter().map(GenreItem::Track).collect()))
            .collect();
        if *self.taste != taste {
            self.taste = Rc::new(taste);
            cx.notify();
        }
    }

    pub fn is_feeding(&self) -> bool {
        self.feeding
    }

    pub fn error(&self) -> Option<&str> {
        match self.feeding || self.related.is_some() || !self.sections.is_empty() || !self.quick_picks.is_empty() {
            true => None,
            false => self.error.as_deref(),
        }
    }

    pub fn retry(&mut self, cx: &mut Context<Self>) {
        self.failures = 0;
        self.task = None;
        self.feed(cx);
    }

    fn client(&self, cx: &App) -> Option<Arc<dyn MusicApi>> {
        let session = self.session.read(cx);
        if session.guest() && session.local_client().is_some() {
            session.local_client()
        } else {
            session.client()
        }
    }

    fn shelf(&self, cx: &App) -> Shelf {
        let session = self.session.read(cx);
        if session.guest() && session.local_client().is_some() {
            Shelf::Local
        } else {
            Shelf::Streaming
        }
    }

    pub fn is_local(&self, cx: &App) -> bool {
        self.shelf(cx) == Shelf::Local
    }

    fn clear(&mut self) {
        self.task = None;
        self.naming = None;
        self.discovery = None;
        self.related = None;
        self.recent = Rc::new(Vec::new());
        self.picks = Rc::new(Vec::new());
        self.quick_picks = Rc::new(Vec::new());
        self.sections = Rc::new(Vec::new());
        self.feeding = false;
        self.error = None;
        self.failures = 0;
        self.pending = None;
    }

    pub fn reload(&mut self, cx: &mut Context<Self>) {
        self.clear();
        self.feed(cx);
        cx.notify();
    }

    pub fn feed(&mut self, cx: &mut Context<Self>) {
        if self.feeding || !self.sections.is_empty() {
            return;
        }
        let Some(client) = self.client(cx) else {
            return;
        };

        self.feeding = true;
        self.error = None;
        let io = self.io.clone();
        self.discover(client.clone(), cx);
        self.task = Some(cx.spawn(async move |this, cx| {
            let opened = join(io.spawn(async move { client.home_paged().await })).await;
            let mut feed = match opened {
                Ok(feed) => feed,
                Err(error) => {
                    log::warn!("home: cannot load the feed: {error:#}");
                    this.update(cx, |this, cx| {
                        this.error = Some(crate::blamed(&error, cx));
                        this.fed(cx);
                    })
                    .ok();
                    return;
                }
            };

            while let Some(lot) = feed.recv().await {
                let landed = this.update(cx, |this, cx| {
                    match lot {
                        Ok(feed) => this.land(feed, cx),
                        Err(error) => {
                            log::warn!("home: cannot load the feed: {error:#}");
                            this.error = Some(crate::blamed(&error, cx));
                        }
                    }
                    cx.notify();
                });
                if landed.is_err() {
                    return;
                }
            }
            this.update(cx, |this, cx| this.fed(cx)).ok();
        }));
    }

    fn discover(&mut self, client: Arc<dyn MusicApi>, cx: &mut Context<Self>) {
        if self.is_local(cx) || self.discovery.is_some() || self.related.is_some() {
            return;
        }
        let (seeds, heard) = self.vault.update(cx, |vault, cx| vault.recommendation_seeds(cx));
        if seeds.is_empty() {
            return;
        }
        let io = self.io.clone();
        self.discovery = Some(cx.spawn(async move |this, cx| {
            let result = io.spawn(async move {
                let replies = futures::future::join_all(seeds.iter().map(|seed| client.track_radio(seed, None))).await;
                related_tracks(replies.into_iter().flatten().map(|(tracks, _)| tracks).collect(), heard)
            }).await;
            let items = result.unwrap_or_default();
            this.update(cx, |this, cx| {
                this.discovery = None;
                if !items.is_empty() {
                    this.related = Some(GenreSection {
                        title: i18n::lookup("home-because-you-listened", None).to_string(),
                        items,
                    });
                    cx.notify();
                }
            }).ok();
        }));
    }

    fn land(&mut self, feed: HomeFeed, cx: &mut Context<Self>) {
        self.error = None;
        Network::reached(cx);
        if !self.visible {
            self.pending = None;
            self.take(feed, cx);
            return;
        }

        let mut held = false;
        let mut sections = pruned(&feed.sections);
        for section in &mut sections {
            let shown = self
                .sections
                .iter()
                .find(|shown| shown.title == section.title);
            if let Some(shown) = shown.filter(|shown| shown.items != section.items) {
                *section = shown.clone();
                held = true;
            }
        }
        let grown = feed.listen_again.starts_with(&self.recent);
        let listen_again = match grown {
            true => feed.listen_again.clone(),
            false => self.recent.as_ref().clone(),
        };
        let quick_picks = feed
            .quick_picks
            .clone()
            .filter(|picks| picks.starts_with(&self.picks));
        held |= !grown || (feed.quick_picks.is_some() && quick_picks.is_none());

        self.pending = held.then_some(feed.clone());
        self.take(
            HomeFeed {
                listen_again,
                quick_picks,
                sections,
            },
            cx,
        );
    }

    fn take(&mut self, feed: HomeFeed, cx: &mut Context<Self>) {
        let mut recent = feed.listen_again;
        recent.truncate(RECENT_LIMIT);
        self.recent = Rc::new(recent);
        if let Some(quick_picks) = feed.quick_picks
            && !self.session.read(cx).guest()
        {
            self.picks = Rc::new(quick_picks);
        }
        self.merge();
        self.sections = Rc::new(pruned(&feed.sections));
        self.name_playlists(feed.sections, cx);
    }

    fn merge(&mut self) {
        let mut seen = HashSet::new();
        let recent = self.recent.iter().filter_map(|item| match item {
            GenreItem::Track(track) => Some(track),
            _ => None,
        });
        self.quick_picks = Rc::new(recent.chain(self.picks.iter())
            .filter(|track| track.playable && track.id.as_ref().is_some_and(|id| seen.insert(id)))
            .take(PICKS_LIMIT)
            .cloned()
            .map(GenreItem::Track)
            .collect());
    }

    pub fn set_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        self.visible = visible;
        if visible {
            self.taste(cx);
            return;
        }
        if let Some(pending) = self.pending.take() {
            self.take(pending, cx);
            cx.notify();
        }
    }

    fn fed(&mut self, cx: &mut Context<Self>) {
        self.feeding = false;
        self.mix(cx);
        if self.sections.is_empty() && self.recent.is_empty() {
            if let Some(&after) = RETRIES.get(self.failures) {
                self.failures += 1;
                self.task = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(after).await;
                    this.update(cx, |this, cx| this.feed(cx)).ok();
                }));
            }
        } else {
            self.failures = 0;
        }
        cx.notify();
    }

    fn name_playlists(&mut self, sections: Vec<GenreSection>, cx: &mut Context<Self>) {
        if !sections
            .iter()
            .any(|section| section.items.iter().any(blank))
        {
            return;
        }
        let Some(client) = self.client(cx) else {
            return;
        };

        let io = self.io.clone();
        self.naming = Some(cx.spawn(async move |this, cx| {
            let named = io
                .spawn(async move { client.name_home_playlists(sections).await })
                .await;
            let Ok(named) = named else {
                return;
            };

            this.update(cx, |this, cx| {
                this.sections = Rc::new(named);
                cx.notify();
            })
            .ok();
        }));
    }

    pub fn quick_picks(&self) -> Rc<Vec<GenreItem>> {
        self.quick_picks.clone()
    }

    pub fn is_loading(&self, cx: &App) -> bool {
        let shelf = self.shelf(cx);
        self.session.read(cx).is_pending()
            || (self.feeding && self.quick_picks.is_empty())
            || self.library.read(cx).loading(shelf, LibraryPart::Tracks)
    }

    fn mix(&mut self, cx: &mut Context<Self>) {
        if !self.picks.is_empty() {
            return;
        }
        let shelf = self.shelf(cx);
        let local = picks(&self.library, shelf, self.picks_seed, cx);
        self.picks = if local.is_empty() {
            let tracks = self.vault.update(cx, |vault, cx| vault.tracks(cx));
            Rc::new(mixed_tracks(&tracks, self.picks_seed))
        } else {
            local
        };
        if self.picks.is_empty() {
            return;
        }
        self.merge();
        cx.notify();
    }
}

fn blank(item: &GenreItem) -> bool {
    match item {
        GenreItem::Playlist(playlist) => playlist.name.is_empty(),
        _ => false,
    }
}

fn pruned(sections: &[GenreSection]) -> Vec<GenreSection> {
    sections
        .iter()
        .filter_map(|section| {
            let items: Vec<GenreItem> = section
                .items
                .iter()
                .filter(|item| !blank(item))
                .cloned()
                .collect();

            (!items.is_empty()).then(|| GenreSection {
                title: section.title.clone(),
                items,
            })
        })
        .collect()
}

fn picks(library: &Entity<Library>, shelf: Shelf, seed: u64, cx: &App) -> Rc<Vec<Track>> {
    let tracks = library.read(cx).state(shelf).tracks();
    Rc::new(mixed_tracks(tracks, seed))
}

fn mixed_tracks(tracks: &[Track], seed: u64) -> Vec<Track> {
    let mut random = fastrand::Rng::with_seed(seed);
    let mut selected = tracks
        .iter()
        .enumerate()
        .filter(|(_, track)| track.playable && track.id.is_some())
        .map(|(index, _)| index)
        .take(GROUP_SIZE)
        .collect::<Vec<_>>();
    let recent = selected.iter().copied().collect::<HashSet<_>>();
    let mut remaining = tracks
        .iter()
        .enumerate()
        .filter(|(index, track)| track.playable && track.id.is_some() && !recent.contains(index))
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    random.shuffle(&mut remaining);

    let random_count = GROUP_SIZE.min(remaining.len());
    selected.extend(remaining.drain(..random_count));

    let mut artists = selected
        .iter()
        .map(|index| artist_key(&tracks[*index]))
        .collect::<HashSet<_>>();
    let mut fallback = Vec::new();
    let mut diverse_count = 0;
    for index in remaining {
        if diverse_count < GROUP_SIZE && artists.insert(artist_key(&tracks[index])) {
            selected.push(index);
            diverse_count += 1;
        } else {
            fallback.push(index);
        }
    }

    selected.extend(fallback.into_iter().take(LIMIT - selected.len()));
    let mut mixed = selected
        .into_iter()
        .map(|index| tracks[index].clone())
        .collect::<Vec<_>>();
    random.shuffle(&mut mixed);
    mixed
}

fn related_tracks(mut pools: Vec<Vec<Track>>, mut heard: HashSet<String>) -> Vec<GenreItem> {
    let mut artists = std::collections::HashMap::new();
    let mut picks = Vec::new();
    for pool in &mut pools { pool.reverse(); }
    while pools.iter().any(|pool| !pool.is_empty()) && picks.len() < 20 {
        for pool in &mut pools {
            let Some(track) = pool.pop() else { continue; };
            let Some(id) = track.id.as_ref() else { continue; };
            if !track.playable || !heard.insert(id.clone()) { continue; }
            let artist = artist_key(&track).to_lowercase();
            let count = artists.entry(artist.clone()).or_insert(0);
            if !artist.is_empty() && *count >= 3 { continue; }
            *count += 1;
            picks.push(GenreItem::Track(track));
            if picks.len() == 20 { break; }
        }
    }
    picks
}

fn artist_key(track: &Track) -> &str {
    track
        .artist_refs
        .first()
        .map(|artist| artist.id.as_deref().unwrap_or(&artist.name))
        .unwrap_or(&track.artists)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::time::Duration;

    use music::{ArtistRef, GenreItem, Track};

    use super::{GROUP_SIZE, LIMIT, mixed_tracks};

    fn track(index: usize, artist: usize, playable: bool) -> Track {
        Track {
            id: Some(format!("track-{index}")),
            name: format!("Track {index}"),
            playable,
            artists: format!("Artist {artist}"),
            artist_refs: vec![ArtistRef {
                name: format!("Artist {artist}"),
                id: Some(format!("artist-{artist}")),
            }],
            album: String::new(),
            album_id: None,
            cover: None,
            duration: Duration::from_secs(180),
            added_at: None,
            added_by: None,
            playcount: None,
            popularity: 0,
            explicit: false,
            track_number: 0,
            disc_number: 0,
            tags: Vec::new(),
            languages: Vec::new(),
            credits: Vec::new(),
        }
    }

    #[test]
    fn discovery_filters_heard_and_limits_artist_repeats() {
        let make = |id: &str, artist: &str| {
            let mut song = track(0, 0, true);
            song.id = Some(id.to_owned());
            song.artist_refs.clear();
            song.artists = artist.to_owned();
            song
        };
        let group = |i| make(i, "Main artist");
        let pools = vec![
            vec![group("heard"), group("one"), group("two"), group("three"), group("four")],
            vec![group("one"), make("other", "Other artist")],
        ];
        let found = super::related_tracks(pools, ["heard".to_owned()].into());
        let ids: Vec<&str> = found.iter().filter_map(|item| match item {
            GenreItem::Track(track) => track.id.as_deref(),
            _ => None,
        }).collect();
        assert_eq!(ids, ["one", "other", "two", "three"]);
    }

    #[test]
    fn mixed_selection_is_stable_and_has_no_duplicates() {
        let tracks = (0..60)
            .map(|index| track(index, index, true))
            .collect::<Vec<_>>();

        let first = mixed_tracks(&tracks, 42);
        let second = mixed_tracks(&tracks, 42);
        let ids = first
            .iter()
            .filter_map(|track| track.id.as_ref())
            .collect::<HashSet<_>>();

        assert_eq!(first, second);
        assert_eq!(first.len(), LIMIT);
        assert_eq!(ids.len(), LIMIT);
        for index in 0..GROUP_SIZE {
            let expected = format!("track-{index}");
            assert!(
                first
                    .iter()
                    .any(|track| track.id.as_deref() == Some(expected.as_str()))
            );
        }
    }

    #[test]
    fn mixed_selection_excludes_unavailable_tracks() {
        let tracks = (0..50)
            .map(|index| track(index, index, index % 2 == 0))
            .collect::<Vec<_>>();

        let selected = mixed_tracks(&tracks, 7);

        assert_eq!(selected.len(), 25);
        assert!(selected.iter().all(|track| track.playable));
    }

    #[test]
    fn mixed_selection_adds_artist_variety() {
        let tracks = (0..64)
            .map(|index| track(index, index.saturating_sub(23), true))
            .collect::<Vec<_>>();

        let selected = mixed_tracks(&tracks, 99);
        let artists = selected
            .iter()
            .map(|track| &track.artists)
            .collect::<HashSet<_>>();

        assert!(artists.len() > GROUP_SIZE);
    }
}
