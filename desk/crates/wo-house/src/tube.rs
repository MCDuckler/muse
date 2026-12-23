//! A YouTube song's audio straight from YouTube, on this computer's own connection: where
//! it is asked of YouTube's player API as one of its own apps asks (a tenth of a second,
//! against a second and more for yt-dlp starting up and reading pages), then pulled by
//! range and played as it comes ([crate::growing]).
//!
//! The app asked as (its name, version, headers) is what YouTube changes now and then: the
//! house can name another ([set_client]), so that needs no new build of this program. Where
//! YouTube will not answer, the caller has its other ways (yt-dlp here, the house's pool);
//! told to slow down, it is left alone for a while.
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::growing::{Ask, Growing, Refused, Sound, piece};

/// The app YouTube is asked as.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Client {
    /// The `context.client` sent (clientName, clientVersion, …).
    pub context: serde_json::Value,
    /// X-YouTube-Client-Name.
    pub number: String,
    pub user_agent: String,
}

impl Default for Client {
    fn default() -> Self {
        let ua = "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15";
        Client {
            context: serde_json::json!({
                "clientName": "VISIONOS", "clientVersion": "1.02", "deviceMake": "Apple", "deviceModel": "RealityDevice17,1",
                "userAgent": ua, "osName": "visionOS", "osVersion": "26.5.23O471", "hl": "en",
            }),
            number: "101".into(),
            user_agent: ua.into(),
        }
    }
}

/// Why a song's address could not be had.
#[derive(Clone, Debug, PartialEq)]
pub enum NoAddress {
    /// YouTube would not say (a bot check, a rate limit, an app it no longer knows).
    Refused(String),
    /// The song is not to be had: gone, private, not here, for signed-in adults only.
    Gone(String),
    /// It could not be reached.
    Net(String),
}

impl std::fmt::Display for NoAddress {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NoAddress::Refused(w) => write!(f, "YouTube would not say where it is: {w}"),
            NoAddress::Gone(w) => write!(f, "{w}"),
            NoAddress::Net(w) => write!(f, "YouTube could not be reached: {w}"),
        }
    }
}

struct Shared {
    client: Option<Client>,
    /// Who YouTube takes this computer for (it hands one out itself), and since when.
    visitor: Option<(String, Instant)>,
    /// Not asked again before this.
    quiet_until: Option<Instant>,
    /// Addresses had lately: asked for ahead of the click.
    known: Vec<(String, String, Instant)>,
}

static SHARED: Mutex<Shared> = Mutex::new(Shared { client: None, visitor: None, quiet_until: None, known: Vec::new() });

fn shared() -> std::sync::MutexGuard<'static, Shared> {
    SHARED.lock().unwrap_or_else(|e| e.into_inner())
}

/// A visitor is kept this long.
const VISITOR_FOR: Duration = Duration::from_secs(4 * 3600);
/// Pushed back on, YouTube is left alone this long.
const QUIET_FOR: Duration = Duration::from_secs(600);
/// An address is good for hours; one kept is used for this long.
const KNOWN_FOR: Duration = Duration::from_secs(3600);

/// The app to ask as from now on (the house's word).
pub fn set_client(c: Client) {
    let mut s = shared();
    if s.client.as_ref() != Some(&c) {
        s.client = Some(c);
        s.visitor = None;
        s.quiet_until = None;
    }
}

/// A YouTube video id and nothing else: it names a file and goes on a command line.
pub fn is_video_id(s: &str) -> bool {
    s.len() == 11 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn agent() -> &'static ureq::Agent {
    static AGENT: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(8)))
            .timeout_global(Some(Duration::from_secs(30)))
            .http_status_as_error(false)
            .build()
            .into()
    })
}

/// Only YouTube's own audio servers, only over TLS.
pub fn is_theirs(url: &str) -> bool {
    url.strip_prefix("https://").and_then(|r| r.split(['/', '?', '#']).next()).is_some_and(|h| h.ends_with(".googlevideo.com") && !h.contains(['@', ':']))
}

/// The audio to take out of the player's answer: AAC in an m4a, the usual 128 kbit/s one
/// first, the song's own language before a dub.
fn pick(v: &serde_json::Value) -> Option<String> {
    let all = v.pointer("/streamingData/adaptiveFormats")?.as_array()?;
    all.iter()
        .filter(|f| f.get("mimeType").and_then(|m| m.as_str()).is_some_and(|m| m.starts_with("audio/mp4") && m.contains("mp4a")))
        .filter_map(|f| Some((f, f.get("url")?.as_str().filter(|u| is_theirs(u))?)))
        .max_by_key(|(f, _)| {
            let own = f.pointer("/audioTrack/audioIsDefault").and_then(|d| d.as_bool()).unwrap_or(true);
            let usual = f.get("itag").and_then(|i| i.as_i64()) == Some(140);
            // (its loudness evened out by YouTube: not the record as it is)
            let as_is = f.get("isDrc").and_then(|d| d.as_bool()) != Some(true);
            (own, as_is, usual, f.get("bitrate").and_then(|b| b.as_i64()).unwrap_or(0))
        })
        .map(|(_, u)| u.to_owned())
}

/// What the player's answer comes to. `Err(None)`: it wants a visitor (again).
fn judge(v: &serde_json::Value) -> Result<String, Option<NoAddress>> {
    let said = |p: &str| v.pointer(p).and_then(|s| s.as_str()).unwrap_or("").to_owned();
    let (status, reason) = (said("/playabilityStatus/status"), said("/playabilityStatus/reason"));
    let low = reason.to_lowercase();
    match status.as_str() {
        "OK" => pick(v).ok_or_else(|| Some(NoAddress::Refused("no audio in its answer".into()))),
        "LOGIN_REQUIRED" if low.contains("bot") => Err(None),
        "AGE_VERIFICATION_REQUIRED" | "AGE_CHECK_REQUIRED" | "LOGIN_REQUIRED" => Err(Some(NoAddress::Gone(if low.contains("private") { "The video is private".into() } else { "YouTube wants an age-verified account for this one".into() }))),
        "UNPLAYABLE" | "ERROR" | "CONTENT_CHECK_REQUIRED" | "LIVE_STREAM_OFFLINE" => Err(Some(NoAddress::Gone(if reason.is_empty() { "YouTube does not have it".into() } else { reason }))),
        s => Err(Some(NoAddress::Refused(if s.is_empty() { "an answer without words".into() } else { format!("{s} {reason}") }))),
    }
}

/// Where a song's audio is now: asked of YouTube, or known from a moment ago.
pub fn address(video: &str) -> Result<String, NoAddress> {
    if !is_video_id(video) {
        return Err(NoAddress::Gone("not a YouTube video id".into()));
    }
    let (client, mut visitor) = {
        let mut s = shared();
        s.known.retain(|k| k.2.elapsed() < KNOWN_FOR);
        if let Some(k) = s.known.iter().find(|k| k.0 == video) {
            return Ok(k.1.clone());
        }
        if s.quiet_until.is_some_and(|t| Instant::now() < t) {
            return Err(NoAddress::Refused("it asked for quiet".into()));
        }
        (s.client.clone().unwrap_or_default(), s.visitor.as_ref().filter(|v| v.1.elapsed() < VISITOR_FOR).map(|v| v.0.clone()))
    };
    // without a visitor it refuses, and its refusal names one; one it no longer takes: the same
    for _ in 0..3 {
        let v = ask_player(&client, video, visitor.as_deref())?;
        match judge(&v) {
            Ok(url) => {
                let mut s = shared();
                if let Some(vd) = visitor
                    && s.visitor.as_ref().is_none_or(|x| x.0 != vd)
                {
                    s.visitor = Some((vd, Instant::now()));
                }
                s.known.push((video.to_owned(), url.clone(), Instant::now()));
                let over = s.known.len().saturating_sub(200);
                s.known.drain(..over);
                return Ok(url);
            }
            Err(Some(e)) => return Err(e),
            Err(None) => {
                let named = v.pointer("/responseContext/visitorData").and_then(|d| d.as_str()).map(str::to_owned);
                if named.is_none() || named == visitor {
                    break;
                }
                visitor = named;
            }
        }
    }
    let mut s = shared();
    s.visitor = None;
    s.quiet_until = Some(Instant::now() + QUIET_FOR);
    Err(NoAddress::Refused("it takes this computer for a bot".into()))
}

fn ask_player(c: &Client, video: &str, visitor: Option<&str>) -> Result<serde_json::Value, NoAddress> {
    let mut client = c.context.clone();
    if let (Some(v), Some(o)) = (visitor, client.as_object_mut()) {
        o.insert("visitorData".into(), v.into());
    }
    let version = c.context.get("clientVersion").and_then(|v| v.as_str()).unwrap_or("");
    let mut r = agent()
        .post("https://www.youtube.com/youtubei/v1/player?prettyPrint=false")
        .header("User-Agent", &c.user_agent)
        .header("Origin", "https://www.youtube.com")
        .header("X-YouTube-Client-Name", &c.number)
        .header("X-YouTube-Client-Version", version);
    if let Some(v) = visitor {
        r = r.header("X-Goog-Visitor-Id", v);
    }
    let mut a = r
        .send_json(serde_json::json!({ "context": { "client": client }, "videoId": video, "contentCheckOk": true, "racyCheckOk": true }))
        .map_err(|e| NoAddress::Net(e.to_string()))?;
    let status = a.status().as_u16();
    if status == 429 {
        shared().quiet_until = Some(Instant::now() + QUIET_FOR);
        return Err(NoAddress::Refused("too many askings".into()));
    }
    if status >= 400 {
        return Err(NoAddress::Refused(format!("it answered {status}")));
    }
    a.body_mut().read_json().map_err(|e| NoAddress::Net(e.to_string()))
}

/// Where a song streamed from YouTube is kept, by its video.
pub fn file(video: &str) -> Option<PathBuf> {
    is_video_id(video).then(|| crate::folders::cache().map(|c| c.join("wetowl-desk").join("tubes").join(format!("{video}.m4a"))))?
}

/// The file streamed is the one the house has as its record `id`: kept as that too (one
/// file under both names where the disk can), so it is not downloaded again.
pub fn keep_as(video: &str, id: i64) {
    let (Some(from), Some(to)) = (file(video), crate::cache_file(id)) else { return };
    if !from.exists() || to.exists() {
        return;
    }
    if let Some(dir) = to.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if std::fs::hard_link(&from, &to).is_err() {
        let part = to.with_extension("copy.part");
        if std::fs::copy(&from, &part).and_then(|_| std::fs::rename(&part, &to)).is_err() {
            let _ = std::fs::remove_file(&part);
        }
    }
}

/// The song's audio: here, or on its way from YouTube. `find` says where it is; asked again
/// when an address was refused, with how often one was.
pub fn sound(video: &str, find: impl Fn(&str, u32) -> Result<String, NoAddress> + Send + 'static) -> Result<Sound, NoAddress> {
    let to = file(video).ok_or_else(|| NoAddress::Net("no cache folder".into()))?;
    if to.exists() {
        return Ok(Sound::File(to));
    }
    // (asked here, so that what is wrong with the song is known before it is waited for)
    let mut url = Some(find(video, 0)?);
    let video = video.to_owned();
    let mut stale = 0;
    let ask = move || -> Ask {
        Box::new(move |from, to| {
            let at = match &url {
                Some(u) => u.clone(),
                None => {
                    let u = find(&video, stale).map_err(|e| Refused { again: matches!(e, NoAddress::Net(_)), why: e.to_string() })?;
                    url.insert(u).clone()
                }
            };
            let ua = shared().client.clone().unwrap_or_default().user_agent;
            let r = agent().get(&at).header("User-Agent", &ua).header("Range", &format!("bytes={from}-{to}")).call().map_err(|e| Refused { why: e.to_string(), again: true })?;
            match r.status().as_u16() {
                200 | 206 => Ok(piece(r)),
                s => {
                    // an address gone stale (403), or never good: another is asked for, twice
                    url = None;
                    {
                        // (and YouTube asked as somebody new)
                        let mut s = shared();
                        s.known.retain(|k| k.0 != video);
                        s.visitor = None;
                    }
                    stale += 1;
                    Err(Refused { why: format!("YouTube's servers answered {s}"), again: stale <= 2 })
                }
            }
        })
    };
    Growing::start(&to, ask).map_err(|e| NoAddress::Net(e.to_string()))
}

/// The streamed songs kept are let go oldest first, over `cap` bytes.
pub fn trim(cap: u64) {
    let Some(dir) = crate::folders::cache().map(|c| c.join("wetowl-desk").join("tubes")) else { return };
    let Ok(all) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<_> = all.flatten().filter_map(|e| Some((e.path(), e.metadata().ok()?))).filter(|(p, m)| {
        // a part left by a run that was cut off
        let left = p.extension().is_some_and(|x| x == "part") && m.modified().ok().and_then(|t| t.elapsed().ok()).is_some_and(|a| a > Duration::from_secs(86_400));
        if left {
            let _ = std::fs::remove_file(p);
        }
        p.extension().is_some_and(|x| x == "m4a")
    }).map(|(p, m)| (m.modified().ok(), m.len(), p)).collect();
    files.sort();
    let mut size: u64 = files.iter().map(|f| f.1).sum();
    for (_, n, p) in files {
        if size <= cap {
            break;
        }
        if std::fs::remove_file(p).is_ok() {
            size -= n;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_their_servers() {
        assert!(is_theirs("https://rr1---sn-9nj.googlevideo.com/videoplayback?x=1"));
        for u in ["http://rr1.googlevideo.com/x", "https://evil.com/?a=.googlevideo.com", "https://googlevideo.com.evil.com/", "https://a@b.googlevideo.com/", "https://127.0.0.1/"] {
            assert!(!is_theirs(u), "{u}");
        }
        assert!(is_video_id("dQw4w9WgXcQ") && !is_video_id("../../etc/pa") && !is_video_id("dQw4w9WgXc/"));
        assert_eq!(file("../../../abc"), None);
    }

    #[test]
    fn the_usual_audio_in_its_own_language() {
        let f = |itag: i64, mime: &str, own: bool, drc: bool| json!({ "itag": itag, "mimeType": mime, "bitrate": itag * 1000, "isDrc": drc, "audioTrack": { "audioIsDefault": own }, "url": format!("https://r.googlevideo.com/{itag}{own}{drc}") });
        let aac = "audio/mp4; codecs=\"mp4a.40.2\"";
        let v = json!({ "playabilityStatus": { "status": "OK" }, "streamingData": { "adaptiveFormats": [
            f(251, "audio/webm; codecs=\"opus\"", true, false), f(140, aac, false, false), f(140, aac, true, true), f(140, aac, true, false), f(141, aac, true, false), f(137, "video/mp4; codecs=\"avc1\"", true, false),
        ] } });
        assert_eq!(judge(&v), Ok("https://r.googlevideo.com/140truefalse".into()));
        let none = json!({ "playabilityStatus": { "status": "OK" } });
        assert!(matches!(judge(&none), Err(Some(NoAddress::Refused(_)))));
    }

    #[test]
    fn its_refusals_told_apart() {
        let s = |st: &str, why: &str| judge(&json!({ "playabilityStatus": { "status": st, "reason": why } }));
        assert_eq!(s("LOGIN_REQUIRED", "Sign in to confirm you’re not a bot"), Err(None));
        assert!(matches!(s("LOGIN_REQUIRED", "Sign in to confirm your age"), Err(Some(NoAddress::Gone(_)))));
        assert!(matches!(s("ERROR", "This video is unavailable"), Err(Some(NoAddress::Gone(w))) if w == "This video is unavailable"));
        assert!(matches!(s("", ""), Err(Some(NoAddress::Refused(_)))));
    }

    /// The first audio of each of WO_TUBE_IDS (a,b,…), two at a time: how many are refused.
    #[test]
    #[ignore]
    fn many_from_youtube() {
        let ids: Vec<String> = std::env::var("WO_TUBE_IDS").unwrap_or_default().split(',').filter(|i| is_video_id(i)).map(str::to_owned).collect();
        for two in ids.chunks(2) {
            std::thread::scope(|s| {
                for v in two {
                    s.spawn(move || {
                        let url = match address(v) {
                            Ok(u) => u,
                            Err(e) => return eprintln!("{v}: {e}"),
                        };
                        let r = agent().get(&url).header("Range", "bytes=0-262143").call().unwrap();
                        if r.status().as_u16() != 206 {
                            let host = url.split('/').nth(2).unwrap_or("").to_owned();
                            eprintln!("{v}: {} from {host} {:?}", r.status(), r.headers());
                        }
                    });
                }
            });
        }
        eprintln!("{} asked", ids.len());
    }

    /// `cargo test -p wo-house tube -- --ignored --nocapture`: asks YouTube.
    #[test]
    #[ignore]
    fn a_song_from_youtube() {
        use std::io::Read;
        let tmp = std::env::temp_dir().join(format!("wo-tube-{}", std::process::id()));
        // SAFETY: run by itself (ignored)
        unsafe { std::env::set_var("XDG_CACHE_HOME", &tmp) };
        for v in ["dQw4w9WgXcQ", "kJQP7kiw5Fk"] {
            let t = Instant::now();
            let Ok(Sound::Coming(g)) = sound(v, |v, _| address(v)) else { panic!("no sound") };
            let found = t.elapsed();
            let mut r = g.reader(Default::default()).unwrap();
            let mut b = vec![0; 100_000];
            r.read_exact(&mut b).unwrap();
            let first = t.elapsed();
            let mut rest = vec![];
            r.read_to_end(&mut rest).unwrap();
            eprintln!("{v}: address {found:?}, 100 KB {first:?}, all {} KB {:?}", (rest.len() + b.len()) / 1024, t.elapsed());
            assert_eq!(&b[4..8], b"ftyp");
        }
        assert!(matches!(address("aaaaaaaaaaa"), Err(NoAddress::Gone(_))));
        let _ = std::fs::remove_dir_all(tmp);
    }
}
