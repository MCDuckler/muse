//! History: every play, newest first, in days (Today, Yesterday, the weekday, the date),
//! each with its time and whether it was heard to the end; above them how much of what
//! over a week, a month, a year or ever (the house's /library/stats), and the way to
//! forget it all (asked twice).
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use gpui::{AnyElement, Context, FontWeight, MouseButton, MouseDownEvent, SharedString, Window, div, prelude::*, px, rgb, rgba};
use lumen_ui::controls::{placeholder, symbol};
use lumen_ui::theme::pal;
use wo_deskcore::Record;
use wo_house::{Played, Stats};

use crate::library::{Load, big_button, count, dim, h1};
use crate::music::{cover, mmss};
use crate::{WetOwl, lock};

#[derive(Default)]
pub struct PlayedUi {
    plays: Load<Vec<Played>>,
    stats: Load<Stats>,
    stats_for: &'static str,
    /// Week, month, year or all.
    since: usize,
    /// Clear History asked once, when.
    armed: Option<Instant>,
}

const SINCE: [(&str, &str); 4] = [("week", "Week"), ("month", "Month"), ("year", "Year"), ("all", "All Time")];

/// This computer's offset from UTC in seconds (asked of `date` once; none where there is no
/// `date`).
fn offset() -> i64 {
    static O: OnceLock<i64> = OnceLock::new();
    *O.get_or_init(|| {
        let out = std::process::Command::new("date").arg("+%z").output().ok();
        let s = out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned()).unwrap_or_default();
        parse_offset(&s).unwrap_or(0)
    })
}

/// "+0100", "+01:00", "-0530" or "Z" in seconds.
fn parse_offset(s: &str) -> Option<i64> {
    if s == "Z" {
        return Some(0);
    }
    let sign = match s.chars().next()? {
        '+' => 1,
        '-' => -1,
        _ => return None,
    };
    let digits: String = s[1..].chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() < 4 {
        return None;
    }
    let h: i64 = digits[..2].parse().ok()?;
    let m: i64 = digits[2..4].parse().ok()?;
    Some(sign * (h * 3600 + m * 60))
}

/// Days since 1970-01-01 of a civil date (Howard Hinnant's days-from-civil).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The civil date of a day number.
fn civil(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + (m <= 2) as i64, m, d)
}

/// An ISO 8601 time as Unix seconds ("2026-12-12T21:59:54.37+00:00", "…Z", none = UTC).
pub fn unix(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() < 19 {
        return None;
    }
    let n = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let days = days_from_civil(n(0..4)?, n(5..7)?, n(8..10)?);
    let secs = days * 86_400 + n(11..13)? * 3600 + n(14..16)? * 60 + n(17..19)?;
    let tail = &s[19..];
    let zone = tail.find(['+', '-', 'Z']).map(|i| &tail[i..]).and_then(parse_offset).unwrap_or(0);
    Some(secs - zone)
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// The local day number of Unix seconds.
fn local_day(t: i64) -> i64 {
    (t + offset()).div_euclid(86_400)
}

/// A day as a person says it: Today, Yesterday, a weekday this week, else the date.
fn day_label(day: i64) -> String {
    let today = local_day(now());
    match today - day {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        2..=6 => ["Thursday", "Friday", "Saturday", "Sunday", "Monday", "Tuesday", "Wednesday"][day.rem_euclid(7) as usize].into(),
        _ => {
            let (y, m, d) = civil(day);
            let month = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"][(m - 1) as usize];
            if y == civil(today).0 { format!("{d} {month}") } else { format!("{d} {month} {y}") }
        }
    }
}

/// The local clock time of Unix seconds, "21:59".
fn clock(t: i64) -> String {
    let s = (t + offset()).rem_euclid(86_400);
    format!("{:02}:{:02}", s / 3600, s / 60 % 60)
}

impl WetOwl {
    fn want_played(&mut self, cx: &mut Context<Self>) {
        if self.played.plays.idle() && self.ask_house(cx, |h| h.plays(500), |this, r| this.played.plays = r.map_or_else(Load::Err, Load::Ok)) {
            self.played.plays = Load::Busy;
        }
        let since = SINCE[self.played.since].0;
        if self.played.stats_for != since {
            self.played.stats_for = since;
            self.played.stats = Load::Busy;
            self.ask_house(cx, move |h| h.stats(since, 5), move |this, r| {
                if this.played.stats_for == since {
                    this.played.stats = r.map_or_else(Load::Err, Load::Ok);
                }
            });
        }
    }

    /// History read again (after a play, or Clear History).
    pub fn played_stale(&mut self) {
        self.played.plays = Load::Idle;
        self.played.stats_for = "";
    }
}

/// The stats card: the stretch, the totals, the top songs and artists.
fn stats_card(this: &mut WetOwl, window: &mut Window, cx: &mut Context<WetOwl>) -> AnyElement {
    let me = cx.entity();
    let pick = lumen_ui::controls::segmented_text("hist-since", &SINCE.map(|s| s.1), 76., this.played.since, move |i, _, cx| {
        me.update(cx, |this, cx| {
            this.played.since = i;
            cx.notify();
        })
    }, window);
    let body: AnyElement = match this.played.stats.clone() {
        Load::Ok(s) if s.totals.tracks == 0 => dim("Nothing played in this stretch yet.", 13.).into_any_element(),
        Load::Ok(s) => {
            let hours = s.totals.minutes as f64 / 60.;
            let big = |n: String, what: &str| div().flex().flex_col().child(div().text_size(px(24.)).font_weight(FontWeight::BOLD).child(n)).child(dim(what.to_owned(), 12.));
            let totals = div()
                .flex()
                .gap(px(32.))
                .child(big(s.totals.plays.to_string(), "plays heard through"))
                .child(big(if hours >= 2. { format!("{hours:.0} h") } else { format!("{} min", s.totals.minutes) }, "listened"))
                .child(big(s.totals.tracks.to_string(), "different songs"));
            let mut songs = div().flex_1().min_w_0().flex().flex_col().gap(px(3.)).child(dim("TOP SONGS", 11.).font_weight(FontWeight::BOLD));
            for (k, t) in s.songs.iter().take(5).enumerate() {
                let moved = match t.last_rank {
                    Some(l) if l > t.rank => format!(" ↑{}", l - t.rank),
                    Some(l) if l < t.rank => format!(" ↓{}", t.rank - l),
                    None => " new".into(),
                    _ => String::new(),
                };
                songs = songs.child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .text_size(px(13.))
                        .child(div().w(px(16.)).text_color(rgb(pal().text_dim)).child(format!("{}", k + 1)))
                        .child(div().flex_1().min_w_0().truncate().child(format!("{} — {}", t.title, t.artists.join(", "))))
                        .child(dim(format!("{}{moved}", count(t.plays, "play")), 12.)),
                );
            }
            let mut artists = div().w(px(240.)).flex_none().flex().flex_col().gap(px(3.)).child(dim("TOP ARTISTS", 11.).font_weight(FontWeight::BOLD));
            for (k, a) in s.artists.iter().take(5).enumerate() {
                let page = crate::Page::Artist { name: a.name.clone() };
                artists = artists.child(
                    div()
                        .id(("top-artist", k))
                        .flex()
                        .gap(px(8.))
                        .text_size(px(13.))
                        .cursor_pointer()
                        .hover(|d| d.text_color(rgb(pal().accent)))
                        .child(div().w(px(16.)).text_color(rgb(pal().text_dim)).child(format!("{}", k + 1)))
                        .child(div().flex_1().min_w_0().truncate().child(a.name.clone()))
                        .child(dim(count(a.plays, "play"), 12.))
                        .on_click(cx.listener(move |this, _, _, cx| this.set_page(page.clone(), cx))),
                );
            }
            div().flex().flex_col().gap(px(16.)).child(totals).child(div().flex().gap(px(28.)).child(songs).child(artists)).into_any_element()
        }
        Load::Err(e) => dim(format!("No numbers: {e}"), 13.).into_any_element(),
        _ => dim("Counting…", 13.).into_any_element(),
    };
    div()
        .mx(px(28.))
        .mb(px(18.))
        .p(px(18.))
        .rounded(px(14.))
        .bg(rgba(pal().hover))
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(div().flex().items_center().child(div().flex_1().text_size(px(15.)).font_weight(FontWeight::BOLD).child("Your Listening")).child(pick))
        .child(body)
        .into_any_element()
}

pub fn view(this: &mut WetOwl, window: &mut Window, cx: &mut Context<WetOwl>) -> AnyElement {
    this.want_played(cx);
    this.want_favs(cx);
    let plays = match this.played.plays.clone() {
        Load::Ok(p) => p,
        Load::Err(e) => return placeholder(e),
        _ => return placeholder("Loading…"),
    };
    // the songs once each, newest play first: what Play plays
    let mut seen = std::collections::HashSet::new();
    let distinct: Vec<Record> = plays.iter().filter(|p| seen.insert(p.track.id)).map(|p| Record::from_house(&p.track)).collect();
    let armed = this.played.armed.is_some_and(|t| t.elapsed() < Duration::from_secs(4));
    if this.played.armed.is_some() && !armed {
        this.played.armed = None;
    }
    if armed {
        window.request_animation_frame();
    }
    let (d1, d2) = (distinct.clone(), distinct.clone());
    let head = div()
        .flex()
        .items_end()
        .gap(px(14.))
        .px(px(28.))
        .pt(px(10.))
        .pb(px(16.))
        .child(div().flex_1().flex().flex_col().gap(px(4.)).child(h1("History").text_size(px(28.))).child(dim(format!("{} · {}", count(plays.len() as i64, "play"), count(distinct.len() as i64, "song")), 13.)))
        .child(big_button("hist-play", "media-playback-start", "Play", true).on_click(cx.listener(move |this, _, _, cx| this.play_records("History".into(), d1.clone(), 0, false, cx))))
        .child(big_button("hist-shuffle", "media-playlist-shuffle", "Shuffle", false).on_click(cx.listener(move |this, _, _, cx| this.play_records("History".into(), d2.clone(), 0, true, cx))))
        .child(
            div()
                .id("hist-clear")
                .flex()
                .items_center()
                .h(px(30.))
                .px(px(14.))
                .rounded_full()
                .cursor_pointer()
                .text_size(px(13.))
                .when(armed, |d| d.bg(rgb(0xd93a3a)).text_color(rgb(0xffffff)))
                .when(!armed, |d| d.bg(rgba(pal().hover)).hover(|d| d.bg(rgba(pal().pressed))))
                .child(if armed { "Forget every play? Click again" } else { "Clear History" })
                .on_click(cx.listener(move |this, _, _, cx| {
                    if !armed {
                        this.played.armed = Some(Instant::now());
                    } else {
                        this.played.armed = None;
                        this.ask_house(cx, |h| h.clear_history(), |this, r| match r {
                            Ok(()) => {
                                this.toast("History cleared");
                                this.played_stale();
                                this.lib.recent = Load::Idle;
                            }
                            Err(e) => this.toast(format!("History kept: {e}")),
                        });
                    }
                    cx.notify();
                })),
        );
    let mut col = div().flex().flex_col().pb(px(40.)).child(head).child(stats_card(this, window, cx));
    if plays.is_empty() {
        return crate::library::empty_state(
            "document-open-recent",
            "Nothing played yet",
            "What you play shows up here, day by day, with how much and what most.",
            Some(crate::library::big_button("empty-listen", "audio-x-generic", "Listen Now", true).on_click(cx.listener(|this, _, _, cx| this.set_page(crate::Page::ListenNow, cx)))),
        );
    }
    let playing = lock(&this.desk).player().map(|p| p.record.id);
    let mut last_day = None;
    let mut list = div().px(px(16.)).flex().flex_col();
    for (i, p) in plays.iter().enumerate() {
        let t = unix(&p.at).unwrap_or(0);
        let day = local_day(t);
        if last_day != Some(day) {
            list = list.child(div().px(px(12.)).pt(px(if last_day.is_none() { 0. } else { 18. })).pb(px(6.)).text_size(px(15.)).font_weight(FontWeight::BOLD).child(day_label(day)));
            last_day = Some(day);
        }
        let r = Record::from_house(&p.track);
        let thumb = this.covers.get(&mut lock(&this.desk), &r);
        let now = playing == Some(r.id);
        let (r2, all) = (r.clone(), distinct.clone());
        let at = all.iter().position(|x| x.id == r.id).unwrap_or(0);
        list = list.child(
            div()
                .id(("played", i))
                .flex()
                .items_center()
                .gap(px(12.))
                .h(px(44.))
                .px(px(12.))
                .rounded(px(8.))
                .hover(|d| d.bg(rgba(pal().hover)))
                .child(div().w(px(40.)).text_size(px(12.)).text_color(rgb(pal().text_dim)).child(clock(t)))
                .child(cover(thumb, &r, 32., 4.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(div().truncate().text_size(px(13.)).when(now, |d| d.text_color(rgb(pal().accent))).child(r.title.clone()))
                        .child(div().truncate().text_size(px(12.)).text_color(rgb(pal().text_dim)).child(r.artist.clone())),
                )
                .child(div().w(px(200.)).truncate().text_size(px(12.)).text_color(rgb(pal().text_dim)).child(r.tags.album.clone()))
                .child(div().w(px(70.)).flex().justify_end().child(if p.completed { symbol("object-select", 12., pal().text_dim) } else { dim("skipped", 11.).into_any_element() }))
                .child(div().w(px(44.)).flex().justify_end().text_size(px(12.)).text_color(rgb(pal().text_dim)).child(if r.seconds > 0 { mmss(r.seconds as f64) } else { String::new() }))
                .on_click(cx.listener(move |this, e: &gpui::ClickEvent, _, cx| {
                    if e.click_count() >= 2 {
                        this.play_records("History".into(), all.clone(), at, false, cx);
                    }
                }))
                .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &MouseDownEvent, window, cx| this.record_menu(r2.clone(), None, e.position, window, cx))),
        );
    }
    let _ = SharedString::default();
    div().id("history").size_full().overflow_y_scroll().pt(px(crate::TOP)).child(col.child(list)).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times() {
        assert_eq!(unix("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(unix("1970-01-02T01:00:00+01:00"), Some(86_400));
        assert_eq!(unix("2026-12-12T21:59:54.375522+00:00"), Some(1797112794));
        assert_eq!(civil(days_from_civil(2026, 12, 12)), (2026, 12, 12));
        // 1970-01-01 was a Thursday
        assert_eq!(["Thursday", "Friday", "Saturday", "Sunday", "Monday", "Tuesday", "Wednesday"][days_from_civil(2026, 12, 12).rem_euclid(7) as usize], "Saturday");
    }
}
