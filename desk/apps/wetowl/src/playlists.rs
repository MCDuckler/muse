//! This person's playlists made, renamed and deleted (the sidebar's + and a playlist's right
//! click): a small sheet asks for the name, or whether to delete; the house does it.
use gpui::{AnyElement, App, Context, Entity, FontWeight, MouseButton, Pixels, Point, SharedString, Window, div, prelude::*, px, rgb, rgba};
use lumen_ui::controls::{capsule, symbol, tip};
use lumen_ui::input::{InputEvent, TextInput};
use lumen_ui::menu::{self, Item};
use lumen_ui::{chrome, theme::*};

use crate::{Page, WetOwl, lock};

/// What the sheet asks.
pub enum Ask {
    New,
    Rename(i64),
    Delete(i64, String),
    /// The equalizer's curve kept as a preset of this person's.
    EqPreset,
}

pub struct Prompt {
    pub ask: Ask,
    pub field: Entity<TextInput>,
}

#[derive(Clone, PartialEq, Debug)]
pub enum PlOp {
    New,
    Rename(i64, String),
    Delete(i64, String),
}

#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = wetowl, no_json)]
pub struct PlDo(pub PlOp);

/// The sidebar's Playlists heading, with its +.
pub fn section_head(cx: &mut Context<WetOwl>) -> AnyElement {
    div()
        .flex()
        .items_center()
        .child(div().flex_1().child(chrome::sidebar_section("Playlists", false)))
        .child(
            div()
                .id("pl-new")
                .mt(px(10.))
                .mr(px(6.))
                .size(px(20.))
                .rounded(px(5.))
                .flex()
                .items_center()
                .justify_center()
                .hover(|d| d.bg(rgba(pal().hover)))
                .tooltip(tip("New Playlist"))
                .child(symbol("list-add", 12., pal().text_dim))
                .on_click(cx.listener(|this, _, window, cx| this.on_pl_do(&PlDo(PlOp::New), window, cx))),
        )
        .into_any_element()
}

/// A playlist's right click.
pub fn menu(id: i64, name: &str, at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    menu::open(window, at, vec![Item::new("Rename…", PlDo(PlOp::Rename(id, name.to_owned()))), Item::Separator, Item::new("Delete Playlist…", PlDo(PlOp::Delete(id, name.to_owned())))], cx);
}

impl WetOwl {
    pub fn on_pl_do(&mut self, a: &PlDo, window: &mut Window, cx: &mut Context<Self>) {
        let (ask, text) = match a.0.clone() {
            PlOp::New => (Ask::New, String::new()),
            PlOp::Rename(id, name) => (Ask::Rename(id), name),
            PlOp::Delete(id, name) => (Ask::Delete(id, name), String::new()),
        };
        self.open_name_prompt(ask, &text, window, cx);
    }

    /// The sheet asking `ask`, its field holding `text`.
    pub fn open_name_prompt(&mut self, ask: Ask, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let hint = if matches!(ask, Ask::EqPreset) { "Preset name" } else { "Playlist name" };
        let text = text.to_owned();
        let field = cx.new(|cx| TextInput::new(text, hint, cx));
        cx.subscribe_in(&field, window, |this, _, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Submit) {
                this.pl_prompt_done(true, cx);
            }
        })
        .detach();
        let f = gpui::Focusable::focus_handle(field.read(cx), cx);
        window.focus(&f, cx);
        self.pl_prompt = Some(Prompt { ask, field });
        cx.notify();
    }

    fn pl_prompt_done(&mut self, ok: bool, cx: &mut Context<Self>) {
        let Some(p) = self.pl_prompt.take() else { return };
        cx.notify();
        if !ok {
            return;
        }
        let name = p.field.read(cx).text().trim().to_string();
        let refresh = |this: &mut WetOwl| lock(&this.desk).refresh_playlists();
        match p.ask {
            Ask::New if !name.is_empty() => {
                self.ask_house(cx, move |h| h.create_playlist(&name), move |this, r| match r {
                    Ok(pl) => {
                        refresh(this);
                        this.toast(format!("“{}” made", pl.name));
                    }
                    Err(e) => this.toast(format!("Not made: {e}")),
                });
            }
            Ask::Rename(id) if !name.is_empty() => {
                let n2 = name.clone();
                self.ask_house(cx, move |h| h.rename_playlist(id, &name), move |this, r| match r {
                    Ok(()) => {
                        refresh(this);
                        if matches!(this.page, Page::Playlist { id: pid, .. } if pid == id) {
                            this.page = Page::Playlist { id, name: n2.clone() };
                        }
                    }
                    Err(e) => this.toast(format!("Not renamed: {e}")),
                });
            }
            Ask::EqPreset if !name.is_empty() => {
                let mut d = lock(&self.desk);
                let p = d.audio_view().prefs;
                d.keep_eq_preset(&name, Some(p.eq_gains));
                d.set_listen_eq(p.eq_on, p.eq_gains, p.eq_preamp, &name);
            }
            Ask::Delete(id, name) => {
                self.ask_house(cx, move |h| h.delete_playlist(id), move |this, r| match r {
                    Ok(()) => {
                        refresh(this);
                        if matches!(this.page, Page::Playlist { id: pid, .. } if pid == id) {
                            this.page = Page::ListenNow;
                        }
                        this.toast(format!("“{name}” deleted"));
                    }
                    Err(e) => this.toast(format!("Not deleted: {e}")),
                });
            }
            _ => {}
        }
    }
}

/// The sheet, over the window, while it asks.
pub fn prompt_view(this: &mut WetOwl, cx: &mut Context<WetOwl>) -> Option<AnyElement> {
    let p = this.pl_prompt.as_ref()?;
    let (title, ok, danger) = match &p.ask {
        Ask::New => ("New Playlist".to_owned(), "Create", false),
        Ask::Rename(_) => ("Rename Playlist".to_owned(), "Rename", false),
        Ask::Delete(_, name) => (format!("Delete “{name}”?"), "Delete", true),
        Ask::EqPreset => ("Save Preset".to_owned(), "Save", false),
    };
    let body = match &p.ask {
        Ask::Delete(..) => div().text_size(px(13.)).text_color(rgb(pal().text_dim)).child("The playlist goes from the house; its songs stay.").into_any_element(),
        _ => div().h(px(32.)).px(px(10.)).rounded(px(8.)).bg(rgba(pal().field_bg)).flex().items_center().child(p.field.clone()).into_any_element(),
    };
    Some(
        div()
            .id("pl-scrim")
            .absolute()
            .inset_0()
            .bg(gpui::black().opacity(0.3))
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.pl_prompt_done(false, cx)))
            .child(
                div()
                    .id("pl-sheet")
                    .occlude()
                    .w(px(360.))
                    .p(px(20.))
                    .flex()
                    .flex_col()
                    .gap(px(14.))
                    .rounded(px(14.))
                    .bg(rgba(pal().menu_solid))
                    .border_1()
                    .border_color(rgba(pal().separator))
                    .shadow_lg()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(div().text_size(px(15.)).font_weight(FontWeight::BOLD).child(title))
                    .child(body)
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(8.))
                            .child(capsule("pl-cancel").px(px(14.)).child(div().text_size(px(13.)).child("Cancel")).on_click(cx.listener(|this, _, _, cx| this.pl_prompt_done(false, cx))))
                            .child(
                                capsule(SharedString::from("pl-ok"))
                                    .px(px(14.))
                                    .bg(rgb(if danger { pal().danger } else { pal().accent }))
                                    .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(0xffffff)).child(ok))
                                    .on_click(cx.listener(|this, _, _, cx| this.pl_prompt_done(true, cx))),
                            ),
                    ),
            )
            .into_any_element(),
    )
}
