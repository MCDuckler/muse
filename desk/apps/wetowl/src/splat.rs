//! The splat room's own part of its scene page (the scan, its fit in the room, the beat on
//! it, how the room and the dancers meet, the roof, its light), and the two Suns' looks on
//! theirs. Each change is kept in this Desk's show at once (ShowEdit::Splat, ShowEdit::Sun).
use gpui::{Context, Div, FontWeight, SharedString, div, prelude::*, px};
use lumen_ui::controls::tip;
use wo_deskcore::ShowEdit;
use wo_deskcore::splat::{self as sp, SplatBlend, SplatColour, SplatMove, SplatReach, SplatRoof, SplatSource, SplatSpec, SplatUp};
use wo_deskcore::sunlook::{SunLook, SunSpec};

use crate::booth::{LIT, Look, button, words};
use crate::paint::MONO;
use crate::rotation::{head, labelled_knob};
use crate::{SharedDesk, WetOwl, lock};

fn apply(desk: &SharedDesk, f: impl FnOnce(&mut SplatSpec)) {
    let mut d = lock(desk);
    let mut s = d.show_splat();
    let was = s.clone();
    f(&mut s);
    if s != was {
        d.show_edit(ShowEdit::Splat(s));
    }
}

fn apply_sun(desk: &SharedDesk, id: &str, f: impl FnOnce(&mut SunLook)) {
    let mut d = lock(desk);
    let mut s = d.show_sun();
    let was = s.clone();
    if let Some(look) = s.of_mut(id) {
        f(look);
    }
    if s != was {
        d.show_edit(ShowEdit::Sun(s));
    }
}

fn row(id: &str, w: &str, t: &str, what: impl IntoElement, l: Look) -> Div {
    div()
        .flex()
        .items_start()
        .min_h(px(32.))
        .child(div().id(SharedString::from(format!("{id}-{w}"))).w(px(96.)).flex_none().pt(px(5.)).tooltip(tip(t.to_owned())).child(words(w.to_uppercase(), 10.5, l.muted).font_weight(FontWeight::SEMIBOLD)))
        .child(div().flex_1().min_w_0().child(what))
}

/// Chips, one chosen; a click calls `pick` with its place.
fn chips(id: &str, names: Vec<(String, String)>, chosen: usize, l: Look, cx: &mut Context<WetOwl>, pick: impl Fn(&SharedDesk, usize) + Clone + 'static) -> Div {
    div().flex().flex_wrap().gap(px(6.)).children(names.into_iter().enumerate().map(|(i, (w, t))| {
        let pick = pick.clone();
        let b = button(SharedString::from(format!("{id}-{i}")), w, i == chosen, LIT, l).px(px(10.)).h(px(24.)).on_click(cx.listener(move |this, _, _, cx| {
            pick(&this.desk, i);
            cx.notify();
        }));
        if t.is_empty() { b } else { b.tooltip(tip(t)) }
    }))
}

fn title(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

type Get<S> = fn(&S) -> f64;
type Set<S> = fn(&mut S, f64);

/// A row of knobs over `lo..hi` each, their values under them.
fn knobs<S: 'static>(base: u32, spec: &S, list: Vec<(&'static str, (f64, f64), f64, &'static str, Get<S>, Set<S>)>, fmt: fn(&str, f64) -> String, l: Look, desk: &SharedDesk, write: fn(&SharedDesk, Box<dyn FnOnce(&mut S)>)) -> Div {
    div().flex().flex_wrap().gap(px(10.)).children(list.into_iter().enumerate().map(|(i, (w, (lo, hi), rest, t, get, set))| {
        let v = get(spec);
        let desk = desk.clone();
        let span = (hi - lo).max(1e-9);
        div().flex().flex_col().items_center().child(labelled_knob(base + i as u32, w, ((v - lo) / span) as f32, ((rest - lo) / span) as f32, t.to_owned(), l, move |k| {
            let x = (lo + k as f64 * span).clamp(lo, hi);
            write(&desk, Box::new(move |s| set(s, x)));
        })).child(words(fmt(w, v), 11., l.muted).font_family(MONO))
    }))
}

/// The scan's header, read once a path.
fn peeked(path: &str) -> Result<(usize, u32, bool), String> {
    static LAST: std::sync::Mutex<Option<(String, Result<(usize, u32, bool), String>)>> = std::sync::Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if last.as_ref().is_none_or(|(p, _)| p != path) {
        *last = Some((path.to_owned(), sp::peek(std::path::Path::new(path))));
    }
    last.as_ref().unwrap().1.clone()
}

fn write_splat(desk: &SharedDesk, f: Box<dyn FnOnce(&mut SplatSpec)>) {
    apply(desk, f);
}

pub fn editor(this: &mut WetOwl, l: Look, cx: &mut Context<WetOwl>) -> Div {
    let desk = this.desk.clone();
    let spec = lock(&desk).show_splat();
    let shipped = SplatSpec::default();
    // the scan: what the file says of itself
    let status = if spec.path.is_empty() {
        "No scan: pick a Gaussian splat .ply (a trainer's INRIA export, uncompressed). Without one the scene stays out of the show.".to_owned()
    } else {
        let p = std::path::Path::new(&spec.path);
        let name = p.file_name().map_or(spec.path.clone(), |n| n.to_string_lossy().into_owned());
        match peeked(&spec.path) {
            Ok((n, deg, mip)) => format!("{name} · {n} splats · shine degree {deg}{}", if mip { " · mip" } else { "" }),
            Err(e) => format!("{name}: {e}"),
        }
    };
    let pick = button("splat-pick", if spec.path.is_empty() { "PICK A .PLY" } else { "ANOTHER .PLY" }, spec.path.is_empty(), LIT, l).w(px(130.)).h(px(26.)).tooltip(tip("A Gaussian splat scan of a room (.ply)")).on_click(cx.listener(|_, _, _, cx| {
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("A Gaussian splat scan (.ply)".into()) });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(mut paths))) = rx.await
                && let Some(path) = paths.pop()
            {
                let _ = this.update(cx, |this, cx| {
                    apply(&this.desk, |s| s.path = path.to_string_lossy().into_owned());
                    cx.notify();
                });
            }
        })
        .detach();
    }));
    let clear = (!spec.path.is_empty()).then(|| {
        button("splat-clear", "NO SCAN", false, LIT, l).w(px(96.)).h(px(26.)).tooltip(tip("The scan let go: the scene stays out of the show")).on_click(cx.listener(|this, _, _, cx| {
            apply(&this.desk, |s| s.path.clear());
            cx.notify();
        }))
    });
    let names = |all: &[(&str, &str)]| all.iter().map(|(a, b)| ((*a).to_owned(), (*b).to_owned())).collect::<Vec<_>>();
    let f2 = |_: &str, v: f64| format!("{v:.2}");
    let fit = knobs(
        2800,
        &spec,
        vec![
            ("Scale", sp::range("scale"), shipped.scale, "The room's size, × its fit (which makes it 2.6 m high)", |s: &SplatSpec| s.scale, |s: &mut SplatSpec, v| s.scale = v),
            ("Turn", sp::range("turn"), 0.0, "The room turned round the dancers, degrees", |s| s.turn, |s, v| s.turn = v),
            ("X", sp::range("x"), 0.0, "Where the dancers stand in it, metres across", |s| s.x, |s, v| s.x = v),
            ("Y", sp::range("y"), 0.0, "Where the dancers stand in it, metres along", |s| s.y, |s, v| s.y = v),
            ("Lift", sp::range("lift"), 0.0, "Its floor raised or lowered under the dancers, metres", |s| s.lift, |s, v| s.lift = v),
            ("Haze", sp::range("cut"), shipped.cut, "The faintest splat drawn: higher clears the haze and floaters", |s| s.cut, |s, v| s.cut = v),
        ],
        f2,
        l,
        &desk,
        write_splat,
    );
    let beat = knobs(
        2820,
        &spec,
        vec![
            ("Colour", sp::range("colourAmount"), shipped.colour_amount, "How hard the beat changes the colours", |s: &SplatSpec| s.colour_amount, |s: &mut SplatSpec, v| s.colour_amount = v),
            ("Move", sp::range("moveAmount"), shipped.move_amount, "How hard the beat moves the splats", |s| s.move_amount, |s, v| s.move_amount = v),
            ("Decay", sp::range("decay"), shipped.decay, "How long a hit lasts, beats", |s| s.decay, |s, v| s.decay = v),
            ("Near", sp::range("near"), shipped.near, "Near: where the beat's touch fades out, metres from the camera", |s| s.near, |s, v| s.near = v),
            ("Far", sp::range("far"), shipped.far, "Far: where it fades in, metres", |s| s.far, |s, v| s.far = v),
            ("Speed", sp::range("speed"), shipped.speed, "The ring's speed outward, metres a beat", |s| s.speed, |s, v| s.speed = v),
            ("Width", sp::range("width"), shipped.width, "The ring's width, metres", |s| s.width, |s, v| s.width = v),
        ],
        f2,
        l,
        &desk,
        write_splat,
    );
    let meet = knobs(
        2840,
        &spec,
        vec![
            ("Amount", sp::range("blendAmount"), 1.0, "How much of the blend (0: the dancers simply over the room)", |s: &SplatSpec| s.blend_amount, |s: &mut SplatSpec, v| s.blend_amount = v),
            ("Soft", sp::range("soft"), shipped.soft, "How soft the edge where a dancer meets the room, metres of depth (0: a hard cut)", |s| s.soft, |s, v| s.soft = v),
            ("Roof at", sp::range("roofHeight"), shipped.roof_height, "The ceiling's height over the dancers' floor, metres: above it the room is left out", |s| s.roof_height, |s, v| s.roof_height = v),
            ("Light", sp::range("bright"), 1.0, "The room's light, ×", |s| s.bright, |s, v| s.bright = v),
            ("Colour", sp::range("saturation"), 1.0, "The room's colour, × (0 grey)", |s| s.saturation, |s, v| s.saturation = v),
        ],
        f2,
        l,
        &desk,
        write_splat,
    );
    let toggle = |id: &'static str, w: &'static str, on: bool, t: &'static str, flip: fn(&mut SplatSpec), cx: &mut Context<WetOwl>| {
        button(id, w, on, LIT, l).px(px(10.)).h(px(24.)).tooltip(tip(t)).on_click(cx.listener(move |this, _, _, cx| {
            apply(&this.desk, flip);
            cx.notify();
        }))
    };
    let flags = div()
        .flex()
        .gap(px(6.))
        .child(toggle("splat-dancers", "DANCERS", spec.dancers, "The dancers in the room, or the room alone (the camera dances on either way)", |s| s.dancers = !s.dancers, cx))
        .child(toggle("splat-shine", "SHINE", spec.shine, "The scan's colours as they change with the angle; off: flat and quicker", |s| s.shine = !s.shine, cx));
    let reset = (spec != SplatSpec { path: spec.path.clone(), ..shipped.clone() }).then(|| {
        button("splat-reset", "AS SHIPPED", false, LIT, l).w(px(140.)).h(px(26.)).tooltip(tip("Every knob and choice back as shipped (the scan kept)")).on_click(cx.listener(|this, _, _, cx| {
            apply(&this.desk, |s| *s = SplatSpec { path: std::mem::take(&mut s.path), ..SplatSpec::default() });
            cx.notify();
        }))
    });
    let blend_names: Vec<(String, String)> = SplatBlend::ALL.iter().map(|b| (b.label().to_owned(), b.tip().to_owned())).collect();
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(head("The scan", "a Gaussian splat .ply round the dancers, by their own camera", l))
        .child(div().flex().items_center().gap(px(10.)).child(pick).children(clear).child(words(status, 11.5, l.muted)))
        .child(head("How it meets the dancers", "a look that leaves gaps in them (lines, dots) shows the room through", l))
        .child(row("splat", "Blend", "How the room and the dancers are put together", chips("splat-blend", blend_names, spec.blend.index() as usize, l, cx, |d, i| apply(d, |s| s.blend = SplatBlend::ALL[i])), l))
        .child(row("splat", "Roof", "The ceiling: left out when the camera is above it (a shot from above sees the floor), always, or never", chips("splat-roof", names(&[("When above", "Left out when the camera is above the roof's height"), ("Always", "Never drawn"), ("Never", "Always drawn")]), spec.roof.index() as usize, l, cx, |d, i| apply(d, |s| s.roof = SplatRoof::ALL[i])), l))
        .child(meet)
        .child(flags)
        .child(head("Its fit", "where the room sits round the dancers", l))
        .child(row("splat", "Up", "Which axis is up in the file (most trainers: y down)", chips("splat-up", names(&[("Y down", ""), ("Y up", ""), ("Z up", ""), ("Z down", "")]), spec.up.index() as usize, l, cx, |d, i| apply(d, |s| s.up = SplatUp::ALL[i])), l))
        .child(fit)
        .child(head("The beat", "the scan's own colours and places changed, never replaced", l))
        .child(row("splat", "From", "What sets it off", chips("splat-source", SplatSource::ALL.iter().map(|x| (title(x.name()), String::new())).collect(), spec.source.index() as usize, l, cx, |d, i| apply(d, |s| s.source = SplatSource::ALL[i])), l))
        .child(row("splat", "Reaches", "Which splats it touches: the near ones, the far ones, a ring running out from the camera, all", chips("splat-reach", SplatReach::ALL.iter().map(|x| (title(x.name()), String::new())).collect(), spec.reach.index() as usize, l, cx, |d, i| apply(d, |s| s.reach = SplatReach::ALL[i])), l))
        .child(row("splat", "Colours", "What it does to their colours: glow brighter, turn the hue, tint them the record's colour", chips("splat-colour", SplatColour::ALL.iter().map(|x| (title(x.name()), String::new())).collect(), spec.colour.index() as usize, l, cx, |d, i| apply(d, |s| s.colour = SplatColour::ALL[i])), l))
        .child(row("splat", "Moves", "What it does to their places: pushed away from the camera, scattered, swollen, lifted", chips("splat-move", SplatMove::ALL.iter().map(|x| (title(x.name()), String::new())).collect(), spec.move_.index() as usize, l, cx, |d, i| apply(d, |s| s.move_ = SplatMove::ALL[i])), l))
        .child(beat)
        .children(reset)
}

fn write_sun(desk: &SharedDesk, id: &str, f: Box<dyn FnOnce(&mut SunLook)>) {
    apply_sun(desk, id, f);
}

/// The Sun's look (`id` sun or sun-day): its knobs, and the lock that holds its colours.
pub fn sun_editor(this: &mut WetOwl, id: &str, l: Look, cx: &mut Context<WetOwl>) -> Div {
    let desk = this.desk.clone();
    let all = lock(&desk).show_sun();
    let Some(look) = all.of(id).copied() else { return div() };
    let rest = SunSpec::default().of(id).copied().unwrap_or(SunLook::NIGHT);
    type K = (&'static str, &'static str, &'static str, Get<SunLook>, Set<SunLook>);
    let list: [K; 7] = [
        ("Day", "day", "The night picture (0) .. the day picture (1)", |s| s.day, |s, v| s.day = v),
        ("Music", "music", "How much the music moves it: the rings, the breath, the colours", |s| s.music, |s, v| s.music = v),
        ("Light", "bright", "Its light, × as Lumen draws it", |s| s.bright, |s, v| s.bright = v),
        ("Colour", "saturation", "Its colour, × (0 grey)", |s| s.saturation, |s, v| s.saturation = v),
        ("Tint", "tint", "The record's colour in its mid rings", |s| s.tint, |s, v| s.tint = v),
        ("Cells", "cell", "Bigger dither cells", |s| s.cell, |s, v| s.cell = v),
        ("Under", "background", "How much of it shows as the background under another scene", |s| s.background, |s, v| s.background = v),
    ];
    let base = if id == "sun" { 2860 } else { 2880 };
    let row_ = div().flex().flex_wrap().gap(px(10.)).children(list.into_iter().enumerate().map(|(i, (w, key, t, get, set))| {
        let (lo, hi) = SunLook::range(key);
        let span = (hi - lo).max(1e-9);
        let v = get(&look);
        let desk = desk.clone();
        let id = id.to_owned();
        div().flex().flex_col().items_center().child(labelled_knob(base + i as u32, w, ((v - lo) / span) as f32, ((get(&rest) - lo) / span) as f32, t.to_owned(), l, move |k| {
            let x = (lo + k as f64 * span).clamp(lo, hi);
            write_sun(&desk, &id, Box::new(move |s| set(s, x)));
        })).child(words(format!("{v:.2}"), 11., l.muted).font_family(MONO))
    }));
    let id_lock = id.to_owned();
    let lock_b = button(SharedString::from(format!("sun-lock-{id}")), if look.locked { "🔒 LOCKED IN" } else { "LOCK IN" }, look.locked, LIT, l)
        .w(px(130.))
        .h(px(26.))
        .tooltip(tip("Hold its colours as set here: no golden hour in a build, no blue hour or greying in a quiet stretch, no wandering hue, no record's colour (the music still moves the rings)"))
        .on_click(cx.listener(move |this, _, _, cx| {
            apply_sun(&this.desk, &id_lock, |s| s.locked = !s.locked);
            cx.notify();
        }));
    let id_reset = id.to_owned();
    let reset = (look != rest).then(|| {
        button(SharedString::from(format!("sun-reset-{id}")), "AS SHIPPED", false, LIT, l).w(px(120.)).h(px(26.)).tooltip(tip("Its knobs back as shipped, the lock let go")).on_click(cx.listener(move |this, _, _, cx| {
            apply_sun(&this.desk, &id_reset, move |s| *s = rest);
            cx.notify();
        }))
    });
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(head("Its light", "kept for this Sun as a scene and as a background · 1 is as Lumen draws it", l))
        .child(div().flex().gap(px(8.)).child(lock_b).children(reset))
        .child(row_)
}
