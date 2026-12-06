//! The Listen page: plain listening, big. A list played in order (any shelf: "Play the
//! shelf") with its cover, title and artist, a scrubber, the transport (shuffle, back,
//! play/pause, next, repeat, the crossfade between records) and what comes next; a click on
//! one of those plays it now. Space, ← →, ⌘← ⌘→ on this page are the player's (main.rs).
use eframe::egui::{self, Align2, Color32, ColorImage, CornerRadius, Painter, Rect, Sense, TextureOptions, Ui, pos2, vec2};
use wo_deskcore::{Desk, Repeat, Snapshot};

use crate::App;
use crate::ui::icons::Icon;
use crate::ui::kit::{self, Btn};
use crate::ui::motion;
use crate::ui::tokens::{self as t, mix};

fn mmss(s: f64) -> String {
    let s = s.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

impl App {
    pub(crate) fn listen_page(&mut self, desk: &mut Desk, ui: &mut Ui, p: &Painter, r: Rect, s: &Snapshot) {
        kit::panel(p, r, false);
        let inner = r.shrink(28.0);
        let Some(pl) = s.player.clone() else {
            // Nothing in order: say so, and offer the shelf that is open.
            let c = inner.center();
            kit::text(p, pos2(c.x, c.y - 40.0), Align2::CENTER_CENTER, "Nothing playing in order", 22.0, "", t::text());
            kit::text(p, pos2(c.x, c.y - 10.0), Align2::CENTER_CENTER, "Play the shelf that is open from its first record, one after the other: plain listening, no mixing.", 13.0, "", t::soft());
            let b = Rect::from_center_size(pos2(c.x, c.y + 34.0), vec2(180.0, 36.0));
            if Btn::new("Play the shelf").icon(Icon::Play).show(ui, p, b, "listen-shelf").clicked() {
                desk.play_shelf(None);
            }
            return;
        };

        // the cover: as big as fits on the left
        let side = (inner.height() - 250.0).min(inner.width() * 0.42).clamp(160.0, 460.0);
        let cover_r = Rect::from_min_size(pos2(inner.left(), inner.top() + 4.0), vec2(side, side));
        let rid = pl.record.id;
        if self.listen_cover.as_ref().is_none_or(|(id, _)| *id != rid) {
            self.listen_cover = desk.cover(&pl.record).map(|c| {
                let img = ColorImage::from_rgba_unmultiplied([c.side as usize, c.side as usize], &c.rgba);
                (rid, ui.ctx().load_texture(format!("listen cover {rid}"), img, TextureOptions::LINEAR))
            });
        }
        match &self.listen_cover {
            Some((_, tex)) => {
                p.rect_filled(cover_r.translate(vec2(0.0, 6.0)).expand(2.0), CornerRadius::same(14), Color32::from_black_alpha(70));
                egui::Image::new(tex).corner_radius(CornerRadius::same(12)).paint_at(ui, cover_r);
            }
            None => {
                let rgb = pl.record.cover_rgb.unwrap_or(0x30343C);
                let c = Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8);
                p.rect_filled(cover_r, CornerRadius::same(12), mix(c, Color32::from_rgb(0x1C, 0x1E, 0x23), 0.35));
                kit::text(p, cover_r.center(), Align2::CENTER_CENTER, "♪", side * 0.3, "", t::soft());
            }
        }

        // the record, the scrubber and the transport, under the cover
        let col_w = side.max(360.0);
        let x0 = cover_r.left();
        let mut y = cover_r.bottom() + 26.0;
        kit::clipped(p, pos2(x0, y), &pl.record.title, 22.0, "", t::text(), col_w);
        y += 26.0;
        let sub = if pl.record.artist.is_empty() { pl.name.clone() } else { format!("{}  ·  {}", pl.record.artist, pl.name) };
        kit::clipped(p, pos2(x0, y), &sub, 14.0, "", t::soft(), col_w);
        y += 26.0;

        let track = Rect::from_min_size(pos2(x0, y), vec2(col_w, 6.0));
        let hit = track.expand2(vec2(0.0, 9.0));
        let resp = ui.interact(hit, ui.scope_id().with("listen-scrub"), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::PointingHand);
        let len = pl.length.max(1.0);
        let mut at = (pl.position / len).clamp(0.0, 1.0) as f32;
        if let Some(pos) = resp.interact_pointer_pos().filter(|_| resp.dragged() || resp.clicked()) {
            at = ((pos.x - track.left()) / track.width()).clamp(0.0, 1.0);
            if resp.drag_stopped() || resp.clicked() {
                desk.list_seek(at as f64 * len);
            }
        }
        let grow = motion::tween_bool(ui.ctx(), resp.id.with("grow"), resp.hovered() || resp.dragged(), motion::QUICK, motion::STANDARD);
        let th = 4.0 + 3.0 * grow;
        let tr = Rect::from_center_size(track.center(), vec2(track.width(), th));
        p.rect_filled(tr, CornerRadius::same(4), Color32::from_white_alpha(30));
        p.rect_filled(Rect::from_min_max(tr.min, pos2(tr.left() + tr.width() * at, tr.bottom())), CornerRadius::same(4), t::text());
        y += 22.0;
        kit::text(p, pos2(x0, y), Align2::LEFT_CENTER, &mmss(at as f64 * len), 11.5, "mono", t::soft());
        kit::text(p, pos2(x0 + col_w, y), Align2::RIGHT_CENTER, &format!("-{}", mmss(len - at as f64 * len)), 11.5, "mono", t::soft());
        y += 30.0;

        // transport: shuffle · back · play · next · repeat, the fade at the end
        let cx = x0 + col_w / 2.0;
        let btn = |dx: f32, w: f32| Rect::from_center_size(pos2(cx + dx, y), vec2(w, w));
        if Btn::new("").icon(Icon::Shuffle).quiet().on(pl.shuffle).show(ui, p, btn(-140.0, 34.0), "listen-shuffle").on_hover_text("Shuffle the rest of the list").clicked() {
            desk.list_set_shuffle(!pl.shuffle);
        }
        if Btn::new("").icon(Icon::Previous).quiet().show(ui, p, btn(-72.0, 40.0), "listen-back").on_hover_text("Back  (⌘←)").clicked() {
            desk.list_back();
        }
        let (pi, tip) = if pl.playing { (Icon::Pause, "Pause  (Space)") } else { (Icon::Play, "Play  (Space)") };
        if Btn::new("").icon(pi).on(true).show(ui, p, btn(0.0, 54.0), "listen-play").on_hover_text(tip).clicked() {
            desk.list_toggle_play();
        }
        if Btn::new("").icon(Icon::Next).quiet().show(ui, p, btn(72.0, 40.0), "listen-next").on_hover_text("Next  (⌘→)").clicked() {
            desk.list_next();
        }
        let (next, rtip) = match pl.repeat {
            Repeat::Off => (Repeat::All, "Repeat: off"),
            Repeat::All => (Repeat::One, "Repeat: the whole list"),
            Repeat::One => (Repeat::Off, "Repeat: this record"),
        };
        if Btn::new(if pl.repeat == Repeat::One { "1" } else { "" }).icon(Icon::Loop).quiet().on(pl.repeat != Repeat::Off).size(9.0).show(ui, p, btn(140.0, 34.0), "listen-repeat").on_hover_text(rtip).clicked() {
            desk.list_set_repeat(next);
        }
        let fade = if pl.fade <= 0.05 { "Gapless".to_owned() } else { format!("Crossfade {:.0} s", pl.fade) };
        let fr = Rect::from_center_size(pos2(cx, y + 44.0), vec2(130.0, 26.0));
        if Btn::new(&fade).quiet().size(11.0).show(ui, p, fr, "listen-fade").on_hover_text("Between records: gapless, or a crossfade of 3 or 6 s").clicked() {
            desk.list_set_fade(if pl.fade <= 0.05 { 3.0 } else if pl.fade <= 3.5 { 6.0 } else { 0.0 });
        }

        // the room's level (the master knob: unity at three quarters)
        let vy = y + 82.0;
        let vt = Rect::from_min_size(pos2(cx - 110.0, vy - 2.0), vec2(220.0, 4.0));
        kit::text(p, pos2(vt.left() - 12.0, vy), Align2::RIGHT_CENTER, "−", 14.0, "", t::soft());
        kit::text(p, pos2(vt.right() + 12.0, vy), Align2::LEFT_CENTER, "+", 14.0, "", t::soft());
        let vresp = ui.interact(vt.expand2(vec2(6.0, 10.0)), ui.scope_id().with("listen-vol"), Sense::click_and_drag()).on_hover_text("The room's level (the master)");
        let mut lv = s.master_level;
        if let Some(pos) = vresp.interact_pointer_pos().filter(|_| vresp.dragged() || vresp.clicked()) {
            lv = ((pos.x - vt.left()) / vt.width()).clamp(0.0, 1.0);
            desk.set_master_level(lv);
        }
        p.rect_filled(vt, CornerRadius::same(2), Color32::from_white_alpha(30));
        p.rect_filled(Rect::from_min_max(vt.min, pos2(vt.left() + vt.width() * lv, vt.bottom())), CornerRadius::same(2), t::soft());
        p.circle_filled(pos2(vt.left() + vt.width() * lv, vt.center().y), 7.0, t::text());

        // up next, on the right
        let list_r = Rect::from_min_max(pos2(cover_r.left() + col_w + 48.0, inner.top()), inner.max);
        if list_r.width() < 220.0 {
            return;
        }
        kit::label(p, pos2(list_r.left(), list_r.top() + 10.0), Align2::LEFT_CENTER, "Up next");
        kit::text(p, pos2(list_r.right(), list_r.top() + 10.0), Align2::RIGHT_CENTER, &format!("{} / {}", pl.at + 1, pl.len), 11.5, "mono", t::soft());
        let row_h = 46.0;
        let mut ry = list_r.top() + 30.0;
        if pl.upcoming.is_empty() {
            kit::text(p, pos2(list_r.left(), ry + 14.0), Align2::LEFT_CENTER, "That's the last one", 13.0, "", t::soft());
        }
        for (n, (i, rec)) in pl.upcoming.iter().enumerate() {
            if ry + row_h > list_r.bottom() {
                break;
            }
            let rr = Rect::from_min_size(pos2(list_r.left(), ry), vec2(list_r.width(), row_h - 4.0));
            let resp = ui.interact(rr, ui.scope_id().with(("listen-next-row", n)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Play it now");
            let h = motion::tween_bool(ui.ctx(), resp.id.with("h"), resp.hovered(), motion::QUICK, motion::STANDARD);
            if h > 0.01 {
                p.rect_filled(rr, CornerRadius::same(8), Color32::from_white_alpha((14.0 * h) as u8));
            }
            let sw = rec.cover_rgb.map(|c| Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)).unwrap_or(Color32::from_rgb(0x3A, 0x3E, 0x47));
            p.rect_filled(Rect::from_min_size(pos2(rr.left() + 8.0, rr.top() + 7.0), vec2(28.0, 28.0)), CornerRadius::same(5), sw);
            let tx = rr.left() + 46.0;
            let room = rr.width() - 46.0 - 56.0;
            kit::clipped(p, pos2(tx, rr.top() + 14.0), &rec.title, 13.5, "", t::text(), room);
            kit::clipped(p, pos2(tx, rr.top() + 31.0), &rec.artist, 11.5, "", t::soft(), room);
            kit::text(p, pos2(rr.right() - 10.0, rr.center().y), Align2::RIGHT_CENTER, &mmss(rec.seconds as f64), 11.5, "mono", t::soft());
            if resp.clicked() {
                desk.play_at(*i);
            }
            let mut out = false;
            resp.context_menu(|ui| {
                if ui.button("Play now").clicked() {
                    desk.play_at(*i);
                    ui.close();
                }
                if ui.button("Remove from Up Next").clicked() {
                    out = true;
                    ui.close();
                }
            });
            if out {
                desk.list_remove(*i);
                break;
            }
            ry += row_h;
        }
    }
}
