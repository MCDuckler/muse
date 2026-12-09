//! A scene's page in the Rotation (its styles, its looks one by one, its camera).
use gpui::{AnyElement, Context, prelude::*, px};
use wo_deskcore::Snapshot;

use crate::booth::{LIT, Look, button, panel, words};
use crate::WetOwl;

pub fn room(this: &mut WetOwl, _snap: &Snapshot, id: &str, l: Look, cx: &mut Context<WetOwl>) -> AnyElement {
    let _ = this;
    panel(l)
        .flex_1()
        .p(px(14.))
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(button("scene-back", "‹ ROTATION", false, LIT, l).w(px(110.)).h(px(24.)).on_click(cx.listener(|this, _, _, cx| {
            this.show_scene = None;
            cx.notify();
        })))
        .child(words(id.to_owned(), 15., l.text))
        .into_any_element()
}
