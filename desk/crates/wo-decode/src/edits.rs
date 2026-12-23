//! An MP4's edit list: where the music starts in the decoded samples and how long it
//! plays. An AAC encoder puts priming frames before the music (1600 or 1024 in the
//! house's records, from the edit list's media_time) and pads the last packet; ffmpeg
//! honours the edit list and symphonia 0.6 does not read it ("edits are not currently
//! supported"). The house's beat grids count from ffmpeg's first sample, so a decode
//! that kept the priming would put every beat 36 ms late. Measured in
//! tests/against_ffmpeg.rs.
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// Frames at the record's rate.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Edit {
    /// Decoded frames before the music.
    pub skip: u64,
    /// Frames of music after that (None: to the end).
    pub keep: Option<u64>,
}

/// The audio track's first edit, scaled to `rate`; the default (nothing cut) for a
/// file that is not an MP4 or has no edit list.
pub fn read(path: &Path, rate: u32) -> Edit {
    parse(path, rate).unwrap_or_default()
}

fn parse(path: &Path, rate: u32) -> Option<Edit> {
    let mut f = File::open(path).ok()?;
    let end = f.metadata().ok()?.len();
    parse_in(&mut f, end, rate)
}

/// The same out of an open file (`end`: where it ends, or past it).
pub(crate) fn read_in(f: &mut (impl Read + Seek), end: u64, rate: u32) -> Edit {
    parse_in(f, end, rate).unwrap_or_default()
}

/// Whether an MP4's index comes before its sound, so it plays read straight through (YouTube's
/// and the house's do). None: not an MP4.
pub(crate) fn index_first(f: &mut (impl Read + Seek)) -> Option<bool> {
    let mut at = 0u64;
    // (a handful of boxes at most come before either)
    for i in 0..64 {
        let head = bytes::<8>(f, at)?;
        match &head[4..8] {
            b"moov" => return Some(true),
            b"mdat" | b"moof" => return Some(false),
            b"ftyp" => {}
            _ if i == 0 => return None,
            _ => {}
        }
        let size = u32::from_be_bytes(head[..4].try_into().ok()?) as u64;
        at += match size {
            1 => u64::from_be_bytes(bytes::<8>(f, at + 8)?),
            s if s >= 8 => s,
            _ => return Some(false),
        };
    }
    Some(false)
}

fn parse_in<F: Read + Seek>(f: &mut F, end: u64, rate: u32) -> Option<Edit> {
    let moov = find(f, 0, end, b"moov")?;
    let mvhd = find(f, moov.0, moov.1, b"mvhd")?;
    let movie_scale = timescale(f, mvhd)?;
    let mut at = moov.0;
    while let Some(trak) = find(f, at, moov.1, b"trak") {
        at = trak.1;
        let Some(mdia) = find(f, trak.0, trak.1, b"mdia") else { continue };
        let Some(hdlr) = find(f, mdia.0, mdia.1, b"hdlr") else { continue };
        if bytes::<4>(f, hdlr.0 + 8)? != *b"soun" {
            continue;
        }
        let mdhd = find(f, mdia.0, mdia.1, b"mdhd")?;
        let media_scale = timescale(f, mdhd)?;
        let edts = find(f, trak.0, trak.1, b"edts")?;
        let elst = find(f, edts.0, edts.1, b"elst")?;
        let version = bytes::<1>(f, elst.0)?[0];
        let count = u32::from_be_bytes(bytes::<4>(f, elst.0 + 4)?);
        let mut o = elst.0 + 8;
        let mut lead_in = 0u64; // empty edits: silence before the music (rare)
        for _ in 0..count {
            let (dur, media_time) = if version == 1 {
                (u64::from_be_bytes(bytes::<8>(f, o)?), i64::from_be_bytes(bytes::<8>(f, o + 8)?))
            } else {
                (u32::from_be_bytes(bytes::<4>(f, o)?) as u64, i32::from_be_bytes(bytes::<4>(f, o + 4)?) as i64)
            };
            o += if version == 1 { 20 } else { 12 };
            if media_time < 0 {
                lead_in += dur;
                continue;
            }
            let scale = |v: u64, from: u32| (v as u128 * rate as u128 / from.max(1) as u128) as u64;
            let _ = lead_in; // an empty edit's silence is not cut or added: no house record has one
            return Some(Edit {
                skip: scale(media_time as u64, media_scale),
                keep: (dur > 0).then(|| scale(dur, movie_scale)),
            });
        }
        return None;
    }
    None
}

/// The first box of `kind` within [from, to): its contents' start and its end.
fn find(f: &mut (impl Read + Seek), from: u64, to: u64, kind: &[u8; 4]) -> Option<(u64, u64)> {
    let mut at = from;
    while at + 8 <= to {
        let head = bytes::<8>(f, at)?;
        let mut size = u32::from_be_bytes(head[..4].try_into().ok()?) as u64;
        let mut body = at + 8;
        if size == 1 {
            size = u64::from_be_bytes(bytes::<8>(f, at + 8)?);
            body = at + 16;
        } else if size == 0 {
            size = to - at;
        }
        if size < 8 {
            return None;
        }
        if &head[4..8] == kind {
            return Some((body, at.saturating_add(size).min(to)));
        }
        at = at.checked_add(size)?;
    }
    None
}

/// mvhd's or mdhd's timescale (same place in both).
fn timescale(f: &mut (impl Read + Seek), b: (u64, u64)) -> Option<u32> {
    let version = bytes::<1>(f, b.0)?[0];
    Some(u32::from_be_bytes(bytes::<4>(f, b.0 + if version == 1 { 20 } else { 12 })?))
}

trait ReadSeek: Read + Seek {}
impl<T: Read + Seek> ReadSeek for T {}

fn bytes<const N: usize>(f: &mut dyn ReadSeek, at: u64) -> Option<[u8; N]> {
    let mut b = [0u8; N];
    f.seek(SeekFrom::Start(at)).ok()?;
    f.read_exact(&mut b).ok()?;
    Some(b)
}
