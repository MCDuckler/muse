//! Services: where else this person keeps music (Spotify, Deezer, SoundCloud, Bandcamp,
//! YouTube Music), and what of it shows among the library's own: the playlists not opened
//! here yet, the artists followed, the songs a list has and the house has not.
use std::collections::HashMap;
use std::time::Duration;

use gpui::{AnyElement, Context, Entity, FontWeight, Pixels, Point, SharedString, Window, div, prelude::*, px, rgb, rgba};
use lumen_ui::controls::{button, placeholder};
use lumen_ui::input::TextInput;
use lumen_ui::menu::{self, Item};
use lumen_ui::theme::pal;
use wo_house::{Follow, Guess, LinkedService, ListSource, ListThere, PlaylistSummary, RemoteList};

use crate::library::{Load, count, dim, h1, pill};
use crate::{Page, WetOwl, lock};

#[derive(Default)]
pub struct ServicesUi {
    list: Load<Vec<LinkedService>>,
    /// The name field of each service not linked yet.
    fields: HashMap<String, Entity<TextInput>>,
    /// The service whose playlists are open, and them (those the house does not keep up).
    open: Option<(String, Load<Vec<RemoteList>>)>,
    busy: bool,
    /// Asked whether Spotify's playlists stay when it is unlinked.
    unlinking: bool,
    /// Waiting for the browser's sign-in to come through.
    waiting: bool,
    /// The playlists over there that are not playlists here yet.
    there: Load<Vec<ListThere>>,
    /// The one being opened (its id over there).
    opening: Option<String>,
    follows: Load<Vec<Follow>>,
}

/// What the playlists page shows by where they come from: the word in the prefs, the menu's.
pub const SOURCES: [(&str, &str); 6] = [
    ("from:here", "Made Here"),
    ("from:spotify", "From Spotify"),
    ("from:deezer", "From Deezer"),
    ("from:soundcloud", "From SoundCloud"),
    ("from:bandcamp", "From Bandcamp"),
    ("from:ytmusic", "From YouTube Music"),
];

/// Whether a list of `provider` (none: made here) shows when only `from` does.
pub fn from_there(from: Option<&str>, provider: Option<&str>) -> bool {
    // (YouTube's lists go by two names)
    let provider = provider.map_or("here", |p| if p == "youtube" { "ytmusic" } else { p });
    from.is_none_or(|f| f.strip_prefix("from:") == Some(provider))
}

/// How two artists' names are the same: as the house folds them, near enough for a button.
fn same_name(a: &str, b: &str) -> bool {
    let fold = |s: &str| s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let (x, y) = (fold(a), fold(b));
    if x.is_empty() || y.is_empty() { a.to_lowercase() == b.to_lowercase() } else { x == y }
}

/// Where the songs missing from a playlist show among its `shown` rows. In the list's own
/// order each stands at its place there (`pos` counts the whole list); in another order
/// after the rest. A missing song is given as `n` + its index, past the `n` rows there are.
pub fn with_missing(shown: usize, missing: &[i64], own_order: bool) -> Vec<usize> {
    let mut out: Vec<usize> = (0..shown).collect();
    for (k, &pos) in missing.iter().enumerate() {
        let at = if own_order { (pos.max(0) as usize).min(out.len()) } else { out.len() };
        out.insert(at, shown + k);
    }
    out
}

/// A guess at a missing song taken: this is the one.
#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = wetowl, no_json)]
pub struct TakeGuess {
    pub list: i64,
    pub pos: i64,
    pub video_id: String,
}

/// The search page asked for a missing song by its name.
#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = wetowl, no_json)]
pub struct LookFor(pub String);

impl WetOwl {
    fn want_services(&mut self, cx: &mut Context<Self>) {
        if self.services.list.idle() && self.ask_house(cx, |h| h.linked_services(), |this, r| this.services.list = r.map_or_else(Load::Err, Load::Ok)) {
            self.services.list = Load::Busy;
        }
    }

    /// What the services were read to hold is out of date: asked again where it shows.
    pub fn services_changed(&mut self) {
        self.services.list = Load::Idle;
        self.services.there = Load::Idle;
        self.services.follows = Load::Idle;
        lock(&self.desk).refresh_playlists();
        // (not under the pointer: a page being looked at stays as it is until opened again)
        self.lib.services_changed(&self.page);
    }

    /// The playlists over there not opened here yet; none while they are asked for, or
    /// from a house that does not know them.
    pub fn lists_there(&mut self, cx: &mut Context<Self>) -> Vec<ListThere> {
        if self.services.there.idle() && self.ask_house(cx, |h| h.lists_there(), |this, r| this.services.there = r.map_or_else(Load::Err, Load::Ok)) {
            self.services.there = Load::Busy;
        }
        self.services.there.ok().cloned().unwrap_or_default()
    }

    pub fn opening(&self, l: &ListThere) -> bool {
        self.services.opening.as_deref() == Some(&l.remote_id)
    }

    /// A playlist over there opened: it becomes one here, its songs listed at once.
    pub fn open_there(&mut self, l: ListThere, cx: &mut Context<Self>) {
        if self.services.opening.is_some() {
            return;
        }
        self.services.opening = Some(l.remote_id.clone());
        let (provider, remote_id, name) = (l.provider, l.remote_id, l.name);
        let from = self.page.clone();
        let asked = self.ask_house_cx(cx, move |h| h.open_list_there(&provider, &remote_id), move |this, r, cx| {
            this.services.opening = None;
            match r {
                Ok(id) => {
                    this.services.there = Load::Idle;
                    lock(&this.desk).refresh_playlists();
                    // (gone elsewhere meanwhile: left there)
                    if this.page == from {
                        this.set_page(Page::Playlist { id, name }, cx);
                    }
                }
                Err(e) => this.toast(format!("Not opened: {e}")),
            }
        });
        if !asked {
            self.services.opening = None;
        }
    }

    /// How this person follows an artist, once it is known.
    pub fn follow_of(&mut self, name: &str, cx: &mut Context<Self>) -> Option<Option<Follow>> {
        if self.services.follows.idle() && self.ask_house(cx, |h| h.follows(), |this, r| this.services.follows = r.map_or_else(Load::Err, Load::Ok)) {
            self.services.follows = Load::Busy;
        }
        self.services.follows.ok().map(|l| l.iter().find(|f| same_name(&f.name, name)).cloned())
    }

    /// Follow pressed on an artist's page, or taken back.
    pub fn toggle_follow(&mut self, name: String, now: Option<Follow>, cx: &mut Context<Self>) {
        let done = |this: &mut WetOwl| {
            this.services.follows = Load::Idle;
            this.lib.services_changed(&this.page);
        };
        match now {
            Some(f) if f.here => {
                let on: Vec<_> = f.on.iter().filter(|o| o.here).cloned().collect();
                let still = f.on.iter().find(|o| !o.here).map(|o| label(&o.provider));
                self.ask_house(cx, move |h| on.iter().try_for_each(|o| h.unfollow(&o.provider, &o.remote_id)), move |this, r| {
                    match (r, still) {
                        (Ok(()), Some(s)) => this.toast(format!("Not followed here any more; still followed on {s}")),
                        (Ok(()), None) => {}
                        (Err(e), _) => this.toast(format!("Still followed: {e}")),
                    }
                    done(this);
                });
            }
            _ => {
                self.ask_house(cx, move |h| h.follow(&name), move |this, r| {
                    if let Err(e) = r {
                        this.toast(format!("Not followed: {e}"));
                    }
                    done(this);
                });
            }
        }
    }

    /// "Find It…" on a missing song: what it could be, to pick from.
    pub fn find_missing(&mut self, list: i64, m: &wo_house::Missing, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let (pos, words) = (m.pos, format!("{} {}", m.artist(), m.title.clone().unwrap_or_default()).trim().to_owned());
        let Some(house) = lock(&self.desk).house_client() else { return };
        let task = cx.background_executor().spawn(async move { house.guesses(list, pos).map_err(|e| e.to_string()) });
        self.toast("Looking for it…".to_string());
        cx.spawn_in(window, async move |this, cx| {
            let r = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let guesses = match r {
                    Ok(g) => g,
                    Err(e) => return this.toast(format!("Could not look: {e}")),
                };
                let mut items: Vec<Item> = guesses.into_iter().map(|g| Item::new(guess_words(&g), TakeGuess { list, pos, video_id: g.video_id })).collect();
                if items.is_empty() {
                    this.toast("Nothing like it was found".to_string());
                } else {
                    items.push(Item::Separator);
                }
                items.push(Item::new("Search for It", LookFor(words)));
                menu::open(window, at, items, cx);
            });
        })
        .detach();
    }

    pub fn on_take_guess(&mut self, a: &TakeGuess, _: &mut Window, cx: &mut Context<Self>) {
        let a = a.clone();
        let list = a.list;
        self.ask_house(cx, move |h| h.resolve_missing(a.list, a.pos, &a.video_id), move |this, r| match r {
            Ok(()) => {
                if matches!(this.page, Page::Playlist { id, .. } if id == list) {
                    this.reopen_list();
                }
                lock(&this.desk).refresh_playlists();
            }
            Err(e) => this.toast(format!("Not put there: {e}")),
        });
    }

    pub fn on_look_for(&mut self, a: &LookFor, _: &mut Window, cx: &mut Context<Self>) {
        self.set_page(Page::Search(a.0.clone()), cx);
    }

    /// Spotify's sign-in opened in the browser, and waited for.
    fn link_spotify(&mut self, cx: &mut Context<Self>) {
        self.ask_house_cx(cx, |h| h.spotify_authorize(), |this, r, cx| match r {
            Ok(url) => {
                cx.open_url(&url);
                this.toast("Finish in the browser: this page follows".to_string());
                this.wait_for_spotify(cx);
            }
            Err(e) => this.toast(format!("No link: {e}")),
        });
    }

    /// The services asked again every few seconds until Spotify is linked (five minutes at
    /// most, and only while their page is open).
    fn wait_for_spotify(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.services.waiting, true) {
            return;
        }
        cx.spawn(async move |this, cx| {
            for _ in 0..60 {
                cx.background_executor().timer(Duration::from_secs(5)).await;
                let on = this.update(cx, |this, cx| {
                    let done = this.services.list.ok().is_some_and(|l| l.iter().any(|s| s.provider == "spotify" && s.linked && !s.needs_relink));
                    if done || this.page != Page::Services {
                        return false;
                    }
                    this.ask_house(cx, |h| h.linked_services(), |this, r| {
                        if let Ok(l) = r {
                            this.services.list = Load::Ok(l);
                        }
                    })
                });
                if !matches!(on, Ok(true)) {
                    break;
                }
            }
            let _ = this.update(cx, |this, cx| {
                this.services.waiting = false;
                cx.notify();
            });
        })
        .detach();
    }

    fn unlink(&mut self, provider: String, keep: bool, cx: &mut Context<Self>) {
        self.services.unlinking = false;
        self.ask_house(cx, move |h| if provider == "spotify" { h.unlink_spotify(keep) } else { h.unlink_service(&provider) }, |this, r| match r {
            Ok(()) => this.services_changed(),
            Err(e) => this.toast(format!("Not unlinked: {e}")),
        });
    }

    fn open_lists(&mut self, provider: String, cx: &mut Context<Self>) {
        if self.services.open.as_ref().is_some_and(|(p, _)| *p == provider) {
            self.services.open = None;
            return;
        }
        self.services.open = Some((provider.clone(), Load::Busy));
        let p2 = provider.clone();
        self.ask_house(cx, move |h| h.remote_lists(&p2), move |this, r| {
            if this.services.open.as_ref().is_some_and(|(p, _)| *p == provider) {
                this.services.open = Some((provider, r.map_or_else(Load::Err, Load::Ok)));
            }
        });
    }

    fn take_list(&mut self, provider: String, remote_id: String, name: String, cx: &mut Context<Self>) {
        self.ask_house(cx, move |h| h.mirror_list(&provider, &remote_id, &name), move |this, r| match r {
            Ok(()) => this.toast("The house is reading it: it shows under Playlists when done"),
            Err(e) => this.toast(format!("Not added: {e}")),
        });
    }
}

fn label(provider: &str) -> String {
    SOURCES.iter().find(|s| from_there(Some(s.0), Some(provider))).map_or_else(|| provider.to_owned(), |s| s.1.trim_start_matches("From ").to_owned())
}

/// "Title — Artist · Album · 3:24"
fn guess_words(g: &Guess) -> String {
    let mut s = format!("{} — {}", g.title, g.artists.join(", "));
    if let Some(a) = g.album.as_deref().filter(|a| !a.is_empty()) {
        s += &format!(" · {a}");
    }
    if let Some(ms) = g.duration_ms {
        s += &format!(" · {}:{:02}", ms / 60_000, ms / 1000 % 60);
    }
    s
}

/// A word on where a playlist comes from, for under its name; none for one made here.
pub fn source_word(p: &PlaylistSummary) -> Option<String> {
    p.source.as_ref().map(|s| s.label.clone())
}

/// What a playlist's page says of the service it comes from.
pub fn source_line(s: &ListSource, missing: usize) -> String {
    let mut out = s.label.clone();
    if let Some(o) = s.owner.as_deref().filter(|o| !o.is_empty() && !s.liked) {
        out += &format!(" · by {o}");
    }
    match (&s.trouble, &s.synced_at) {
        (Some(why), _) => out += &format!(" · {why}"),
        (None, Some(at)) => out += &format!(" · read {}", crate::people::ago(at)),
        _ => {}
    }
    if missing > 0 {
        out += &format!(" · {missing} not here");
    }
    out
}

/// "in 9 days", from an ISO 8601 moment to come; none when it is past or not understood.
fn days_to(iso: &str) -> Option<i64> {
    let t = crate::played::unix(iso)?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64;
    (t > now).then_some((t - now) / 86400)
}

/// How a linked service goes, in one line, and whether it wants something done.
fn state_of(s: &LinkedService) -> (String, bool) {
    // (one about to end works until then)
    let ends = s.ends_at.as_deref().and_then(days_to).filter(|d| *d < 14);
    if s.needs_relink && ends.is_none() {
        return ("Its sign-in ended, or does not allow all it should: link it again".into(), true);
    }
    if let Some(e) = &s.error {
        return (e.clone(), true);
    }
    let mut out = match &s.checked_at {
        Some(t) => format!("Checked {}", crate::people::ago(t)),
        None if s.keeps_up => "Not checked yet".into(),
        None => "Read when you add or update a playlist".into(),
    };
    if s.lists_here > 0 {
        out += &format!(" · {} here", count(s.lists_here, "playlist"));
    }
    if s.troubled > 0 {
        out += &format!(" · {} could not be read", s.troubled);
    }
    if let Some(d) = ends {
        return (format!("{out} · sign-in ends in {}", count(d.max(1), "day")), true);
    }
    (out, false)
}

pub fn view(this: &mut WetOwl, window: &mut Window, cx: &mut Context<WetOwl>) -> AnyElement {
    let _ = window;
    this.want_services(cx);
    let list = match this.services.list.clone() {
        Load::Ok(l) => l,
        Load::Err(e) => return placeholder(format!("The services could not be read: {e}")),
        _ => return placeholder("Loading…"),
    };
    let mut col = div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .p(px(26.))
        .max_w(px(860.))
        .child(h1("Services"))
        .child(dim("Where else you keep music. What is there shows in your library beside what is here. Nothing is changed over there.", 13.).mb(px(8.)));
    let open = this.services.open.clone();
    for s in list {
        let provider = s.provider.clone();
        let spotify = provider == "spotify";
        let sign_in = s.sign_in.clone().unwrap_or_default();
        let (line, wants) = if s.linked { state_of(&s) } else { (s.hint.clone().unwrap_or_default(), false) };
        let title = match s.name.as_deref().filter(|n| s.linked && !n.is_empty()) {
            Some(n) => format!("{} · {n}", s.label),
            None => s.label.clone(),
        };
        let mut head = div().flex().items_center().gap(px(8.)).child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(title))
                .child(dim(line, 12.).when(wants, |d| d.text_color(rgb(pal().accent)))),
        );
        if s.linked {
            if spotify {
                if wants && this.services.waiting {
                    head = head.child(dim("Waiting for the browser…", 12.));
                } else if s.needs_relink || s.ends_at.as_deref().and_then(days_to).is_some_and(|d| d < 14) {
                    head = head.child(button("svc-relink", None, "Link Again").on_click(cx.listener(|this, _, _, cx| this.link_spotify(cx))));
                }
                head = head.child(button("svc-check", None, "Check Now").on_click(cx.listener(|this, _, _, cx| {
                    this.ask_house(cx, |h| h.check_services(), |this, r| match r {
                        Ok(()) => this.toast("Looking at what changed there".to_string()),
                        Err(e) => this.toast(format!("Not checked: {e}")),
                    });
                })));
            } else {
                let p1 = provider.clone();
                let showing = open.as_ref().is_some_and(|(p, _)| *p == provider);
                head = head.child(button(SharedString::from(format!("svc-lists-{provider}")), None, if showing { "Hide Playlists" } else { "Playlists…" }).on_click(cx.listener(move |this, _, _, cx| {
                    this.open_lists(p1.clone(), cx);
                    cx.notify();
                })));
            }
            let (p2, asks) = (provider.clone(), spotify && s.lists_here > 0);
            head = head.child(button(SharedString::from(format!("svc-unlink-{provider}")), None, "Unlink").on_click(cx.listener(move |this, _, _, cx| {
                if asks {
                    this.services.unlinking = !this.services.unlinking;
                } else {
                    this.unlink(p2.clone(), false, cx);
                }
                cx.notify();
            })));
        } else if !s.configured {
            head = head.child(dim("The house has no app set up for it", 12.));
        } else if spotify {
            head = head.child(if this.services.waiting {
                dim("Waiting for the browser…", 12.).into_any_element()
            } else {
                button("svc-link-spotify", None, "Link").on_click(cx.listener(|this, _, _, cx| this.link_spotify(cx))).into_any_element()
            });
        } else if sign_in == "name" {
            let field = this.services.fields.entry(provider.clone()).or_insert_with(|| cx.new(|cx| TextInput::new("", "Profile name or link", cx))).clone();
            let (p3, f3) = (provider.clone(), field.clone());
            let busy = this.services.busy;
            head = head
                .child(div().w(px(220.)).h(px(30.)).px(px(10.)).rounded(px(8.)).bg(rgb(pal().field_bg)).flex().items_center().child(field))
                .child(button(SharedString::from(format!("svc-link-{provider}")), None, if busy { "Linking…" } else { "Link" }).on_click(cx.listener(move |this, _, _, cx| {
                    let handle = f3.read(cx).text().trim().to_string();
                    if handle.is_empty() || this.services.busy {
                        return;
                    }
                    let p = p3.clone();
                    this.services.busy = this.ask_house(cx, move |h| h.link_service(&p, &handle), |this, r| {
                        this.services.busy = false;
                        match r {
                            Ok(()) => this.services_changed(),
                            Err(e) => this.toast(format!("Not linked: {e}")),
                        }
                    });
                    cx.notify();
                })));
        } else {
            head = head.child(dim("Needs a sign-in: link it from the phone app", 12.));
        }
        let mut card = div().flex().flex_col().gap(px(10.)).p(px(14.)).rounded(px(12.)).bg(rgba(pal().hover)).child(head);
        if spotify && s.linked && this.services.unlinking {
            card = card.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .pt(px(10.))
                    .border_t_1()
                    .border_color(rgba(pal().separator))
                    .child(dim(format!("{} from Spotify: kept, they stay as they are now and are yours to edit. Spotify itself is not changed.", count(s.lists_here, "playlist")), 12.).flex_1().min_w_0())
                    .child(button("svc-unlink-keep", None, "Unlink, Keep Them").on_click(cx.listener(|this, _, _, cx| this.unlink("spotify".into(), true, cx))))
                    .child(button("svc-unlink-drop", None, "Unlink, Remove Them").on_click(cx.listener(|this, _, _, cx| this.unlink("spotify".into(), false, cx)))),
            );
        }
        if let Some((_, lists)) = open.as_ref().filter(|(p, _)| *p == provider) {
            card = card.child(match lists {
                Load::Ok(ls) if ls.is_empty() => dim("No playlists there.", 12.).into_any_element(),
                Load::Ok(ls) => remote_rows(&provider, ls, cx),
                Load::Err(e) => dim(format!("Could not read them: {e}"), 12.).into_any_element(),
                _ => dim("Asking…", 12.).into_any_element(),
            });
        }
        col = col.child(card);
    }
    div().id("services-page").size_full().overflow_y_scroll().track_scroll(&this.nav.scroll).pt(px(crate::TOP)).child(col).into_any_element()
}

fn remote_rows(provider: &str, lists: &[RemoteList], cx: &mut Context<WetOwl>) -> AnyElement {
    let mut col = div().flex().flex_col().border_t_1().border_color(rgba(pal().separator)).pt(px(6.));
    for (i, l) in lists.iter().enumerate() {
        let size = l.count.map(|n| count(n, "song")).unwrap_or_default();
        let status = match &l.mirror {
            Some(m) if m.unmatched > 0 => format!("{} here, {} not found", m.items, m.unmatched),
            Some(m) => format!("{} here", m.items),
            None => String::new(),
        };
        let (p, rid, name) = (provider.to_owned(), l.remote_id.clone(), l.name.clone());
        let here = l.mirror.as_ref().map(|m| (m.playlist_id, l.name.clone()));
        col = col.child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .py(px(5.))
                .child(div().flex_1().min_w_0().flex().flex_col().child(div().truncate().text_size(px(13.)).child(l.name.clone())).child(dim([size, l.owner.clone().unwrap_or_default()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · "), 11.)))
                .when(!status.is_empty(), |d| d.child(dim(status.clone(), 11.)))
                .when_some(here, |d, (pid, nm)| {
                    d.child(pill(SharedString::from(format!("svc-open-{i}"))).px(px(10.)).child(div().text_size(px(12.)).child("Open")).on_click(cx.listener(move |this, _, _, cx| this.set_page(Page::Playlist { id: pid, name: nm.clone() }, cx))))
                })
                .child(pill(SharedString::from(format!("svc-take-{i}"))).px(px(10.)).child(div().text_size(px(12.)).child(if l.mirror.is_some() { "Update" } else { "Add" })).on_click(cx.listener(move |this, _, _, cx| this.take_list(p.clone(), rid.clone(), name.clone(), cx)))),
        );
    }
    col.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_songs_stand_where_they_do_over_there() {
        // over there: a, X, b, Y, c — a b c are rows 0 1 2, X and Y are 3 and 4
        assert_eq!(with_missing(3, &[1, 3], true), [0, 3, 1, 4, 2]);
        assert_eq!(with_missing(3, &[1, 3], false), [0, 1, 2, 3, 4]);
        // two side by side, one first, one past the end
        assert_eq!(with_missing(2, &[0, 1, 9], true), [2, 3, 0, 1, 4]);
        assert_eq!(with_missing(0, &[0, 1], true), [0, 1]);
        assert_eq!(with_missing(2, &[], true), [0, 1]);
    }

    #[test]
    fn a_source_filter_leaves_its_own() {
        assert!(from_there(None, None) && from_there(None, Some("spotify")));
        assert!(from_there(Some("from:here"), None) && !from_there(Some("from:here"), Some("spotify")));
        assert!(from_there(Some("from:spotify"), Some("spotify")) && !from_there(Some("from:spotify"), Some("deezer")));
    }

    #[test]
    fn one_artist_however_typed() {
        assert!(same_name("BICEP", "Bicep") && same_name("S.P.Y", "S.PY"));
        assert!(!same_name("Moderat", "Modeselektor"));
        assert!(!same_name("!!!", "???") && same_name("!!!", "!!!"));
    }

    #[test]
    fn what_a_service_says_of_itself() {
        let s = |v: serde_json::Value| serde_json::from_value::<LinkedService>(v).unwrap();
        assert!(state_of(&s(serde_json::json!({ "provider": "spotify", "linked": true, "needs_relink": true }))).1);
        assert_eq!(state_of(&s(serde_json::json!({ "provider": "spotify", "linked": true, "error": "Spotify is busy" }))), ("Spotify is busy".into(), true));
        let (line, wants) = state_of(&s(serde_json::json!({ "provider": "spotify", "linked": true, "keeps_up": true, "lists_here": 3, "troubled": 1 })));
        assert_eq!((line.as_str(), wants), ("Not checked yet · 3 playlists here · 1 could not be read", false));
    }
}
