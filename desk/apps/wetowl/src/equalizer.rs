//! The equalizer, as the Android app has it: ten bands an octave apart, a preamp, the
//! presets that come with it and this person's own. The curve drawn is what the engine
//! does (the same filters, their response summed); a band's handle is dragged up or down.
use gpui::{AnyElement, Bounds, Context, Div, FontWeight, Hsla, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathBuilder, Pixels, SharedString, Window, canvas, div, fill, point, prelude::*, px, rgb, rgba, size};
use lumen_ui::theme::*;
use wo_deskcore::audio::{EQ_HZ, EQ_PRESETS};

use crate::library::{dim, h1};
use crate::{SharedDesk, WetOwl, lock};

/// How far a band goes either way, dB.
const RANGE: f32 = 12.0;

/// One RBJ section's magnitude at `f`, dB (as the engine designs it: dsp.h).
fn section_db(i: usize, db: f32, f: f64, rate: f64) -> f64 {
    if db == 0.0 {
        return 0.0;
    }
    // (the shelves' corners half an octave in, as dsp.h has them)
    let hz = match i {
        0 => EQ_HZ[0] as f64 * std::f64::consts::SQRT_2,
        9 => EQ_HZ[9] as f64 / std::f64::consts::SQRT_2,
        _ => EQ_HZ[i] as f64,
    };
    let f0 = hz.min(rate * 0.45);
    let a = 10f64.powf(db as f64 / 40.0);
    let w = 2.0 * std::f64::consts::PI * f0 / rate;
    let (c, s) = (w.cos(), w.sin());
    let (b0, b1, b2, a0, a1, a2);
    if i == 0 || i == 9 {
        let al = s / 2.0 * 2f64.sqrt();
        let k = 2.0 * a.sqrt() * al;
        if i == 9 {
            b0 = a * ((a + 1.0) + (a - 1.0) * c + k);
            b1 = -2.0 * a * ((a - 1.0) + (a + 1.0) * c);
            b2 = a * ((a + 1.0) + (a - 1.0) * c - k);
            a0 = (a + 1.0) - (a - 1.0) * c + k;
            a1 = 2.0 * ((a - 1.0) - (a + 1.0) * c);
            a2 = (a + 1.0) - (a - 1.0) * c - k;
        } else {
            b0 = a * ((a + 1.0) - (a - 1.0) * c + k);
            b1 = 2.0 * a * ((a - 1.0) - (a + 1.0) * c);
            b2 = a * ((a + 1.0) - (a - 1.0) * c - k);
            a0 = (a + 1.0) + (a - 1.0) * c + k;
            a1 = -2.0 * ((a - 1.0) + (a + 1.0) * c);
            a2 = (a + 1.0) + (a - 1.0) * c - k;
        }
    } else {
        let al = s / (2.0 * 1.41);
        b0 = 1.0 + al * a;
        b1 = -2.0 * c;
        b2 = 1.0 - al * a;
        a0 = 1.0 + al / a;
        a1 = -2.0 * c;
        a2 = 1.0 - al / a;
    }
    // |H(e^jw)| at f
    let wf = 2.0 * std::f64::consts::PI * f / rate;
    let (c1, s1, c2, s2) = (wf.cos(), wf.sin(), (2.0 * wf).cos(), (2.0 * wf).sin());
    let (nr, ni) = (b0 + b1 * c1 + b2 * c2, -(b1 * s1 + b2 * s2));
    let (dr, di) = (a0 + a1 * c1 + a2 * c2, -(a1 * s1 + a2 * s2));
    10.0 * ((nr * nr + ni * ni) / (dr * dr + di * di)).log10()
}

/// The whole curve's gain at `f`, dB (the preamp in).
pub fn response(gains: &[f32; 10], pre: f32, f: f64) -> f64 {
    pre as f64 + (0..10).map(|i| section_db(i, gains[i], f, 48000.0)).sum::<f64>()
}

fn label(hz: f32) -> String {
    if hz >= 1000.0 { format!("{}k", hz / 1000.0) } else { format!("{}", hz.round()) }
}

thread_local! {
    /// The band being dragged.
    static BAND: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

/// The curve and its ten handles: a press near a band takes it, a drag moves it.
fn curve(desk: SharedDesk, gains: [f32; 10], pre: f32, on: bool) -> gpui::Canvas<()> {
    canvas(
        |_, _, _| (),
        move |b: Bounds<Pixels>, _, window: &mut Window, _| {
            let (x0, w, y0, h) = (f32::from(b.origin.x), f32::from(b.size.width), f32::from(b.origin.y), f32::from(b.size.height));
            let pad = 14.0;
            let y_of = |db: f64| y0 + pad + (h - 2.0 * pad) * (0.5 - (db as f32 / (2.0 * RANGE)).clamp(-0.5, 0.5));
            // band i at the middle of its tenth; the axis is octaves (log), so straight
            let x_of_oct = |oct: f64| x0 + w * ((oct as f32 + 0.5) / 10.0);
            let hz_of = |x: f32| 31.25 * 2f64.powf(((x - x0) / w * 10.0 - 0.5) as f64);
            // the grid: 0 dB, ±6, ±12
            let mut line: Hsla = rgba(pal().hairline).into();
            for db in [-12.0, -6.0, 0.0, 6.0, 12.0] {
                let y = y_of(db);
                line.a = if db == 0.0 { 0.9 } else { 0.45 };
                window.paint_quad(fill(Bounds::new(point(px(x0), px(y)), size(px(w), px(1.))), line));
            }
            for i in 0..10 {
                let x = x_of_oct(i as f64);
                line.a = 0.3;
                window.paint_quad(fill(Bounds::new(point(px(x), px(y0 + pad)), size(px(1.), px(h - 2.0 * pad))), line));
            }
            // the response, under it a wash
            let ink: Hsla = if on { rgb(pal().accent).into() } else { rgb(pal().text_dim).into() };
            let steps = (w as usize / 3).max(40);
            let pts: Vec<(f32, f32)> = (0..=steps)
                .map(|k| {
                    let x = x0 + w * k as f32 / steps as f32;
                    (x, y_of(response(&gains, pre, hz_of(x))))
                })
                .collect();
            let mut wash = PathBuilder::fill();
            wash.move_to(point(px(pts[0].0), px(y_of(0.0))));
            for &(x, y) in &pts {
                wash.line_to(point(px(x), px(y)));
            }
            wash.line_to(point(px(pts[pts.len() - 1].0), px(y_of(0.0))));
            if let Ok(p) = wash.build() {
                let mut c = ink;
                c.a = 0.14;
                window.paint_path(p, c);
            }
            let mut stroke = PathBuilder::stroke(px(2.5));
            stroke.move_to(point(px(pts[0].0), px(pts[0].1)));
            for &(x, y) in &pts[1..] {
                stroke.line_to(point(px(x), px(y)));
            }
            if let Ok(p) = stroke.build() {
                window.paint_path(p, ink);
            }
            // the handles: where each band is set
            for (i, g) in gains.iter().enumerate() {
                let (x, y) = (x_of_oct(i as f64), y_of(*g as f64));
                let held = BAND.get() == Some(i);
                let r = if held { 9.0 } else { 7.0 };
                window.paint_quad(fill(Bounds::new(point(px(x - r), px(y - r)), size(px(2.0 * r), px(2.0 * r))), rgb(0xffffff)).corner_radii(px(r)).border_widths(px(2.5)).border_color(ink));
            }
            let db_at = move |y: f32| (((y0 + pad + (h - 2.0 * pad) / 2.0) - y) / (h - 2.0 * pad) * 2.0 * RANGE).clamp(-RANGE, RANGE);
            let set = move |desk: &SharedDesk, i: usize, y: f32| {
                let mut d = lock(desk);
                let p = d.audio_view().prefs;
                let mut g = p.eq_gains;
                // half decibels: a handle lands where the eye reads it
                g[i] = (db_at(y) * 2.0).round() / 2.0;
                d.set_listen_eq(true, g, p.eq_preamp, "");
            };
            let (d1, d2) = (desk.clone(), desk.clone());
            window.on_mouse_event(move |e: &MouseDownEvent, phase, window, _| {
                if phase.bubble() && e.button == MouseButton::Left && b.contains(&e.position) {
                    let i = (((f32::from(e.position.x) - x0) / w * 10.0).floor() as i32).clamp(0, 9) as usize;
                    BAND.set(Some(i));
                    set(&d1, i, f32::from(e.position.y));
                    window.refresh();
                }
            });
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, _| {
                if phase.bubble()
                    && let Some(i) = BAND.get()
                {
                    if e.pressed_button == Some(MouseButton::Left) {
                        set(&d2, i, f32::from(e.position.y));
                    } else {
                        BAND.set(None);
                    }
                    window.refresh();
                }
            });
            window.on_mouse_event(move |e: &MouseUpEvent, phase, window, _| {
                if phase.bubble() && e.button == MouseButton::Left && BAND.get().is_some() {
                    BAND.set(None);
                    window.refresh();
                }
            });
        },
    )
    .h(px(260.))
    .w_full()
}

/// A switch: on, the accent; the knob slides.
pub fn switch(id: impl Into<gpui::ElementId>, on: bool) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .w(px(42.))
        .h(px(24.))
        .flex_none()
        .rounded_full()
        .p(px(2.))
        .cursor_pointer()
        .bg(if on { rgb(pal().accent) } else { rgba(pal().pressed) })
        .flex()
        .when(on, |d| d.justify_end())
        .child(div().size(px(20.)).rounded_full().bg(rgb(0xffffff)).shadow_sm())
}

fn chip(id: SharedString, label: String, on: bool) -> gpui::Stateful<Div> {
    crate::library::pill(id).px(px(12.)).when(on, |d| d.bg(rgb(pal().accent))).child(div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(rgb(if on { 0xffffff } else { pal().text })).child(label))
}

pub fn view(this: &mut WetOwl, _window: &mut Window, cx: &mut Context<WetOwl>) -> AnyElement {
    let p = lock(&this.desk).audio_view().prefs;
    let (on, gains, pre, preset) = (p.eq_on, p.eq_gains, p.eq_preamp, p.eq_preset.clone());
    let desk = this.desk.clone();

    let head = div()
        .flex()
        .items_center()
        .gap(px(14.))
        .child(h1("Equalizer"))
        .child(div().flex_1())
        .child(dim(if on { "On" } else { "Off" }, 13.))
        .child(switch("eq-on", on).on_click(cx.listener(move |this, _, _, cx| {
            let mut d = lock(&this.desk);
            let p = d.audio_view().prefs;
            d.set_listen_eq(!p.eq_on, p.eq_gains, p.eq_preamp, &p.eq_preset);
            cx.notify();
        })));

    // the presets: those that come with it, then this person's; one set by hand is "Custom"
    let mut chips = div().flex().flex_wrap().gap(px(6.));
    let all: Vec<(String, [f32; 10], bool)> = EQ_PRESETS.iter().map(|(n, g)| (n.to_string(), *g, false)).chain(p.eq_custom.iter().map(|(n, g)| (n.clone(), *g, true))).collect();
    for (i, (name, g, mine)) in all.into_iter().enumerate() {
        let lit = preset == name;
        let n2 = name.clone();
        let mut c = chip(SharedString::from(format!("eq-p-{i}")), name.clone(), lit).on_click(cx.listener(move |this, _, _, cx| {
            let mut d = lock(&this.desk);
            let p = d.audio_view().prefs;
            d.set_listen_eq(true, g, p.eq_preamp, &n2);
            cx.notify();
        }));
        if mine {
            let n3 = name.clone();
            c = c.on_mouse_down(MouseButton::Right, move |e: &MouseDownEvent, window, cx| {
                lumen_ui::menu::open(window, e.position, vec![lumen_ui::menu::Item::new(format!("Delete “{n3}”"), EqDo(EqOp::Delete(n3.clone())))], cx);
            });
        }
        chips = chips.child(c);
    }
    if preset.is_empty() {
        chips = chips.child(chip("eq-custom".into(), "Custom".into(), true)).child(
            crate::library::pill("eq-save").px(px(12.)).child(div().text_size(px(12.)).text_color(rgb(pal().accent)).child("Save as Preset…")).on_click(cx.listener(|this, _, window, cx| this.on_eq_do(&EqDo(EqOp::Save), window, cx))),
        );
    }

    let labels = div().flex().children(EQ_HZ.iter().zip(gains).map(|(hz, g)| {
        div().flex_1().flex().flex_col().items_center().child(div().text_size(px(11.)).font_weight(FontWeight::SEMIBOLD).child(label(*hz))).child(dim(format!("{g:+.1}"), 11.))
    }));
    let scale = div().w(px(34.)).h(px(260.)).flex().flex_col().justify_between().py(px(7.)).children(["+12", "+6", "0", "−6", "−12"].map(|t| dim(t, 10.).text_right()));

    let pre_frac = (pre + RANGE) / (2.0 * RANGE);
    let preamp = div()
        .flex()
        .items_center()
        .gap(px(14.))
        .child(div().w(px(70.)).text_size(px(13.)).font_weight(FontWeight::MEDIUM).child("Preamp"))
        .child(
            crate::music::slider("eq-pre", pre_frac, move |f| {
                let mut d = lock(&desk);
                let p = d.audio_view().prefs;
                d.set_listen_eq(p.eq_on, p.eq_gains, ((f * 2.0 - 1.0) * RANGE * 2.0).round() / 2.0, &p.eq_preset);
            })
            .flex_1(),
        )
        .child(dim(format!("{pre:+.1} dB"), 12.).w(px(60.)).text_right());

    // the loudest the curve gets: past 0 dB, the limiter holds it (a hint to lower the preamp)
    let peak = (0..200).map(|k| response(&gains, pre, 20.0 * 1000f64.powf(k as f64 / 199.0))).fold(f64::MIN, f64::max);
    let hint = if on && peak > 3.0 { Some(format!("The curve goes {peak:+.0} dB at its highest: lower the preamp by about that much if it sounds squashed.")) } else { None };

    div()
        .id("eq-page")
        .size_full()
        .overflow_y_scroll()
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(22.))
                .p(px(26.))
                .max_w(px(980.))
                .child(head)
                .child(dim("Shapes everything the music player and the booth send out. The same curve as on the phone app: ten bands an octave apart.", 13.))
                .child(chips)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .p(px(16.))
                        .rounded(px(14.))
                        .bg(rgba(pal().hover))
                        .when(!on, |d| d.opacity(0.6))
                        .child(div().flex().gap(px(8.)).child(scale).child(div().flex_1().child(curve(this.desk.clone(), gains, pre, on))))
                        .child(div().pl(px(42.)).child(labels)),
                )
                .child(preamp)
                .children(hint.map(|h| dim(h, 12.)))
                .child(
                    div().flex().child(
                        crate::library::pill("eq-reset").px(px(14.)).child(div().text_size(px(12.)).child("Reset to Flat")).on_click(cx.listener(|this, _, _, cx| {
                            let mut d = lock(&this.desk);
                            let on = d.audio_view().prefs.eq_on;
                            d.set_listen_eq(on, [0.0; 10], 0.0, "Flat");
                            cx.notify();
                        })),
                    ),
                ),
        )
        .into_any_element()
}

#[derive(Clone, PartialEq, Debug)]
pub enum EqOp {
    Save,
    Delete(String),
}

#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = wetowl, no_json)]
pub struct EqDo(pub EqOp);

impl WetOwl {
    pub fn on_eq_do(&mut self, a: &EqDo, window: &mut Window, cx: &mut Context<Self>) {
        match &a.0 {
            EqOp::Delete(name) => {
                let mut d = lock(&self.desk);
                d.keep_eq_preset(name, None);
                if d.audio_view().prefs.eq_preset == *name {
                    let p = d.audio_view().prefs;
                    d.set_listen_eq(p.eq_on, p.eq_gains, p.eq_preamp, "");
                }
            }
            // named in the playlists' sheet (one text field, its own title)
            EqOp::Save => self.open_name_prompt(crate::playlists::Ask::EqPreset, "", window, cx),
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn flat_is_flat_and_a_band_peaks_where_it_is() {
        let flat = [0.0; 10];
        assert!(super::response(&flat, 0.0, 1000.0).abs() < 1e-9);
        let mut g = flat;
        g[5] = 6.0;
        assert!((super::response(&g, 0.0, 1000.0) - 6.0).abs() < 0.05);
        assert!(super::response(&g, 0.0, 31.25).abs() < 0.2);
        g = flat;
        g[0] = -6.0;
        assert!((super::response(&g, 0.0, 4.0) + 6.0).abs() < 0.3);
        assert!((super::response(&g, 0.0, 31.25) + 6.0).abs() < 1.5);
    }
}
