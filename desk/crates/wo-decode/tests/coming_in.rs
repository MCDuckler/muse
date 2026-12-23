//! A record decoded while it comes in gives the samples it gives whole, and, where its file
//! can be read straight through, its first sound long before its last byte. Files made here
//! with ffmpeg (without it: skipped), and WO_DECODE_RECORDS=a.m4a:b.mp3:… besides.
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use wo_decode::{Error, Sink};

/// Hands its bytes over a few at a time, and says how far it was read.
struct Bytes {
    all: Arc<Vec<u8>>,
    at: usize,
    furthest: Arc<AtomicUsize>,
}

impl Read for Bytes {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        let n = b.len().min(1000).min(self.all.len().saturating_sub(self.at));
        b[..n].copy_from_slice(&self.all[self.at..self.at + n]);
        self.at += n;
        self.furthest.fetch_max(self.at, Ordering::Relaxed);
        Ok(n)
    }
}

impl Seek for Bytes {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.at = match to {
            SeekFrom::Start(x) => x as usize,
            SeekFrom::Current(x) => (self.at as i64 + x) as usize,
            SeekFrom::End(x) => (self.all.len() as i64 + x) as usize,
        };
        Ok(self.at as u64)
    }
}

/// The samples, and how much of the file had been read at the first of them.
struct Heard {
    pcm: Vec<i16>,
    furthest: Arc<AtomicUsize>,
    first_at: Option<usize>,
}

impl Sink for Heard {
    fn take(&mut self, pcm: &[i16]) -> Result<(), Error> {
        self.first_at.get_or_insert_with(|| self.furthest.load(Ordering::Relaxed));
        self.pcm.extend_from_slice(pcm);
        Ok(())
    }
}

/// (Is it the same, the share of the file read at its first sound.)
fn both(path: &Path) -> (bool, f64) {
    let mut whole: Vec<i16> = vec![];
    wo_decode::decode(path, 48_000, &mut whole).unwrap();
    let all = Arc::new(std::fs::read(path).unwrap());
    let furthest = Arc::new(AtomicUsize::new(0));
    let mut heard = Heard { pcm: vec![], furthest: furthest.clone(), first_at: None };
    wo_decode::decode_coming(|| Ok(Bytes { all: all.clone(), at: 0, furthest: furthest.clone() }), 48_000, &mut heard).unwrap();
    assert!(whole.len() > 48_000);
    (whole == heard.pcm, heard.first_at.unwrap() as f64 / all.len() as f64)
}

#[test]
fn coming_in_is_as_whole() {
    let dir = std::env::temp_dir().join(format!("wo-coming-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // (file, its codec's arguments, whether it sounds before it is all in)
    let kinds: [(&str, &[&str], bool); 6] = [
        ("house.m4a", &["-c:a", "aac", "-movflags", "+faststart"], true),
        ("tube.m4a", &["-c:a", "aac", "-movflags", "+frag_keyframe+empty_moov+default_base_moof", "-frag_duration", "5000000"], true),
        ("index-last.m4a", &["-c:a", "aac"], false),
        ("song.mp3", &["-c:a", "libmp3lame"], true),
        ("song.flac", &["-c:a", "flac"], true),
        ("song.opus", &["-c:a", "libopus"], false),
    ];
    let mut made = 0;
    for (name, codec, early) in kinds {
        let to = dir.join(name);
        let ok = Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", "anoisesrc=d=30:c=pink:a=0.4,aformat=channel_layouts=stereo:sample_rates=44100"]).args(codec).arg(&to).status().is_ok_and(|s| s.success());
        if !ok {
            eprintln!("{name}: no ffmpeg (or not this codec): skipped");
            continue;
        }
        made += 1;
        let (same, at) = both(&to);
        eprintln!("{name}: same {same}, sounds with {:.0} % of it in", at * 100.0);
        assert!(same, "{name}: other samples than whole");
        assert!(!early || at < 0.4, "{name}: read {at:.2} of it before its first sound");
    }
    let _ = std::fs::remove_dir_all(&dir);
    eprintln!("{made} kinds");
    for p in std::env::var("WO_DECODE_RECORDS").unwrap_or_default().split(':').filter(|p| !p.is_empty()).map(PathBuf::from) {
        let (same, at) = both(&p);
        eprintln!("{}: same {same}, sounds with {:.0} % of it in", p.display(), at * 100.0);
        assert!(same && at < 0.4, "{}", p.display());
    }
}
