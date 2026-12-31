//! A song's audio, which can be played while the rest of it still arrives.

use std::{
    io::{self, Read, Seek, SeekFrom},
    sync::{
        Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use symphonia::core::io::MediaSource;
use tokio::sync::watch;

use super::Error;

/// How long a read waits for what did not arrive yet. The download gives up earlier by itself.
const PATIENCE: Duration = Duration::from_secs(60);

/// An MP4 file with AAC audio. Clones are the same one.
#[derive(Clone)]
pub struct Audio(Arc<Shared>);

struct Shared {
    arrived: Mutex<Arrived>,
    grown: Condvar,
    /// In bytes, once everything is there.
    size: u64,
    /// Nothing until it is known how the download ended.
    ended: watch::Sender<Option<Result<(), Error>>>,
}

struct Arrived {
    bytes: Vec<u8>,
    problem: Option<String>,
}

impl Audio {
    /// Everything is there already.
    pub fn whole(bytes: Vec<u8>) -> Self {
        let audio = Self::empty(bytes.len() as u64);
        audio.lock().bytes = bytes;
        audio.end(Ok(()));
        audio
    }

    /// Nothing is there yet. It is this many bytes in the end.
    pub(super) fn empty(size: u64) -> Self {
        Self(Arc::new(Shared {
            arrived: Mutex::new(Arrived {
                bytes: Vec::with_capacity(size as usize),
                problem: None,
            }),
            grown: Condvar::new(),
            size,
            ended: watch::Sender::new(None),
        }))
    }

    pub(super) fn add(&self, bytes: &[u8]) {
        self.lock().bytes.extend_from_slice(bytes);
        self.0.grown.notify_all();
    }

    /// Says how the download ended.
    pub(super) fn end(&self, result: Result<(), Error>) {
        self.lock().problem = result.as_ref().err().map(Error::to_string);
        self.0.grown.notify_all();
        self.0.ended.send_replace(Some(result));
    }

    /// The download holds on to it like this, so that it stops once nobody wants the song.
    pub(super) fn downgrade(&self) -> Listeners {
        Listeners(Arc::downgrade(&self.0))
    }

    pub(super) fn bytes(&self) -> Vec<u8> {
        self.lock().bytes.clone()
    }

    pub fn size(&self) -> u64 {
        self.0.size
    }

    pub(super) fn arrived(&self) -> u64 {
        self.lock().bytes.len() as u64
    }

    pub fn is_whole(&self) -> bool {
        self.arrived() >= self.size()
    }

    /// Whether everything before this byte is there. Waits for it, but not longer than this.
    pub fn has(&self, end: u64, patience: Duration) -> Result<bool, String> {
        let end = end.min(self.size());
        let start = Instant::now();
        let mut arrived = self.lock();
        loop {
            if arrived.bytes.len() as u64 >= end {
                return Ok(true);
            }
            if let Some(problem) = &arrived.problem {
                return Err(problem.clone());
            }
            let Some(left) = patience.checked_sub(start.elapsed()) else {
                return Ok(false);
            };
            let waited = self.0.grown.wait_timeout(arrived, left);
            arrived = waited.unwrap_or_else(PoisonError::into_inner).0;
        }
    }

    /// Waits until everything is there and saved.
    pub async fn finished(&self) -> Result<(), Error> {
        let mut ended = self.0.ended.subscribe();
        let result = ended.wait_for(Option::is_some).await;
        result.map_or(Ok(()), |result| result.clone().unwrap_or(Ok(())))
    }

    fn lock(&self) -> MutexGuard<'_, Arrived> {
        let arrived = self.0.arrived.lock();
        arrived.unwrap_or_else(PoisonError::into_inner)
    }
}

/// Whoever still wants the audio.
pub(super) struct Listeners(Weak<Shared>);

impl Listeners {
    pub fn audio(&self) -> Option<Audio> {
        self.0.upgrade().map(Audio)
    }
}

/// Reads the audio like a file, and waits for what is still on its way.
pub struct Reader {
    audio: Audio,
    position: Arc<AtomicU64>,
    seekable: Arc<AtomicBool>,
}

/// Knows about a [`Reader`] that someone else has.
pub struct Progress {
    audio: Audio,
    position: Arc<AtomicU64>,
    seekable: Arc<AtomicBool>,
}

impl Reader {
    /// Going anywhere in it is only possible from [`Progress::allow_seeking`] on, unless all of it
    /// is there. Otherwise the file would be looked through to its end first.
    pub fn new(audio: Audio) -> (Self, Progress) {
        let position = Arc::new(AtomicU64::new(0));
        let seekable = Arc::new(AtomicBool::new(audio.is_whole()));
        let progress = Progress {
            audio: audio.clone(),
            position: position.clone(),
            seekable: seekable.clone(),
        };
        let reader = Self {
            audio,
            position,
            seekable,
        };
        (reader, progress)
    }
}

impl Progress {
    pub fn allow_seeking(&self) {
        self.seekable.store(true, Ordering::Relaxed);
    }

    /// Whether this many bytes after the ones that were read are there.
    pub fn has_next(&self, bytes: u64, patience: Duration) -> Result<bool, String> {
        let position = self.position.load(Ordering::Relaxed);
        self.audio.has(position + bytes, patience)
    }

    pub fn audio(&self) -> &Audio {
        &self.audio
    }
}

impl Read for Reader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let position = self.position.load(Ordering::Relaxed);
        if buffer.is_empty() || position >= self.audio.size() {
            return Ok(0);
        }
        match self.audio.has(position + 1, PATIENCE) {
            Ok(true) => {}
            Ok(false) => return Err(io::ErrorKind::TimedOut.into()),
            Err(problem) => return Err(io::Error::other(problem)),
        }
        let arrived = self.audio.lock();
        let rest = &arrived.bytes[position as usize..];
        let count = rest.len().min(buffer.len());
        buffer[..count].copy_from_slice(&rest[..count]);
        self.position
            .store(position + count as u64, Ordering::Relaxed);
        Ok(count)
    }
}

impl Seek for Reader {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let position = match to {
            SeekFrom::Start(position) => Some(position),
            SeekFrom::End(offset) => self.audio.size().checked_add_signed(offset),
            SeekFrom::Current(offset) => {
                let position = self.position.load(Ordering::Relaxed);
                position.checked_add_signed(offset)
            }
        };
        let position = position.ok_or(io::ErrorKind::InvalidInput)?;
        self.position.store(position, Ordering::Relaxed);
        Ok(position)
    }
}

impl MediaSource for Reader {
    fn is_seekable(&self) -> bool {
        self.seekable.load(Ordering::Relaxed)
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.audio.size())
    }
}

#[cfg(test)]
mod tests {
    use std::thread;

    use super::*;

    const SOON: Duration = Duration::from_millis(5);

    #[test]
    fn a_reader_waits_for_what_is_on_its_way() {
        let audio = Audio::empty(6);
        audio.add(b"abc");
        let (mut reader, progress) = Reader::new(audio.clone());
        assert_eq!(progress.has_next(3, SOON), Ok(true));
        assert_eq!(progress.has_next(4, SOON), Ok(false));
        let later = thread::spawn(move || {
            thread::sleep(Duration::from_millis(30));
            audio.add(b"def");
            audio.end(Ok(()));
        });
        let mut all = Vec::new();
        reader.read_to_end(&mut all).unwrap();
        assert_eq!(all, b"abcdef");
        // More than there is only means the end.
        assert_eq!(progress.has_next(100, SOON), Ok(true));
        later.join().unwrap();
    }

    #[test]
    fn a_reader_goes_anywhere_once_it_may() {
        let (mut reader, progress) = Reader::new(Audio::empty(3));
        assert!(!reader.is_seekable());
        progress.allow_seeking();
        assert!(reader.is_seekable());
        let (reader_of_all, _) = Reader::new(Audio::whole(b"abc".into()));
        assert!(reader_of_all.is_seekable());
        assert_eq!(reader.seek(SeekFrom::End(-1)).unwrap(), 2);
        assert!(reader.seek(SeekFrom::Current(-3)).is_err());
    }

    #[test]
    fn what_arrived_is_played_before_a_problem_counts() {
        let audio = Audio::empty(6);
        audio.add(b"abc");
        audio.end(Err(Error::Failed("gone".into())));
        let (mut reader, progress) = Reader::new(audio);
        assert_eq!(progress.has_next(3, SOON), Ok(true));
        assert!(progress.has_next(4, SOON).unwrap_err().contains("gone"));
        let mut bytes = [0; 3];
        reader.read_exact(&mut bytes).unwrap();
        assert!(reader.read(&mut bytes).is_err());
    }

    #[test]
    fn the_download_knows_when_nobody_wants_the_song() {
        let audio = Audio::empty(6);
        let listeners = audio.downgrade();
        assert!(listeners.audio().is_some());
        drop(audio);
        assert!(listeners.audio().is_none());
    }

    #[tokio::test]
    async fn the_end_is_told_whenever_someone_asks() {
        let audio = Audio::empty(1);
        let waiting = tokio::spawn({
            let audio = audio.clone();
            async move { audio.finished().await }
        });
        audio.add(b"a");
        audio.end(Ok(()));
        assert_eq!(waiting.await.unwrap(), Ok(()));
        assert_eq!(audio.finished().await, Ok(()));
    }
}
