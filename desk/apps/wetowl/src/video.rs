//! The footage's own part of its scene page: the clips on this machine (put in a folder,
//! made ready on their own), each kept in or out, starred, the one on now marked; how the beat
//! moves through them, how they fill the stage and take the record's colours, the knobs.
//! Each change is kept in this Desk's show at once (ShowEdit::Video).
//! apps/wetowl-desk/src/video.rs, ported.
use std::sync::Arc;

use gpui::{Context, Div, FontWeight, RenderImage, SharedString, div, prelude::*, px};
use lumen_ui::controls::tip;
use wo_deskcore::ShowEdit;
use wo_deskcore::video::{VideoChange, VideoEvery, VideoFit, VideoMode, VideoSpec, VideoTint};

use crate::booth::{LIT, Look, button, words};
use crate::paint::{MONO, c, c_a, mix};
use crate::rotation::{head, labelled_knob};
use crate::{WetOwl, lock};

const WARM: u32 = 0xF6C445;

/// The folder opened where the system opens folders.
fn open_folder(p: &std::path::Path) {
    let cmd = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    if let Err(e) = std::process::Command::new(cmd).arg(p).spawn() {
        eprintln!("footage: {} not opened: {e}", p.display());
    }
}

fn secs(s: f64) -> String {
    let s = s.round() as i64;
    if s >= 60 { format!("{}:{:02}", s / 60, s % 60) } else { format!("{s} s") }
}

fn poster(path: Option<std::path::PathBuf>) -> Option<Arc<RenderImage>> {
    let img = image::load_from_memory(&std::fs::read(path?).ok()?).ok()?.thumbnail(352, 198).to_rgba8();
    let (w, h) = (img.width(), img.height());
    let mut raw = img.into_raw();
    for p in raw.chunks_exact_mut(4) {
        p.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(image::RgbaImage::from_raw(w, h, raw)?)])))
}

fn apply(this: &mut WetOwl, f: impl FnOnce(&mut VideoSpec)) {
    let mut d = lock(&this.desk);
    let (mut s, _, _) = d.show_video();
    let was = s.clone();
    f(&mut s);
    if s != was {
        d.show_edit(ShowEdit::Video(s));
    }
}

fn seg(id: &str, names: &[&str], chosen: usize, l: Look, cx: &mut Context<WetOwl>, pick: impl Fn(&mut VideoSpec, usize) + Clone + 'static) -> Div {
    div().flex().flex_wrap().gap(px(2.)).children(names.iter().enumerate().map(|(i, n)| {
        let pick = pick.clone();
        button(SharedString::from(format!("{id}-{i}")), n.to_string(), chosen == i, LIT, l).px(px(10.)).h(px(24.)).on_click(cx.listener(move |this, _, _, cx| {
            let pick = pick.clone();
            apply(this, move |s| pick(s, i));
            cx.notify();
        }))
    }))
}

fn row(w: &str, t: &str, what: impl IntoElement, l: Look) -> Div {
    div().flex().items_center().min_h(px(32.)).child(div().id(SharedString::from(format!("vid-{w}"))).w(px(84.)).flex_none().tooltip(tip(t.to_owned())).child(words(w.to_uppercase(), 10.5, l.muted).font_weight(FontWeight::SEMIBOLD))).child(what)
}

pub fn editor(this: &mut WetOwl, l: Look, cx: &mut Context<WetOwl>) -> Div {
    let (spec, shelf, on) = lock(&this.desk).show_video();
    let folder = shelf.folder.as_ref().map(|f| f.display().to_string()).unwrap_or_else(|| "nowhere (no home)".into());
    let status = if !shelf.tools && shelf.proxies.is_some() {
        ("no ffmpeg here: clips cannot be made ready (put ffmpeg and ffprobe on the PATH, or beside the Desk)".to_owned(), WARM)
    } else if let Some((name, k)) = &shelf.making {
        let more = if shelf.waiting > 0 { format!(" · {} waiting", shelf.waiting) } else { String::new() };
        (format!("making {name} ready · {:.0} %{more}", k * 100.0), l.muted)
    } else if shelf.clips.is_empty() {
        ("no clips yet".to_owned(), mix(l.muted, l.panel, 0.3))
    } else {
        let kept = shelf.clips.iter().filter(|c| !spec.off.contains(&c.id)).count();
        (format!("{} clips · {kept} in the show", shelf.clips.len()), mix(l.muted, l.panel, 0.3))
    };
    if shelf.making.is_some() {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(250)).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }
    let bar = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(button("vid-open", "OPEN THE FOLDER", false, LIT, l).w(px(130.)).h(px(26.)).tooltip(tip("The footage folder, made where it is not: put clips in it (or in folders in it); taken out, they go from the show")).on_click(cx.listener(|this, _, _, cx| {
            if let Some(f) = lock(&this.desk).show_video_folder() {
                open_folder(&f);
            }
            cx.notify();
        })))
        .child(button("vid-rescan", "LOOK AGAIN", false, LIT, l).w(px(100.)).h(px(26.)).tooltip(tip("The folder looked at now (it is every twenty seconds); clips that failed are tried again")).on_click(cx.listener(|this, _, _, cx| {
            lock(&this.desk).show_edit(ShowEdit::VideoRescan);
            cx.notify();
        })))
        .when(on.is_some(), |d| {
            d.child(button("vid-next", "NEXT CLIP", false, LIT, l).w(px(90.)).h(px(26.)).tooltip(tip("Another clip now")).on_click(cx.listener(|this, _, _, cx| {
                lock(&this.desk).show_edit(ShowEdit::VideoNext);
                cx.notify();
            })))
        })
        .child(div().flex_1().min_w_0().truncate().text_size(px(11.5)).text_color(c(status.1)).child(status.0));
    let mut cards = div().flex().flex_wrap().gap(px(10.));
    for c0 in &shelf.clips {
        if !this.scene.posters.contains_key(&c0.id) {
            let p = poster(lock(&this.desk).show_video_poster(&c0.id));
            this.scene.posters.insert(c0.id.clone(), p);
        }
        let pic = this.scene.posters.get(&c0.id).cloned().flatten();
        let off = spec.off.contains(&c0.id);
        let star = spec.star.contains(&c0.id);
        let playing = on.as_deref() == Some(c0.id.as_str());
        let nature = format!("{} · {} · {}", secs(c0.out_s - c0.in_s), if c0.busy() > 0.55 { "busy" } else if c0.busy() < 0.25 { "calm" } else { "moving" }, if c0.colour < 0.08 { "black & white" } else { "colour" });
        let t = format!("{}\n{nature} · {}×{} · {:.0} fps\n{}", c0.name, c0.w, c0.h, c0.fps, if off { "kept out: a click lets it in" } else { "a click keeps it out of the show" });
        let (id1, id2) = (c0.id.clone(), c0.id.clone());
        cards = cards.child(
            div()
                .w(px(176.))
                .flex()
                .flex_col()
                .gap(px(3.))
                .child(
                    div()
                        .id(SharedString::from(format!("vid-card-{}", c0.id)))
                        .relative()
                        .w(px(176.))
                        .h(px(99.))
                        .rounded(px(4.))
                        .overflow_hidden()
                        .bg(c_a(0, 0.63))
                        .border(px(if playing { 2. } else { 1. }))
                        .border_color(if playing { c(LIT) } else { c(l.line) })
                        .cursor_pointer()
                        .tooltip(tip(t))
                        .children(pic.map(|p| gpui::img(p).size_full().object_fit(gpui::ObjectFit::Contain).opacity(if off { 0.27 } else { 1.0 })))
                        .when(playing, |d| d.child(div().absolute().left(px(8.)).top(px(4.)).child(words("● ON", 10.5, LIT).font_family(MONO))))
                        .child(div().id(SharedString::from(format!("vid-star-{}", c0.id))).absolute().right(px(4.)).top(px(4.)).size(px(22.)).rounded_full().bg(c_a(0, 0.55)).flex().items_center().justify_center().text_size(px(13.)).text_color(c(if star { LIT } else { l.muted })).tooltip(tip("Starred: shown twice as often")).child(if star { "★" } else { "☆" }).on_click(cx.listener(move |this, _, _, cx| {
                            let id = id2.clone();
                            apply(this, move |s| {
                                if s.star.contains(&id) {
                                    s.star.retain(|x| *x != id);
                                } else {
                                    s.star.push(id);
                                }
                            });
                            cx.stop_propagation();
                            cx.notify();
                        })))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let id = id1.clone();
                            apply(this, move |s| {
                                if s.off.contains(&id) {
                                    s.off.retain(|x| *x != id);
                                } else {
                                    s.off.push(id);
                                }
                            });
                            cx.notify();
                        })),
                )
                .child(div().truncate().text_size(px(12.)).text_color(c(if off { l.muted } else { l.text })).child(c0.name.clone()))
                .child(div().truncate().text_size(px(10.5)).font_family(MONO).text_color(c(mix(l.muted, l.panel, 0.3))).child(nature)),
        );
    }
    let modes: Vec<&str> = VideoMode::ALL.iter().map(|m| m.label()).collect();
    let holds = [1u32, 2, 4, 8];
    let d = VideoSpec::default();
    let (lo, hi) = (0.0, 2.0);
    type Set = fn(&mut VideoSpec, f64);
    let knobs: [(&str, f64, f64, &str, Set); 6] = [
        ("Speed", spec.speed, d.speed, "The footage's speed: 1 is real time (Lock and Cut keep to the bar either way)", |s, v| s.speed = v.max(0.25)),
        ("Light", spec.dim, d.dim, "How bright the footage is", |s, v| s.dim = v),
        ("Contrast", spec.contrast, d.contrast, "How hard its lights and darks", |s, v| s.contrast = v),
        ("Colour", spec.saturation, d.saturation, "How much colour (before the tint)", |s, v| s.saturation = v),
        ("Kick", spec.punch, d.punch, "How far the kick pushes in and lights it", |s, v| s.punch = v),
        ("Film", spec.film, d.film, "The old film's weave in the gate and its flicker", |s, v| s.film = v),
    ];
    let desk = this.desk.clone();
    let knob_row = div().flex().gap(px(10.)).children(knobs.into_iter().enumerate().map(|(i, (w, v, rest, t, set))| {
        let desk = desk.clone();
        div().flex().flex_col().items_center().child(labelled_knob(2600 + i as u32, w, ((v - lo) / (hi - lo)) as f32, ((rest - lo) / (hi - lo)) as f32, t.to_owned(), l, move |k| {
            let mut dk = lock(&desk);
            let (mut s, _, _) = dk.show_video();
            set(&mut s, (lo + k as f64 * (hi - lo)).clamp(lo, hi));
            dk.show_edit(ShowEdit::Video(s));
        })).child(words(format!("{v:.2}×"), 11., l.muted).font_family(MONO))
    }));
    let shipped = VideoSpec { off: spec.off.clone(), star: spec.star.clone(), ..Default::default() };
    let reset = (spec != shipped).then(|| {
        button("vid-reset", "AS SHIPPED", false, LIT, l).w(px(140.)).h(px(26.)).tooltip(tip("Every mode, fit, colour and knob back as shipped (the clips kept out and starred stay)")).on_click(cx.listener(move |this, _, _, cx| {
            let sh = shipped.clone();
            apply(this, move |s| *s = sh);
            cx.notify();
        }))
    });
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(head("The clips", &format!("put footage in {folder} · each is made ready once, on its own"), l))
        .child(bar)
        .children(shelf.failed.iter().map(|(n, why)| div().text_size(px(11.)).font_family(MONO).text_color(c(WARM)).child(format!("{n}: {why}"))))
        .child(cards)
        .child(head("How it moves", "Auto: drift in a breakdown, stutter in a build, cut on a drop, lock between", l))
        .child(row("Mode", "Play: the clip as it runs · Lock: four bars of footage looped on the bar (a short clip stretched to whole bars) · Cut: a jump to another place every beat, bar or phrase · Stutter: a slice played again, shorter as a build rises · Drift: slow motion in the quiet", seg("vid-mode", &modes, spec.mode.index(), l, cx, |s, i| s.mode = VideoMode::ALL[i]), l))
        .child(row("Cut every", "How often the cut jumps (Cut, and Auto's drops)", seg("vid-every", &["Beat", "Bar", "2 bars", "Phrase"], spec.every.index(), l, cx, |s, i| s.every = VideoEvery::ALL[i]), l))
        .child(row("New clip", "Another clip every so many phrases (four bars); a drop brings one sooner", seg("vid-hold", &["Phrase", "2 phrases", "4 phrases", "8 phrases"], holds.iter().position(|h| *h == spec.hold).unwrap_or(1), l, cx, move |s, i| s.hold = holds[i]), l))
        .child(row("Into it", "How the next clip comes: Auto dissolves over a bar and datamoshes on a drop", seg("vid-change", &["Auto", "Cut", "Dissolve", "Mosh"], spec.change.index(), l, cx, |s, i| s.change = VideoChange::ALL[i]), l))
        .child(head("How it looks", "the record's colours on footage with little of its own (old film)", l))
        .child(row("Fit", "Fill: cropped to the stage · Whole: all of it, black beside · Blurred: all of it over itself, soft and dark (old 4:3 film, upright phone video)", seg("vid-fit", &["Fill", "Whole", "Blurred"], spec.fit.index(), l, cx, |s, i| s.fit = VideoFit::ALL[i]), l))
        .child(row("Colour", "Auto: the record's palette on black & white footage, colour footage as it is · Palette · As it is · Grey · Sepia", seg("vid-tint", &["Auto", "As it is", "Palette", "Grey", "Sepia"], spec.tint.index(), l, cx, |s, i| s.tint = VideoTint::ALL[i]), l))
        .child(row("Mirror", "The left half mirrored into the right", button("vid-mirror", "Mirrored", spec.mirror, LIT, l).px(px(10.)).h(px(24.)).on_click(cx.listener(|this, _, _, cx| {
            apply(this, |s| s.mirror = !s.mirror);
            cx.notify();
        })), l))
        .child(head("Knobs", "drag; a double click for the shipped value", l))
        .child(knob_row)
        .children(reset)
}
