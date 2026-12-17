//! The lists the house makes for this person (the daily mixes, this week's finds, the
//! release radar, what is trending, its picks of the moment): each one thing with a sleeve
//! of its own, opened as a page, played, shuffled or kept as a playlist whole.
use std::rc::Rc;

use gpui::{AnyElement, Context, Div, FontWeight, Hsla, Window, div, linear_color_stop, linear_gradient, prelude::*, px, rgb};
use lumen_ui::controls::placeholder;
use wo_deskcore::listens::Source;
use wo_deskcore::{Record, Snapshot};
use wo_house::{MadeList, PickSection};

use crate::library::{Load, big_button, count, dim, h1, track_rows_why};
use crate::{Page, WetOwl, lock};

/// One made list.
#[derive(Clone, Debug)]
pub struct Made {
    pub slug: String,
    pub name: String,
    pub blurb: String,
    pub recs: Vec<Record>,
    /// Why each is on it (as long as `recs`; empty words where nothing was said).
    pub whys: Vec<String>,
}

/// The house's picks of the moment have no slug there: theirs here.
const HOME: &str = "home:";

impl Made {
    pub fn of_list(l: &MadeList) -> Made {
        Made {
            slug: l.slug.clone(),
            name: title_case(&l.name),
            blurb: l.blurb.clone(),
            recs: l.tracks.iter().map(Record::from_house).collect(),
            whys: l.tracks.iter().map(|t| l.why(t.id).unwrap_or_default().to_owned()).collect(),
        }
    }

    pub fn of_section(s: &PickSection) -> Made {
        let with: Vec<_> = s.items.iter().filter_map(|p| p.track.as_ref().map(|t| (t, p.why.clone()))).collect();
        Made {
            slug: format!("{HOME}{}", s.id),
            // (the shelf it stands on is called Made for You)
            name: if s.id == "mix" { "Your Mix".into() } else { title_case(&s.name) },
            blurb: s.blurb.clone(),
            recs: with.iter().map(|(t, _)| Record::from_house(t)).collect(),
            whys: with.into_iter().map(|(_, w)| w).collect(),
        }
    }

    /// What the listens say put it on.
    pub fn source(&self) -> Source {
        match self.slug.strip_prefix(HOME) {
            Some(id) => Source::new("home", Some(id)),
            None => Source::new("made_list", Some(&self.slug)),
        }
    }

    /// Songs new to this person (Discover's), rather than made of their own (Home's).
    pub fn is_new(&self) -> bool {
        is_new(&self.slug)
    }

    pub fn page(&self) -> Page {
        Page::Made { slug: self.slug.clone(), name: self.name.clone() }
    }
}

fn is_new(slug: &str) -> bool {
    matches!(slug, "weekly" | "radar") || slug.starts_with("trend:") || (slug.starts_with("lb:") && slug.contains("explor"))
}

/// "Daily mix 1" as a title: "Daily Mix 1" (small words stay small).
fn title_case(s: &str) -> String {
    s.split(' ')
        .enumerate()
        .map(|(i, w)| {
            let mut c = w.chars();
            match c.next() {
                Some(f) if i == 0 || !matches!(w, "in" | "the" | "for" | "of" | "and" | "to" | "a") => f.to_uppercase().collect::<String>() + c.as_str(),
                _ => w.to_owned(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

impl WetOwl {
    /// All of them: the picks of the moment, then the lists made overnight.
    pub fn all_made(&self) -> Vec<Rc<Made>> {
        let empty = Rc::new(vec![]);
        let picks = self.lib.home.ok().unwrap_or(&empty);
        let made = self.lib.made.ok().unwrap_or(&empty);
        // both call up songs once worn out: the night's, when it is there
        let twice = made.iter().any(|m| m.slug == "again");
        picks.iter().filter(|m| !(twice && m.slug == "home:again")).chain(made.iter()).cloned().collect()
    }

    pub fn made(&self, slug: &str) -> Option<Rc<Made>> {
        let all = [self.lib.home.ok(), self.lib.made.ok()];
        all.into_iter().flatten().flat_map(|l| l.iter()).find(|m| m.slug == slug).cloned()
    }

    /// The list kept as a playlist: the house's own copy of it, or one made of its songs.
    pub fn keep_made(&mut self, m: &Made, cx: &mut Context<Self>) {
        let (slug, name, ids) = (m.slug.clone(), m.name.clone(), m.recs.iter().map(|r| r.id).collect::<Vec<_>>());
        let key = slug.clone();
        let asked = self.ask_house(
            cx,
            move |h| {
                if !slug.starts_with(HOME) {
                    return h.keep_made(&slug);
                }
                let p = h.create_playlist(&name)?;
                h.add_to_playlist(p.id, &ids)?;
                Ok(p.id)
            },
            move |this, r| match r {
                Ok(id) => {
                    this.lib.made_kept.insert(key, id);
                    lock(&this.desk).refresh_playlists();
                    this.toast("Saved to your playlists");
                }
                Err(e) => this.toast(format!("Not saved: {e}")),
            },
        );
        if !asked {
            self.toast("Sign in to the house to save it");
        }
    }
}

/// A made list's colour: its first cover's, deep enough for white words; a grey cover (or
/// none) takes one by the list's name.
fn colour(m: &Made) -> Hsla {
    let own = m.recs.iter().find_map(|r| r.cover_rgb.filter(|_| r.cover)).map(|c| Hsla::from(rgb(c))).filter(|h| h.s > 0.18);
    let h = match own {
        Some(h) => h.h,
        None => (m.slug.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32)) % 360) as f32 / 360.,
    };
    gpui::hsla(h, own.map_or(0.45, |o| o.s.clamp(0.35, 0.6)), 0.34, 1.)
}

/// A made list's sleeve: its name on its colour, two of its covers standing in the corner.
pub fn sleeve(this: &mut WetOwl, m: &Made, side: f32, radius: f32) -> AnyElement {
    let c = colour(m);
    let deep = Hsla { l: c.l * 0.55, ..c };
    let mut arts: Vec<AnyElement> = vec![];
    let mut seen = std::collections::HashSet::new();
    // (two different covers: songs off one record share theirs)
    let recs: Vec<Record> = m.recs.iter().filter(|r| r.cover && seen.insert((r.artist.clone(), r.cover_rgb))).take(2).cloned().collect();
    let (front, behind) = (side * 0.52, side * 0.4);
    for (i, r) in recs.iter().enumerate().rev() {
        let s = if i == 0 { front } else { behind };
        let art = this.rec_cover(r, s, side * 0.04);
        let at = div().absolute().child(art).rounded(px(side * 0.04)).shadow_lg();
        arts.push(if i == 0 { at.right(px(side * 0.08)).bottom(px(side * 0.08)) } else { at.right(px(side * 0.46)).bottom(px(side * 0.08)).opacity(0.7) }.into_any_element());
    }
    div()
        .flex_none()
        .relative()
        .size(px(side))
        .rounded(px(radius))
        .overflow_hidden()
        .bg(linear_gradient(160., linear_color_stop(c, 0.), linear_color_stop(deep, 1.)))
        .children(arts)
        .child(
            div()
                .absolute()
                .left(px(side * 0.08))
                .right(px(side * 0.08))
                .top(px(side * 0.07))
                .text_size(px(side * 0.108))
                .line_height(px(side * 0.128))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(0xffffff))
                .line_clamp(2)
                .child(m.name.clone()),
        )
        .into_any_element()
}

/// A made list's card's width.
pub const CARD: f32 = 180.;

/// Cards for `lists`: each its sleeve, what it is under it.
pub fn cards(this: &mut WetOwl, id: &str, lists: &[Rc<Made>], cx: &mut Context<WetOwl>) -> Vec<AnyElement> {
    let mut out = vec![];
    for m in lists {
        let art = sleeve(this, m, 168., 10.);
        let page = m.page();
        let menu = crate::places::menu_on(page.clone(), m.recs.iter().find(|r| r.cover && r.id > 0).map(|r| r.id), cx);
        out.push(
            div()
                .id(gpui::SharedString::from(format!("{id}-{}", m.slug)))
                .group("card")
                .flex_none()
                .w(px(CARD))
                .p(px(6.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .cursor_pointer()
                .child(
                    div()
                        .relative()
                        .rounded(px(10.))
                        .shadow_sm()
                        .group_hover("card", |s| s.shadow_lg())
                        .child(art)
                        .child(div().absolute().right(px(10.)).bottom(px(10.)).child(crate::places::hover_play(format!("{id}-{}-play", m.slug).into(), "card", 38., page.clone(), cx))),
                )
                .child(dim(m.blurb.clone(), 12.).line_height(px(16.)).text_ellipsis().line_clamp(2))
                .on_mouse_down(gpui::MouseButton::Right, menu)
                .on_click(cx.listener(move |this, _, _, cx| this.set_page(page.clone(), cx)))
                .into_any_element(),
        );
    }
    out
}

pub fn view(this: &mut WetOwl, slug: &str, snap: &Snapshot, window: &mut Window, cx: &mut Context<WetOwl>) -> AnyElement {
    this.want_home(cx);
    this.want_favs(cx);
    let Some(m) = this.made(slug) else {
        return placeholder(match (&this.lib.home, &this.lib.made) {
            (Load::Err(e), _) | (_, Load::Err(e)) => format!("The house's lists could not be read: {e}"),
            (Load::Ok(_), Load::Ok(_)) => "The house has not made this list lately.".to_string(),
            _ => "Loading…".into(),
        });
    };
    let art = sleeve(this, &m, 200., 14.);
    let secs: u64 = m.recs.iter().map(|r| r.seconds as u64).sum();
    let kept = this.lib.made_kept.get(&m.slug).copied();
    let (p1, p2, m3, recs) = (m.page(), m.page(), m.clone(), m.recs.clone());
    let save = match kept {
        Some(id) => big_button("made-open", "object-select", "Saved · Open Playlist", false).on_click(cx.listener(move |this, _, _, cx| {
            let name = lock(&this.desk).library().playlists.iter().find(|p| p.id == id).map_or_else(|| "Playlist".into(), |p| p.name.clone());
            this.set_page(Page::Playlist { id, name }, cx)
        })),
        None => big_button("made-save", "list-add", "Save as Playlist", false).on_click(cx.listener(move |this, _, _, cx| this.keep_made(&m3, cx))),
    };
    let head: Div = div()
        .flex()
        .items_end()
        .gap(px(26.))
        .px(px(28.))
        .pt(px(10.))
        .pb(px(22.))
        .child(div().flex_none().rounded(px(14.)).shadow_lg().child(art))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(dim(if m.is_new() { "NEW TO YOU" } else { "MADE FOR YOU" }, 11.).font_weight(FontWeight::BOLD))
                .child(h1(m.name.clone()).line_clamp(2))
                .child(dim(m.blurb.clone(), 13.))
                .child(dim(format!("{} · {}", count(m.recs.len() as i64, "song"), long(secs)), 12.))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(8.))
                        .pt(px(8.))
                        .child(big_button("made-play", "media-playback-start", "Play", true).on_click(cx.listener(move |this, _, _, cx| this.play_page(p1.clone(), false, cx))))
                        .child(big_button("made-shuffle", "media-playlist-shuffle", "Shuffle", false).on_click(cx.listener(move |this, _, _, cx| this.play_page(p2.clone(), true, cx))))
                        .child(save)
                        .child(big_button("made-download", "folder-download", "Download", false).on_click(cx.listener(move |this, _, _, cx| {
                            this.download(&recs);
                            cx.notify();
                        }))),
                ),
        );
    let rows = track_rows_why(this, snap, "made", &m.name, &m.recs, true, &m.whys, this.page_w(28.), window, cx);
    div()
        .id("made-page")
        .size_full()
        .overflow_y_scroll()
        .track_scroll(&this.nav.scroll)
        .pt(px(crate::TOP))
        .child(head)
        .child(div().px(px(16.)).pb(px(30.)).child(rows))
        .into_any_element()
}

/// "52 min", "1 h 12 min".
pub fn long(secs: u64) -> String {
    let m = secs.div_ceil(60);
    if m < 60 { format!("{m} min") } else { format!("{} h {} min", m / 60, m % 60) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_songs_go_to_discover_the_rest_home() {
        for s in ["weekly", "radar", "trend:techno", "lb:weekly-exploration"] {
            assert!(is_new(s), "{s}");
        }
        for s in ["daily:1", "repeat", "again", "house", "home:mix", "lb:weekly-jams"] {
            assert!(!is_new(s), "{s}");
        }
    }

    #[test]
    fn names_read_as_titles() {
        assert_eq!(title_case("Daily mix 1"), "Daily Mix 1");
        assert_eq!(title_case("Back in the box"), "Back in the Box");
        assert_eq!(title_case("Trending in hip hop"), "Trending in Hip Hop");
        assert_eq!(title_case("This week's finds"), "This Week's Finds");
        assert_eq!(title_case(""), "");
    }

    #[test]
    fn lengths_in_words() {
        assert_eq!(long(0), "0 min");
        assert_eq!(long(59 * 60), "59 min");
        assert_eq!(long(3600 + 61), "1 h 2 min");
    }
}
