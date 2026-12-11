
use std::fs::File;
use std::future::Future;
use std::io::{self, Read, Seek, SeekFrom};
use std::ops::Range;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};
use std::time::Duration;

use anyhow::{Result, bail};
use bytes::Bytes;
use tokio::sync::watch;

pub const PREROLL: usize = 256 * 1024;

const PATIENCE: Duration = Duration::from_secs(20);

const CEILING: usize = 256 * 1024 * 1024;

pub trait Body: Send + 'static {
    fn feed(&mut self, chunk: &[u8], out: &mut Vec<u8>) {
        out.extend_from_slice(chunk);
    }

    fn flush(&mut self, _out: &mut Vec<u8>) {}

    fn limit(&mut self, spool: &mut Spool, _complete: bool) -> usize {
        spool.len()
    }

    fn tail(&self) -> u64 {
        0
    }

    fn ready(&mut self, _spool: &mut Spool, _range: Range<usize>) -> io::Result<()> {
        Ok(())
    }

    fn confidential(&self) -> bool {
        false
    }
}

pub struct Plain;

impl Body for Plain {}

pub trait Source: Send + 'static {
    fn chunk(&mut self) -> impl Future<Output = Result<Option<Bytes>>> + Send;
}

impl Source for reqwest::Response {
    async fn chunk(&mut self) -> Result<Option<Bytes>> {
        Ok(reqwest::Response::chunk(self).await?)
    }
}

pub struct Spool {
    len: usize,
    store: Store,
}

enum Store {
    File(File),
    Memory(Vec<u8>),
}

impl Spool {
    fn new(total: Option<u64>) -> Self {
        match spool_file() {
            Ok(file) => Self {
                len: 0,
                store: Store::File(file),
            },
            Err(error) => {
                log::warn!("playback: cannot spool to disk, buffering in memory: {error}");
                Self::in_memory(total)
            }
        }
    }

    pub(crate) fn in_memory(total: Option<u64>) -> Self {
        let room = total.map_or(0, |total| usize::try_from(total).unwrap_or(CEILING));
        Self {
            len: 0,
            store: Store::Memory(Vec::with_capacity(room.min(CEILING))),
        }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn read_at(&self, at: usize, out: &mut [u8]) -> io::Result<()> {
        let end = self.check(at, out.len())?;
        match &self.store {
            Store::File(file) => read_exact_at(file, out, at as u64),
            Store::Memory(held) => {
                out.copy_from_slice(&held[at..end]);
                Ok(())
            }
        }
    }

    pub fn bytes(&self, range: Range<usize>) -> io::Result<Vec<u8>> {
        let mut out = vec![0; range.end.saturating_sub(range.start)];
        self.read_at(range.start, &mut out)?;
        Ok(out)
    }

    pub(crate) fn append(&mut self, bytes: &[u8]) -> io::Result<()> {
        if let Store::File(file) = &self.store {
            match write_all_at(file, bytes, self.len as u64) {
                Ok(()) => {
                    self.len += bytes.len();
                    return Ok(());
                }
                Err(error) => {
                    log::warn!("playback: cannot spool to disk, buffering in memory: {error}");
                    let mut held = vec![0; self.len];
                    read_exact_at(file, &mut held, 0)?;
                    self.store = Store::Memory(held);
                }
            }
        }
        if let Store::Memory(held) = &mut self.store {
            held.extend_from_slice(bytes);
            self.len = held.len();
        }
        Ok(())
    }

    fn check(&self, at: usize, len: usize) -> io::Result<usize> {
        at.checked_add(len)
            .filter(|end| *end <= self.len)
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "a read runs past what has arrived",
                )
            })
    }
}

struct Buffered<B> {
    spool: Spool,
    total: Option<u64>,
    complete: bool,
    failed: Option<String>,
    body: B,
}

struct Shared<B> {
    state: Mutex<Buffered<B>>,
    filled: Condvar,
}

impl<B: Body> Shared<B> {
    fn held(&self) -> io::Result<MutexGuard<'_, Buffered<B>>> {
        self.state
            .lock()
            .map_err(|_| io::Error::other("the track buffer is poisoned"))
    }

    fn finish(&self, failed: Option<String>) {
        if let Ok(mut state) = self.state.lock() {
            let mut tail = Vec::new();
            state.body.flush(&mut tail);
            let spooled = state.spool.append(&tail);
            if state.failed.is_none() {
                state.failed = failed.or_else(|| spooled.err().map(|error| error.to_string()));
            }
            state.complete = true;
        }
        self.filled.notify_all();
    }
}

pub struct Stream<B = Plain> {
    shared: Arc<Shared<B>>,
    arrived: watch::Receiver<usize>,
}

impl<B> Clone for Stream<B> {
    fn clone(&self) -> Self {
        Self {
            shared: self.shared.clone(),
            arrived: self.arrived.clone(),
        }
    }
}

impl<B: Body> Stream<B> {
    pub fn pulling(source: impl Source, total: Option<u64>, body: B) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::new(Buffered {
                spool: match body.confidential() {
                    true => Spool::in_memory(total),
                    false => Spool::new(total),
                },
                total,
                complete: false,
                failed: None,
                body,
            }),
            filled: Condvar::new(),
        });
        let (progress, arrived) = watch::channel(0usize);
        tokio::spawn(pump(source, Arc::downgrade(&shared), progress));
        Self { shared, arrived }
    }

    pub async fn primed(mut self) -> Result<Self> {
        let wanted = self.total().map_or(PREROLL, |total| {
            usize::try_from(total).unwrap_or(usize::MAX).min(PREROLL)
        });
        self.wait_for(wanted).await?;
        Ok(self)
    }

    pub async fn finished(&self) {
        let mut arrived = self.arrived.clone();
        while !self.done() {
            if arrived.changed().await.is_err() {
                break;
            }
        }
    }

    pub async fn wait_for(&mut self, wanted: usize) -> Result<()> {
        loop {
            let arrived = *self.arrived.borrow_and_update();
            if arrived >= wanted || self.done() {
                break;
            }
            if self.arrived.changed().await.is_err() {
                break;
            }
        }
        match self.failed() {
            Some(failed) => bail!("the stream broke before playback could start: {failed}"),
            None => Ok(()),
        }
    }

    pub fn reader(&self) -> Reader<B> {
        Reader {
            shared: self.shared.clone(),
            head: 0,
            from: 0,
            at: 0,
        }
    }

    pub fn spliced(&self, head: usize, from: usize) -> Reader<B> {
        Reader {
            shared: self.shared.clone(),
            head,
            from,
            at: 0,
        }
    }

    pub fn total(&self) -> Option<u64> {
        let state = self.shared.state.lock().ok()?;
        state
            .total
            .or_else(|| state.complete.then_some(state.spool.len() as u64))
    }

    pub fn with<T>(&self, read: impl FnOnce(&mut B, &mut Spool) -> T) -> Option<T> {
        let mut state = self.shared.state.lock().ok()?;
        let Buffered { spool, body, .. } = &mut *state;
        Some(read(body, spool))
    }

    pub fn done(&self) -> bool {
        self.shared
            .state
            .lock()
            .map(|state| state.complete)
            .unwrap_or(true)
    }

    pub fn failed(&self) -> Option<String> {
        self.shared.state.lock().ok()?.failed.clone()
    }
}

async fn pump<S: Source, B: Body>(
    mut source: S,
    weak: Weak<Shared<B>>,
    progress: watch::Sender<usize>,
) {
    let mut staged = Vec::new();
    loop {
        let chunk = match source.chunk().await {
            Ok(Some(chunk)) => chunk,
            Ok(None) => {
                if let Some(shared) = weak.upgrade() {
                    shared.finish(None);
                }
                progress.send_modify(|_| {});
                return;
            }
            Err(error) => {
                log::warn!("playback: the stream broke: {error:#}");
                if let Some(shared) = weak.upgrade() {
                    shared.finish(Some(format!("{error:#}")));
                }
                progress.send_modify(|_| {});
                return;
            }
        };
        let Some(shared) = weak.upgrade() else {
            return;
        };
        let filled = {
            let Ok(mut state) = shared.state.lock() else {
                return;
            };
            let Buffered { spool, body, .. } = &mut *state;
            if spool.len() + chunk.len() > CEILING {
                drop(state);
                shared.finish(Some(format!("the track is longer than {CEILING} bytes")));
                return;
            }
            staged.clear();
            body.feed(&chunk, &mut staged);
            if let Err(error) = spool.append(&staged) {
                drop(state);
                log::warn!("playback: cannot keep the track: {error}");
                shared.finish(Some(format!("cannot keep the track: {error}")));
                progress.send_modify(|_| {});
                return;
            }
            spool.len()
        };
        shared.filled.notify_all();
        progress.send(filled).ok();
    }
}

pub struct Reader<B = Plain> {
    shared: Arc<Shared<B>>,
    head: usize,
    from: usize,
    at: u64,
}

impl<B: Body> Reader<B> {
    fn place(&self, at: u64) -> u64 {
        match at < self.head as u64 {
            true => at,
            false => self.from as u64 + (at - self.head as u64),
        }
    }

    fn presented(&self, length: usize) -> u64 {
        self.head as u64 + length.saturating_sub(self.from) as u64
    }

    fn end(&self) -> u64 {
        let Ok(mut state) = self.shared.state.lock() else {
            return 0;
        };
        loop {
            if let Some(total) = state.total {
                return self.presented(total as usize);
            }
            if state.complete {
                return self.presented(state.spool.len());
            }
            let Ok((held, timed_out)) = self.shared.filled.wait_timeout(state, PATIENCE) else {
                return 0;
            };
            if timed_out.timed_out() {
                return self.presented(held.spool.len());
            }
            state = held;
        }
    }
}

impl<B: Body> Read for Reader<B> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        let mut state = self.shared.held()?;
        loop {
            let Buffered {
                spool,
                body,
                complete,
                total,
                ..
            } = &mut *state;
            let limit = self.presented(body.limit(spool, *complete));
            if self.at < limit {
                let wanted = match self.at < self.head as u64 {
                    true => out.len().min(self.head - self.at as usize),
                    false => out.len(),
                };
                let start = self.place(self.at) as usize;
                let end = (start + wanted).min(self.place(limit) as usize);
                body.ready(spool, start..end)?;
                spool.read_at(start, &mut out[..end - start])?;
                self.at += (end - start) as u64;
                return Ok(end - start);
            }
            let ending = total
                .map(|total| self.presented(total as usize))
                .is_some_and(|total| self.at + body.tail() >= total && self.at < total);
            if let Some(failed) = &state.failed {
                return Err(io::Error::other(failed.clone()));
            }
            if state.complete || ending {
                return Ok(0);
            }
            let (held, timed_out) = self
                .shared
                .filled
                .wait_timeout(state, PATIENCE)
                .map_err(|_| io::Error::other("the track buffer is poisoned"))?;
            if timed_out.timed_out() {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "the track stopped arriving",
                ));
            }
            state = held;
        }
    }
}

impl<B: Body> Seek for Reader<B> {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let target = match pos {
            SeekFrom::Start(offset) => i128::from(offset),
            SeekFrom::Current(delta) => i128::from(self.at) + i128::from(delta),
            SeekFrom::End(delta) => i128::from(self.end()) + i128::from(delta),
        };
        if target < 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "cannot seek before the start",
            ));
        }
        self.at = target as u64;
        Ok(self.at)
    }
}

fn spool_file() -> io::Result<File> {
    let folder = dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("hikari-music");
    std::fs::create_dir_all(&folder)?;
    tempfile::tempfile_in(folder)
}

#[cfg(unix)]
fn read_exact_at(file: &File, out: &mut [u8], at: u64) -> io::Result<()> {
    std::os::unix::fs::FileExt::read_exact_at(file, out, at)
}

#[cfg(unix)]
fn write_all_at(file: &File, bytes: &[u8], at: u64) -> io::Result<()> {
    std::os::unix::fs::FileExt::write_all_at(file, bytes, at)
}

#[cfg(not(unix))]
fn read_exact_at(mut file: &File, out: &mut [u8], at: u64) -> io::Result<()> {
    file.seek(SeekFrom::Start(at))?;
    file.read_exact(out)
}

#[cfg(not(unix))]
fn write_all_at(mut file: &File, bytes: &[u8], at: u64) -> io::Result<()> {
    use std::io::Write as _;
    file.seek(SeekFrom::Start(at))?;
    file.write_all(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stream<B: Body>(body: B, total: Option<u64>) -> Stream<B> {
        let shared = Arc::new(Shared {
            state: Mutex::new(Buffered {
                spool: Spool::in_memory(total),
                total,
                complete: false,
                failed: None,
                body,
            }),
            filled: Condvar::new(),
        });
        let (_, arrived) = watch::channel(0usize);
        Stream { shared, arrived }
    }

    fn feed<B: Body>(stream: &Stream<B>, chunk: &[u8]) {
        let mut state = stream.shared.state.lock().unwrap();
        let Buffered { spool, body, .. } = &mut *state;
        let mut staged = Vec::new();
        body.feed(chunk, &mut staged);
        spool.append(&staged).unwrap();
    }

    fn finish<B: Body>(stream: &Stream<B>, failed: Option<String>) {
        stream.shared.finish(failed);
    }

    #[test]
    fn a_read_serves_what_arrived_and_then_ends() {
        let stream = stream(Plain, Some(8));
        let mut reader = stream.reader();
        feed(&stream, &[1, 2, 3, 4]);
        finish(&stream, None);

        let mut out = [0u8; 8];
        assert_eq!(reader.read(&mut out).unwrap(), 4);
        assert_eq!(&out[..4], &[1, 2, 3, 4]);
        assert_eq!(reader.read(&mut out).unwrap(), 0, "the body is complete");
    }

    #[test]
    fn seeking_is_absolute_and_clamped_at_zero() {
        let stream = stream(Plain, Some(100));
        finish(&stream, None);
        let mut reader = stream.reader();
        assert_eq!(reader.seek(SeekFrom::Start(5)).unwrap(), 5);
        assert_eq!(reader.seek(SeekFrom::Current(3)).unwrap(), 8);
        assert_eq!(reader.seek(SeekFrom::End(-10)).unwrap(), 90);
        assert!(reader.seek(SeekFrom::Current(-200)).is_err());
    }

    #[test]
    fn a_broken_download_surfaces_as_an_error() {
        let stream = stream(Plain, Some(8));
        let mut reader = stream.reader();
        finish(&stream, Some("the connection dropped".to_owned()));
        assert!(reader.read(&mut [0u8; 8]).is_err());
    }

    struct Half;

    impl Body for Half {
        fn limit(&mut self, spool: &mut Spool, _complete: bool) -> usize {
            spool.len() / 2
        }
    }

    #[test]
    fn a_body_can_hold_back_what_it_has_not_accounted_for() {
        let stream = stream(Half, None);
        let mut reader = stream.reader();
        feed(&stream, &[1, 2, 3, 4, 5, 6]);
        let mut out = [0u8; 6];
        assert_eq!(reader.read(&mut out).unwrap(), 3);
        assert_eq!(&out[..3], &[1, 2, 3]);
    }

    struct Doubling;

    impl Body for Doubling {
        fn feed(&mut self, chunk: &[u8], out: &mut Vec<u8>) {
            out.extend(chunk.iter().map(|byte| byte * 2));
        }

        fn flush(&mut self, out: &mut Vec<u8>) {
            out.push(255);
        }
    }

    #[test]
    fn a_body_shapes_the_bytes_as_they_arrive() {
        let stream = stream(Doubling, None);
        let mut reader = stream.reader();
        feed(&stream, &[1, 2, 3]);
        finish(&stream, None);
        let mut out = Vec::new();
        reader.read_to_end(&mut out).unwrap();
        assert_eq!(out, vec![2, 4, 6, 255], "fed, then flushed");
    }

    #[test]
    fn a_tail_read_does_not_wait_when_the_body_allows_it() {
        struct Probing;
        impl Body for Probing {
            fn tail(&self) -> u64 {
                8
            }
        }

        let stream = stream(Probing, Some(64));
        let mut reader = stream.reader();
        reader.seek(SeekFrom::End(-4)).unwrap();
        assert_eq!(reader.read(&mut [0u8; 4]).unwrap(), 0);
    }

    #[test]
    fn a_spliced_cursor_joins_the_head_to_a_later_part() {
        let stream = stream(Plain, Some(10));
        feed(&stream, &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9]);
        finish(&stream, None);

        let mut reader = stream.spliced(3, 7);
        let mut out = Vec::new();
        reader.read_to_end(&mut out).unwrap();
        assert_eq!(out, vec![0, 1, 2, 7, 8, 9]);
        assert_eq!(reader.seek(SeekFrom::End(0)).unwrap(), 6);
    }
}
