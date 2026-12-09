//! Music (the old Listen page): P0 shows what plays in order. The full player is P3.
use gpui::{div, prelude::*, px, rgb, Div};
use lumen_ui::theme::*;

use crate::{SharedDesk, lock};

fn mmss(s: f64) -> String {
    let s = s.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

pub fn page(desk: &SharedDesk) -> Div {
    let player = lock(desk).snapshot().player;
    let body = match player {
        None => div().text_color(rgb(pal().text_dim)).child("Nothing playing in order"),
        Some(p) => div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(div().text_size(px(22.)).child(p.record.title.clone()))
            .child(div().text_color(rgb(pal().text_dim)).child(p.record.artist.clone()))
            .child(div().text_size(px(12.)).text_color(rgb(pal().text_dim)).child(format!("{} / {}", mmss(p.position), mmss(p.length)))),
    };
    div().size_full().flex().items_center().justify_center().child(body)
}
