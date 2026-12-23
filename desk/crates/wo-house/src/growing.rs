//! A record's audio read while it is still being downloaded. One thread pulls it, range by
//! range, into a file beside where it will be kept; any number of readers follow behind,
//! waiting where they have caught up. Whole, it is moved into its place and is then a file
//! like any other; let go of by everybody before that, the download stops and the part of
//! it goes.
//!
//! By range always: YouTube's servers hold a request without one to the speed the song
//! plays at, and a range that breaks off costs only itself.
use std::collections::HashMap;
use std::io::{Error as IoError, ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};
use std::time::Duration;

/// The first range is small (its first bytes are what a click waits for), the next larger.
const FIRST: u64 = 256 << 10;
const NEXT: u64 = 1 << 20;
const LARGEST: u64 = 4 << 20;
/// Ranges that brought nothing, one after another, before the download is given up.
const TRIES: u32 = 5;

/// A range that could not be had: why, and whether asking again may help.
#[derive(Clone, Debug, PartialEq)]
pub struct Refused {
    pub why: String,
    pub again: bool,
}

/// A range's answer: its bytes, and how long the whole is (None: not said).
pub struct Piece {
    pub total: Option<u64>,
    /// The bytes start at the file's start, whatever was asked (no ranges there).
    pub from_start: bool,
    pub body: Box<dyn Read + Send>,
}

/// Asks for the bytes `from..=to`.
pub type Ask = Box<dyn FnMut(u64, u64) -> Result<Piece, Refused> + Send>;

#[derive(Default)]
struct State {
    have: u64,
    total: Option<u64>,
    /// How it ended (None: still coming).
    end: Option<Result<(), String>>,
}

pub struct Growing {
    part: PathBuf,
    state: Mutex<State>,
    more: Condvar,
}

/// Those on their way, by where each will be kept: asked for twice, downloaded once.
static COMING: Mutex<Option<HashMap<PathBuf, Weak<Growing>>>> = Mutex::new(None);
static PARTS: AtomicU64 = AtomicU64::new(0);

fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// A record's audio: here whole, or on its way.
#[derive(Clone)]
pub enum Sound {
    File(PathBuf),
    Coming(Arc<Growing>),
}

impl Growing {
    /// The one on its way to `to`, or a download of it begun with `ask`.
    pub fn start(to: &Path, ask: impl FnOnce() -> Ask) -> Result<Sound, IoError> {
        let mut coming = locked(&COMING);
        if to.exists() {
            return Ok(Sound::File(to.to_owned()));
        }
        let all = coming.get_or_insert_default();
        all.retain(|_, w| w.strong_count() > 0);
        if let Some(g) = all.get(to).and_then(Weak::upgrade)
            && !matches!(locked(&g.state).end, Some(Err(_)))
        {
            return Ok(Sound::Coming(g));
        }
        if let Some(dir) = to.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let part = to.with_extension(format!("{}-{}.part", std::process::id(), PARTS.fetch_add(1, Ordering::Relaxed)));
        let file = std::fs::File::create(&part)?;
        let g = Arc::new(Growing { part, state: Mutex::default(), more: Condvar::new() });
        all.insert(to.to_owned(), Arc::downgrade(&g));
        let (g2, to, ask) = (g.clone(), to.to_owned(), ask());
        std::thread::Builder::new().name("record-in".into()).spawn(move || g2.pull(file, &to, ask))?;
        Ok(Sound::Coming(g))
    }

    /// Bytes in, and of how many (where that is known).
    pub fn progress(&self) -> (u64, Option<u64>) {
        let s = locked(&self.state);
        (s.have, s.total)
    }

    /// How it ended: None while it is coming.
    pub fn ended(&self) -> Option<Result<(), String>> {
        locked(&self.state).end.clone()
    }

    /// A reader from its start. `stop` set, its reads fail rather than wait.
    pub fn reader(self: &Arc<Self>, stop: Arc<AtomicBool>) -> Result<Reader, IoError> {
        let s = locked(&self.state);
        let _ = &s; // (the part is not moved or taken away while it is opened)
        Ok(Reader { file: std::fs::File::open(&self.part)?, at: 0, from: self.clone(), stop })
    }

    /// Nobody but the thread pulling it holds it: taken off the list (so nobody takes it up
    /// again), and to be stopped.
    fn let_go(self: &Arc<Self>, to: &Path) -> bool {
        let mut coming = locked(&COMING);
        if Arc::strong_count(self) > 1 {
            return false;
        }
        if let Some(all) = coming.as_mut() {
            all.remove(to);
        }
        true
    }

    fn end(&self, how: Result<(), String>) {
        locked(&self.state).end = Some(how);
        self.more.notify_all();
    }

    fn pull(self: Arc<Self>, mut file: std::fs::File, to: &Path, mut ask: Ask) {
        let mut size = FIRST;
        let mut failed = 0;
        let mut buf = vec![0u8; 64 << 10];
        let how = loop {
            let (have, total) = self.progress();
            if total.is_some_and(|t| have >= t) {
                break Ok(());
            }
            if self.let_go(to) {
                break Err("let go of".to_owned());
            }
            let upto = total.map_or(have + size - 1, |t| (have + size).min(t) - 1);
            let mut why = String::from("it broke off");
            match ask(have, upto) {
                Ok(mut p) => {
                    // an answer without ranges after some are in: what is in is passed over
                    let mut skip = if p.from_start { have } else { 0 };
                    if p.total.is_some() {
                        locked(&self.state).total = p.total;
                    }
                    loop {
                        match p.body.read(&mut buf) {
                            Ok(0) => {
                                if p.from_start && p.total.is_none() {
                                    // (a whole one whose length was never said ends here)
                                    let mut s = locked(&self.state);
                                    s.total = Some(s.have);
                                }
                                break;
                            }
                            Ok(n) => {
                                let over = skip.min(n as u64) as usize;
                                skip -= over as u64;
                                if let Err(e) = file.write_all(&buf[over..n]) {
                                    let _ = std::fs::remove_file(&self.part);
                                    return self.end(Err(e.to_string()));
                                }
                                locked(&self.state).have += (n - over) as u64;
                                self.more.notify_all();
                                if Arc::strong_count(&self) == 1 {
                                    break;
                                }
                            }
                            Err(e) => {
                                why = e.to_string();
                                break;
                            }
                        }
                    }
                }
                Err(r) if !r.again => break Err(r.why),
                Err(r) => why = r.why,
            }
            if self.progress().0 > have {
                failed = 0;
                size = (size * 4).clamp(NEXT, LARGEST);
            } else {
                failed += 1;
                if failed >= TRIES {
                    break Err(why);
                }
                std::thread::sleep(Duration::from_millis(150 << failed.min(5)));
            }
        };
        let how = how.and_then(|()| file.flush().and_then(|()| std::fs::rename(&self.part, to)).map_err(|e| e.to_string()));
        if how.is_err() {
            let _ = std::fs::remove_file(&self.part);
        }
        self.end(how);
    }
}

/// Follows a [Growing] from its start.
pub struct Reader {
    file: std::fs::File,
    at: u64,
    from: Arc<Growing>,
    stop: Arc<AtomicBool>,
}

impl Reader {
    /// Waits until `f` has an answer.
    fn wait<T>(&self, f: impl Fn(&State) -> Option<Result<T, IoError>>) -> Result<T, IoError> {
        let mut s = locked(&self.from.state);
        loop {
            if self.stop.load(Ordering::Relaxed) {
                return Err(IoError::other("stopped"));
            }
            if let Some(r) = f(&s) {
                return r;
            }
            s = self.from.more.wait_timeout(s, Duration::from_millis(100)).unwrap_or_else(|e| e.into_inner()).0;
        }
    }
}

impl Read for Reader {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize, IoError> {
        if buf.is_empty() {
            return Ok(0);
        }
        let at = self.at;
        let have = self.wait(|s| match &s.end {
            _ if s.have > at => Some(Ok(s.have)),
            Some(Ok(())) => Some(Ok(s.have)),
            Some(Err(e)) => Some(Err(IoError::new(ErrorKind::ConnectionAborted, e.clone()))),
            None => None,
        })?;
        if have <= at {
            return Ok(0);
        }
        let n = buf.len().min((have - at).min(usize::MAX as u64) as usize);
        let n = self.file.read(&mut buf[..n])?;
        self.at += n as u64;
        Ok(n)
    }
}

impl Seek for Reader {
    fn seek(&mut self, to: SeekFrom) -> Result<u64, IoError> {
        let at = match to {
            SeekFrom::Start(x) => Some(x),
            SeekFrom::Current(x) => self.at.checked_add_signed(x),
            SeekFrom::End(x) => self
                .wait(|s| match (&s.end, s.total) {
                    (_, Some(t)) => Some(Ok(t)),
                    (Some(Err(e)), _) => Some(Err(IoError::new(ErrorKind::ConnectionAborted, e.clone()))),
                    _ => None,
                })?
                .checked_add_signed(x),
        };
        let at = at.ok_or_else(|| IoError::new(ErrorKind::InvalidInput, "before its start"))?;
        self.at = self.file.seek(SeekFrom::Start(at))?;
        Ok(self.at)
    }
}

/// A range's answer out of an HTTP response (206, or 200 where there are no ranges).
pub(crate) fn piece(r: ureq::http::Response<ureq::Body>) -> Piece {
    let head = |n: &str| r.headers().get(n).and_then(|v| v.to_str().ok()).map(str::to_owned);
    let ranged = r.status().as_u16() == 206;
    let total = if ranged { head("content-range").and_then(|v| v.rsplit('/').next()?.parse().ok()) } else { head("content-length").and_then(|v| v.parse().ok()) };
    Piece { total, from_start: !ranged, body: Box::new(r.into_body().into_reader()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn place(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("wo-growing-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d.join("1.m4a")
    }

    fn song(n: usize) -> Vec<u8> {
        (0..n).map(|i| (i * 7 + i / 251) as u8).collect()
    }

    fn go() -> Arc<AtomicBool> {
        Arc::default()
    }

    /// A server of `data`; `each` runs before each answer (its number) and may refuse or cut
    /// it to so many bytes.
    fn serve(data: Vec<u8>, mut each: impl FnMut(u32) -> Result<usize, Refused> + Send + 'static) -> Ask {
        let mut n = 0;
        Box::new(move |from, to| {
            n += 1;
            let most = each(n)?;
            let to = (to as usize + 1).min(data.len());
            let b = data[from as usize..to].iter().copied().take(most).collect::<Vec<_>>();
            Ok(Piece { total: Some(data.len() as u64), from_start: false, body: Box::new(std::io::Cursor::new(b)) })
        })
    }

    fn coming(s: Sound) -> Arc<Growing> {
        match s {
            Sound::Coming(g) => g,
            Sound::File(_) => panic!("here already"),
        }
    }

    #[test]
    fn read_as_it_comes_and_kept_whole() {
        let (to, data) = (place("whole"), song(3_000_000));
        let d = data.clone();
        let g = coming(Growing::start(&to, || serve(d, |n| {
            if n > 1 {
                std::thread::sleep(Duration::from_millis(150));
            }
            Ok(usize::MAX)
        })).unwrap());
        let mut r = g.reader(go()).unwrap();
        let mut first = [0u8; 1000];
        r.read_exact(&mut first).unwrap();
        assert!(g.ended().is_none(), "its first bytes read before it is whole");
        // a second asking follows the same download
        assert!(matches!(Growing::start(&to, || panic!("asked twice")).unwrap(), Sound::Coming(h) if Arc::ptr_eq(&g, &h)));
        r.seek(SeekFrom::Start(0)).unwrap();
        let mut all = vec![];
        r.read_to_end(&mut all).unwrap();
        assert!(all == data);
        assert_eq!(g.ended(), Some(Ok(())));
        assert!(std::fs::read(&to).unwrap() == data);
        assert!(matches!(Growing::start(&to, || panic!("here already")).unwrap(), Sound::File(_)));
        let _ = std::fs::remove_dir_all(to.parent().unwrap());
    }

    #[test]
    fn broken_off_it_goes_on_and_refused_it_says_why() {
        let (to, data) = (place("broken"), song(900_000));
        // every other asking fails, and the rest are cut short
        let g = coming(Growing::start(&to, || serve(data.clone(), |n| if n % 2 == 1 { Err(Refused { why: "busy".into(), again: true }) } else { Ok(200_000) })).unwrap());
        let mut all = vec![];
        g.reader(go()).unwrap().read_to_end(&mut all).unwrap();
        assert!(all == data);
        let gone = place("gone");
        let g = coming(Growing::start(&gone, || serve(vec![1; 10], |_| Err(Refused { why: "not there".into(), again: false }))).unwrap());
        assert!(g.reader(go()).unwrap().read(&mut [0; 4]).unwrap_err().to_string().contains("not there"));
        assert_eq!(std::fs::read_dir(gone.parent().unwrap()).unwrap().count(), 0, "nothing left of it");
        // one that failed is tried anew
        assert!(matches!(Growing::start(&gone, || serve(vec![1; 10], |_| Ok(usize::MAX))).unwrap(), Sound::Coming(_)));
        let _ = std::fs::remove_dir_all(to.parent().unwrap());
        let _ = std::fs::remove_dir_all(gone.parent().unwrap());
    }

    #[test]
    fn let_go_of_it_stops() {
        let to = place("letgo");
        let asked = Arc::new(AtomicU64::new(0));
        let a = asked.clone();
        let g = Growing::start(&to, || serve(song(50_000_000), move |_| {
            a.fetch_add(1, Ordering::Relaxed);
            std::thread::sleep(Duration::from_millis(40));
            Ok(usize::MAX)
        })).unwrap();
        std::thread::sleep(Duration::from_millis(60));
        drop(g);
        let t = Instant::now();
        while std::fs::read_dir(to.parent().unwrap()).unwrap().count() > 0 {
            assert!(t.elapsed() < Duration::from_secs(5), "its part goes");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(asked.load(Ordering::Relaxed) < 10 && !to.exists());
        let _ = std::fs::remove_dir_all(to.parent().unwrap());
    }

    #[test]
    fn a_stopped_reader_does_not_wait() {
        let to = place("stop");
        let g = coming(Growing::start(&to, || serve(song(1000), |_| {
            std::thread::sleep(Duration::from_secs(2));
            Ok(usize::MAX)
        })).unwrap());
        let stop = go();
        let mut r = g.reader(stop.clone()).unwrap();
        stop.store(true, Ordering::Relaxed);
        let t = Instant::now();
        assert!(r.read(&mut [0; 4]).is_err() && t.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn a_server_without_ranges() {
        let (to, data) = (place("noranges"), song(700_000));
        let d = data.clone();
        let mut n = 0;
        let g = coming(Growing::start(&to, move || Box::new(move |_, _| {
            n += 1;
            // cut the first time: the second starts over, and what is in is passed over
            let b = if n == 1 { d[..300_000].to_vec() } else { d.clone() };
            Ok(Piece { total: Some(d.len() as u64), from_start: true, body: Box::new(std::io::Cursor::new(b)) })
        })).unwrap());
        let mut all = vec![];
        g.reader(go()).unwrap().read_to_end(&mut all).unwrap();
        assert!(all == data);
        let _ = std::fs::remove_dir_all(to.parent().unwrap());
    }
}
