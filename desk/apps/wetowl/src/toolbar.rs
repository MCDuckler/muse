//! The player in the window's toolbar, as Tahoe's Music: the transport in a glass capsule at
//! the left, the "LCD" in the middle (the song, its cover, shuffle and repeat at its ends, a
//! thin line of where it is that seeks when clicked), the volume and the side buttons (words,
//! up next, devices, equalizer) at the right.
use gpui::{AnyElement, Bounds, Context, Div, FontWeight, MouseButton, Pixels, Window, canvas, div, fill, point, prelude::*, px, rgb, rgba, size};
use lumen_ui::controls::{capsule, capsule_button, slider, symbol, tip};
use lumen_ui::glass;
use lumen_ui::theme::pal;
use wo_deskcore::{Repeat, Snapshot};

use crate::{Page, WetOwl, lock};

/// The transport capsule: back, play / pause, next.
pub fn transport(this: &mut WetOwl, snap: &Snapshot, cx: &mut Context<WetOwl>) -> AnyElement {
    let playing = snap.player.as_ref().is_some_and(|p| p.playing);
    let has = snap.player.is_some();
    capsule("tb-transport")
        .child(capsule_button("tb-back", "media-skip-backward", has, false).on_click(cx.listener(|this, _, _, cx| this.t_back(cx))))
        .child(capsule_button("tb-play", if playing { "media-playback-pause" } else { "media-playback-start" }, true, false).on_click(cx.listener(|this, _, _, cx| this.t_toggle(cx))))
        .child(capsule_button("tb-next", "media-skip-forward", has, false).on_click(cx.listener(|this, _, _, cx| this.t_next(cx))))
        .when(this.link.jam.is_some(), |d| d.child(div().px(px(6.)).text_size(px(11.)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(pal().accent)).child("JAM")))
        .into_any_element()
}

const LCD_H: f32 = 40.;

/// The LCD: what plays, or the owl's note when nothing does.
pub fn lcd(this: &mut WetOwl, snap: &Snapshot, window: &mut Window, cx: &mut Context<WetOwl>) -> AnyElement {
    let base = div()
        .id("tb-lcd")
        .relative()
        .flex_1()
        .min_w(px(260.))
        .max_w(px(620.))
        .h(px(LCD_H))
        .rounded(px(10.))
        .overflow_hidden()
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(6.))
        .when(!glass::available(), |d| d.bg(rgba(pal().capsule)).border_1().border_color(rgba(pal().hairline)))
        .child(glass::region_live(10.0, glass::Material::Control, "tb-lcd".into()));
    let base = lumen_ui::interact::attach(base, "tb-lcd".into());
    let Some(p) = snap.player.clone() else {
        return base.justify_center().child(symbol("audio-x-generic", 18., pal().text_dim)).into_any_element();
    };
    let path = this.covers.get(&mut lock(&this.desk), &p.record);
    let frac = if p.length > 0.0 { (p.position / p.length) as f32 } else { 0.0 };
    let repeat_sym = if p.repeat == Repeat::One { "media-playlist-repeat-song" } else { "media-playlist-repeat" };
    let on_now = this.page == Page::NowPlaying;
    let sub = match (p.record.artist.is_empty(), p.record.tags.album.is_empty()) {
        (false, false) => format!("{} — {}", p.record.artist, p.record.tags.album),
        (false, true) => p.record.artist.clone(),
        _ => p.record.tags.album.clone(),
    };
    let small = |id: &'static str, sym: &str, on: bool| {
        div()
            .id(id)
            .flex_none()
            .size(px(26.))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|d| d.bg(rgba(pal().hover)))
            .child(symbol(sym, 13., if on { pal().accent } else { pal().text_dim }))
    };
    let desk = this.desk.clone();
    let hover = lumen_ui::interact::current(window, &"tb-lcd".into()).hover;
    base.child(small("tb-shuffle", "media-playlist-shuffle", p.shuffle).tooltip(tip("Shuffle")).on_click(cx.listener(move |this, _, _, cx| {
        lock(&this.desk).list_set_shuffle(!p.shuffle);
        cx.notify();
    })))
    .child(
        div()
            .id("tb-cover")
            .flex_none()
            .cursor_pointer()
            .child(crate::music::cover(path, &p.record, 30., 5.))
            .tooltip(tip(if on_now { "Back" } else { "Now Playing" }))
            .on_click(cx.listener(move |this, _, _, cx| {
                let to = if on_now { this.back_page.clone().unwrap_or(Page::ListenNow) } else { Page::NowPlaying };
                this.set_page(to, cx);
            })),
    )
    .child(
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .child(div().max_w_full().truncate().text_size(px(12.)).font_weight(FontWeight::MEDIUM).child(p.record.title.clone()))
            .child(
                div()
                    .max_w_full()
                    .flex()
                    .gap(px(8.))
                    .text_size(px(11.))
                    .text_color(rgb(pal().text_dim))
                    // the times show while the pointer is over it, the album line otherwise
                    .when(hover > 0.5, |d| d.child(crate::music::mmss(p.position)).child("·").child(format!("-{}", crate::music::mmss((p.length - p.position).max(0.0)))))
                    .when(hover <= 0.5, |d| d.child(div().truncate().child(sub))),
            ),
    )
    .child(small("tb-repeat", repeat_sym, p.repeat != Repeat::Off).tooltip(tip("Repeat")).on_click(cx.listener(move |this, _, _, cx| {
        let next = match p.repeat {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        };
        lock(&this.desk).list_set_repeat(next);
        cx.notify();
    })))
    // where it is: a hairline along the foot, a click seeks
    .child(
        div()
            .id("tb-scrub")
            .absolute()
            .left(px(72.))
            .right(px(40.))
            .bottom_0()
            .h(px(hover.max(0.0) * 4.0 + 3.0))
            .cursor_pointer()
            .child(
                canvas(|_, _, _| (), move |b: Bounds<Pixels>, _, window: &mut Window, _| {
                    let h = px(2.);
                    let y = b.origin.y + b.size.height - h - px(1.);
                    window.paint_quad(fill(Bounds::new(point(b.origin.x, y), size(b.size.width, h)), rgba(pal().pressed)).corner_radii(px(1.)));
                    window.paint_quad(fill(Bounds::new(point(b.origin.x, y), size(b.size.width * frac.clamp(0.0, 1.0), h)), rgb(pal().text_dim)).corner_radii(px(1.)));
                })
                .size_full(),
            )
            .on_mouse_down(MouseButton::Left, move |e: &gpui::MouseDownEvent, window, cx| {
                cx.stop_propagation();
                let _ = window;
                let _ = e;
            })
            .on_click(move |e, window, _| {
                let Some(b) = lumen_ui::interact::with(window, &"tb-lcd".into(), |c| c.bounds) else { return };
                let (x0, x1) = (f32::from(b.origin.x) + 72.0, f32::from(b.origin.x + b.size.width) - 40.0);
                let f = ((f32::from(e.position().x) - x0) / (x1 - x0)).clamp(0.0, 1.0);
                let mut d = lock(&desk);
                if let Some(p) = d.player() {
                    d.list_seek(p.length * f as f64);
                }
                window.refresh();
            }),
    )
    .into_any_element()
}

/// The right end: the volume, then words / up next / devices / equalizer.
pub fn side(this: &mut WetOwl, snap: &Snapshot, window: &mut Window, cx: &mut Context<WetOwl>) -> AnyElement {
    let on_now = this.page == Page::NowPlaying;
    let side = this.now.side;
    let eq_on = this.page == Page::Equalizer || lock(&this.desk).audio_view().prefs.eq_on;
    let desk = this.desk.clone();
    let level = snap.master_level;
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(10.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .child(symbol(if level <= 0.001 { "audio-volume-muted" } else { "audio-volume-low" }, 13., pal().text_dim))
                .child(slider("tb-volume", level, 86., window, move |v, window, _| {
                    lock(&desk).set_master_level(v);
                    window.refresh();
                }))
                .child(symbol("audio-volume-high", 13., pal().text_dim)),
        )
        .child(
            capsule("tb-side")
                .child(capsule_button("tb-lyrics", "lyrics", true, on_now && side == crate::nowplaying::Side::Lyrics).tooltip(tip("Lyrics")).on_click(cx.listener(|this, _, _, cx| this.show_now(crate::nowplaying::Side::Lyrics, cx))))
                .child(capsule_button("tb-queue", "view-list", true, on_now && side == crate::nowplaying::Side::UpNext).tooltip(tip("Playing Next")).on_click(cx.listener(|this, _, _, cx| this.show_now(crate::nowplaying::Side::UpNext, cx))))
                .child(capsule_button("tb-devices", "airplay", true, this.link.devices_open || this.link.jam.is_some()).tooltip(tip("Devices")).on_click(cx.listener(|this, _, _, cx| this.toggle_devices(cx))))
                .child(capsule_button("tb-eq", "equalizer", true, eq_on).tooltip(tip("Equalizer")).on_click(cx.listener(|this, _, _, cx| {
                    let to = if this.page == Page::Equalizer { this.back_page.clone().unwrap_or(Page::ListenNow) } else { Page::Equalizer };
                    this.set_page(to, cx);
                }))),
        )
        .into_any_element()
}

/// The search field at the top of the sidebar (Tahoe's Music keeps it there).
pub fn sidebar_search(this: &WetOwl) -> Div {
    div()
        .flex_none()
        .mx(px(10.))
        .mb(px(8.))
        .h(px(28.))
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(8.))
        .rounded(px(8.))
        .bg(rgba(pal().hover))
        .child(symbol("system-search", 14., pal().text_dim))
        .child(div().flex_1().min_w_0().overflow_hidden().text_size(px(13.)).child(this.search.clone()))
}
