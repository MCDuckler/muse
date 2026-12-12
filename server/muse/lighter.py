"""Lighter copies of what a phone downloads: songs for mobile data, covers for a screen.

Both are made from the canonical file the first time somebody asks, kept beside it
under the same hash, and never made again. Neither replaces anything: the full song and
the original picture are still what everything else reads.
"""
from __future__ import annotations

import logging
import pathlib
import subprocess
import threading

from . import audiofile

log = logging.getLogger(__name__)

# ---------------------------------------------------------------- songs on mobile data

# What a data-saver copy is kept at. AAC-LC, because every player WetOwl runs on plays
# it (AVPlayer has no Opus) and it seeks like the canonical file does. At 96 kbps a song
# is three quarters of a 128 kbps one and well under half of a 160 kbps one; most people
# cannot tell on a phone's speaker or in the street.
SAVER_KBPS = 96

# A song already this small or smaller is served as it is: converting it again would
# make it worse and barely lighter.
SAVER_ABOVE_KBPS = 112

# A mix this long is served as it is. Its copy would take long enough to make that the
# player waiting on the first byte would give up.
SAVER_UP_TO_MS = 20 * 60 * 1000

_making: dict[str, threading.Lock] = {}
_making_guard = threading.Lock()

# Copies that could not be made, by hash, so that one bad file is not converted again
# on every request — and so that a URL keeps answering with the same bytes it began
# with (the full song) rather than switching to a copy halfway through somebody's play.
_failed: set[str] = set()


def saver_dir(data_dir: pathlib.Path) -> pathlib.Path:
    return data_dir / "saver"


def saver_wanted(track: dict) -> bool:
    """Whether this song has a lighter copy at all. Decided only by the song itself, so
    the same URL always answers with the same file."""
    if (track.get("duration_ms") or 0) > SAVER_UP_TO_MS:
        return False
    codec = (track.get("codec") or "").lower()
    if codec == "alac":
        return True                 # lossless: by far the biggest thing anyone streams
    bitrate = track.get("bitrate") or 0
    return bitrate > SAVER_ABOVE_KBPS * 1000


def saver_path(data_dir: pathlib.Path, track: dict) -> pathlib.Path | None:
    """The lighter copy of [track], made now if it is not there yet. None where the song
    is served as it is: already small, too long, or a copy that could not be made."""
    sha = track.get("sha256")
    src = pathlib.Path(track["path"]) if track.get("path") else None
    if not sha or src is None or not saver_wanted(track) or sha in _failed:
        return None
    out = saver_dir(data_dir) / f"{sha}_{SAVER_KBPS}k.m4a"
    if out.exists():
        return out
    with _making_guard:
        lock = _making.setdefault(sha, threading.Lock())
    # One conversion per song, however many requests arrive for it at once: the player
    # opens the stream, and the look-ahead asks for the first byte of the same song.
    with lock:
        if out.exists():
            return out
        if sha in _failed:
            return None
        out.parent.mkdir(parents=True, exist_ok=True)
        tmp = out.with_suffix(".part.m4a")
        try:
            subprocess.run(
                [audiofile.FFMPEG, "-v", "error", "-y", "-i", str(src), "-vn",
                 "-c:a", "aac", "-b:a", f"{SAVER_KBPS}k", "-movflags", "+faststart",
                 str(tmp)],
                check=True, timeout=120)
            tmp.replace(out)
        except (subprocess.SubprocessError, OSError) as e:
            log.warning("no data-saver copy of %s: %s", sha, e)
            _failed.add(sha)
            tmp.unlink(missing_ok=True)
            return None
        finally:
            with _making_guard:
                _making.pop(sha, None)
    return out


# ---------------------------------------------------------------- covers on a screen

# The longest side of the cover the player, the lock screen and the car draw. A phone's
# full-width picture is about this many pixels; an archive's scan can be three thousand
# and a couple of megabytes.
COVER_LG_PX = 1000


def cover_lg(path: pathlib.Path, sha: str) -> pathlib.Path:
    """The cover at no more than [COVER_LG_PX] on a side: the original where it is that
    small already, otherwise a copy made once and kept beside it."""
    out = path.with_name(f"{sha}_lg{COVER_LG_PX}.jpg")
    if out.exists():
        return out
    try:
        from PIL import Image

        with Image.open(path) as img:
            if max(img.size) <= COVER_LG_PX:
                return path
            img = img.convert("RGB")
            img.thumbnail((COVER_LG_PX, COVER_LG_PX), Image.LANCZOS)
            tmp = out.with_suffix(".part.jpg")
            img.save(tmp, format="JPEG", quality=86, optimize=True)
            tmp.replace(out)
        return out
    except Exception as e:  # a picture that cannot be read is still served as it was
        log.warning("no smaller copy of cover %s: %s", sha, e)
        return path
