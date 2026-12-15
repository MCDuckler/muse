//! Edit Details: a song's title, artists, album and year put right by hand (the house keeps
//! them for everybody: tags from an upload are a suggestion, not a fact).
use gpui::{AnyElement, Context, Entity, FontWeight, MouseButton, SharedString, Window, div, prelude::*, px, rgb, rgba};
use lumen_ui::controls::capsule;
use lumen_ui::input::TextInput;
use lumen_ui::theme::pal;
use wo_deskcore::Record;

use crate::WetOwl;

pub struct EditSheet {
    id: i64,
    title: Entity<TextInput>,
    artists: Entity<TextInput>,
    album: Entity<TextInput>,
    year: Entity<TextInput>,
    busy: bool,
}

impl WetOwl {
    pub fn open_edit_details(&mut self, rec: &Record, window: &mut Window, cx: &mut Context<Self>) {
        let title = cx.new(|cx| TextInput::new(rec.title.clone(), "Title", cx));
        let artists = cx.new(|cx| TextInput::new(rec.artist.clone(), "Artists, with commas between", cx));
        let album = cx.new(|cx| TextInput::new(rec.tags.album.clone(), "Album", cx));
        let year = cx.new(|cx| TextInput::new("", "Year (as it is if empty)", cx));
        // only the field with the caret shows its words picked
        for e in [&artists, &album] {
            e.update(cx, |t, cx| {
                let n = t.text().len();
                t.select(n..n, cx);
            });
        }
        let f = gpui::Focusable::focus_handle(title.read(cx), cx);
        window.focus(&f, cx);
        self.edit_sheet = Some(EditSheet { id: rec.id, title, artists, album, year, busy: false });
        cx.notify();
    }

    fn edit_details_done(&mut self, save: bool, cx: &mut Context<Self>) {
        let Some(s) = self.edit_sheet.as_mut() else { return };
        if !save {
            self.edit_sheet = None;
            cx.notify();
            return;
        }
        let text = |e: &Entity<TextInput>, cx: &Context<Self>| e.read(cx).text().trim().to_string();
        let (title, artists, album, year) = (text(&s.title, cx), text(&s.artists, cx), text(&s.album, cx), text(&s.year, cx));
        if title.is_empty() {
            self.toast("A song needs a title");
            return;
        }
        let mut body = serde_json::json!({
            "title": title,
            "artists": artists.split(',').map(str::trim).filter(|a| !a.is_empty()).collect::<Vec<_>>(),
            "album": if album.is_empty() { serde_json::Value::Null } else { album.into() },
        });
        if !year.is_empty() {
            match year.parse::<i32>() {
                Ok(y) if (1800..=2200).contains(&y) => body["release_year"] = y.into(),
                _ => {
                    self.toast("The year as four digits, or empty");
                    return;
                }
            }
        }
        s.busy = true;
        let id = s.id;
        self.ask_house(cx, move |h| h.edit_track(id, &body), |this, r| match r {
            Ok(t) => {
                this.edit_sheet = None;
                this.toast(format!("“{}” is changed", t.title));
                // the pages showing it read again
                this.lib.detail.clear();
                this.reopen_list();
            }
            Err(e) => {
                if let Some(s) = this.edit_sheet.as_mut() {
                    s.busy = false;
                }
                this.toast(format!("Not changed: {e}"));
            }
        });
        cx.notify();
    }
}

fn field(label: &str, input: &Entity<TextInput>) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(div().text_size(px(11.)).text_color(rgb(pal().text_dim)).child(label.to_owned()))
        .child({
            // the whole box takes the caret, not only the words in it
            let inp = input.clone();
            div()
                .h(px(30.))
                .px(px(10.))
                .rounded(px(8.))
                .bg(rgba(pal().hover))
                .flex()
                .items_center()
                .cursor_text()
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    let f = gpui::Focusable::focus_handle(inp.read(cx), cx);
                    window.focus(&f, cx);
                })
                .child(div().flex_1().child(input.clone()))
        })
}

pub fn view(this: &mut WetOwl, cx: &mut Context<WetOwl>) -> Option<AnyElement> {
    let s = this.edit_sheet.as_ref()?;
    let busy = s.busy;
    Some(
        div()
            .id("ed-scrim")
            // over the controls: their glass (drawn above the app) left out meanwhile
            .child(lumen_ui::glass::occluder())
            .absolute()
            .inset_0()
            .bg(gpui::black().opacity(0.3))
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.edit_details_done(false, cx)))
            .child(
                div()
                    .id("ed-sheet")
                    .occlude()
                    .w(px(420.))
                    .p(px(20.))
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .rounded(px(14.))
                    .bg(rgba(pal().menu_solid))
                    .border_1()
                    .border_color(rgba(pal().separator))
                    .shadow_lg()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(div().text_size(px(15.)).font_weight(FontWeight::BOLD).child("Edit Details"))
                    .child(div().text_size(px(12.)).text_color(rgb(pal().text_dim)).child("Changed on the house, for everybody who has this song."))
                    .child(field("Title", &s.title))
                    .child(field("Artists", &s.artists))
                    .child(field("Album", &s.album))
                    .child(field("Year", &s.year))
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(8.))
                            .pt(px(4.))
                            .child(capsule("ed-cancel").px(px(14.)).child(div().text_size(px(13.)).child("Cancel")).on_click(cx.listener(|this, _, _, cx| this.edit_details_done(false, cx))))
                            .child(
                                capsule(SharedString::from("ed-ok"))
                                    .px(px(14.))
                                    .bg(rgb(pal().accent))
                                    .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(0xffffff)).child(if busy { "Saving…" } else { "Save" }))
                                    .on_click(cx.listener(|this, _, _, cx| this.edit_details_done(true, cx))),
                            ),
                    ),
            )
            .into_any_element(),
    )
}
