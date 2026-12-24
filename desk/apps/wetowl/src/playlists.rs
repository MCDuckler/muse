//! This person's playlists made, renamed and deleted (the sidebar's + and a playlist's right
//! click): a small sheet asks for the name, or whether to delete; the house does it.
use gpui::{AnyElement, Context, Entity, FontWeight, MouseButton, Pixels, Point, SharedString, Window, div, prelude::*, px, rgb, rgba};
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
    /// A folder made (and the playlist it was asked from filed in it).
    NewFolder(Option<i64>),
    RenameFolder(i64),
    DeleteFolder(i64, String),
    /// The equalizer's curve kept as a preset of this person's.
    EqPreset,
    /// A playlist kept on Spotify as well (what it takes), or each its own again.
    Keep(i64, String, wo_house::KeepPlan),
    LetGo(i64, String),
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
    /// A playlist's menu opened where it was asked (its id, name).
    Menu(i64, String, Point<Pixels>),
    Pin(i64, bool),
    /// Filed in a folder, or out of any.
    Place(i64, Option<i64>),
    NewFolder(Option<i64>),
    FolderMenu(i64, String, Point<Pixels>),
    RenameFolder(i64, String),
    DeleteFolder(i64, String),
    /// The sidebar's + : a playlist or a folder.
    AddMenu(Point<Pixels>),
    /// Shown in this order (the house's sort name).
    Sort(i64, &'static str),
    /// A picture chosen from the disk for its cover.
    Cover(i64),
    /// The drawn cover back.
    ClearCover(i64),
    /// The playlist on the service it comes from, in the browser.
    OpenThere(String),
    /// Kept on Spotify as well, or not any more.
    Keep(i64, String),
    LetGo(i64, String),
}

/// The orders a playlist can be shown in: the house's name, the menu's words.
pub const SORTS: [(&str, &str); 9] = [
    ("added_desc", "Recently Added"),
    ("added_asc", "Oldest Added"),
    ("manual", "Your Order"),
    ("title", "Title"),
    ("artist", "Artist"),
    ("album", "Album"),
    ("year", "Year"),
    ("duration", "Length"),
    ("bpm", "Tempo"),
];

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
                                .child(symbol("list-add", 12., pal().text_dim))
                .tooltip(tip("New Playlist or Folder"))
                .on_click(cx.listener(|this, e: &gpui::ClickEvent, window, cx| this.on_pl_do(&PlDo(PlOp::AddMenu(e.position())), window, cx))),
        )
        .into_any_element()
}

/// The folders and the lists that fill themselves in, as last read.
#[derive(Default)]
pub struct Shelves {
    pub folders: Vec<wo_house::Folder>,
    pub smart: Vec<wo_house::SmartList>,
    asked: bool,
    /// The folders open in the sidebar (closed until opened; kept in the prefs).
    open: Option<std::collections::HashSet<i64>>,
    /// The playlists the sidebar shows, in the order it shows them.
    pub few: Vec<i64>,
}

impl Shelves {
    fn opened(&mut self) -> &mut std::collections::HashSet<i64> {
        self.open.get_or_insert_with(|| crate::prefs::value("open_folders").and_then(|v| v.as_array().map(|a| a.iter().filter_map(|x| x.as_i64()).collect())).unwrap_or_default())
    }

    pub fn open(&self, folder: i64) -> bool {
        self.open.as_ref().is_some_and(|o| o.contains(&folder))
    }

    /// A folder opened, or closed.
    pub fn toggle(&mut self, folder: i64) {
        let open = self.opened();
        if !open.remove(&folder) {
            open.insert(folder);
        }
        crate::prefs::set_value("open_folders", open.iter().copied().collect());
    }
}

impl WetOwl {
    /// The folders and the smart lists read (once; again after a change).
    pub fn want_shelves(&mut self, cx: &mut Context<Self>) {
        // (a playlist's menu goes by what is linked)
        self.want_services(cx);
        if self.shelves.asked {
            return;
        }
        self.shelves.opened();
        self.shelves.asked = self.ask_house(cx, |h| Ok((h.folders()?, h.smart_lists().unwrap_or_default())), |this, r| {
            if let Ok((f, s)) = r {
                this.shelves.folders = f;
                this.shelves.smart = s;
            }
        });
    }

    fn shelves_changed(&mut self) {
        self.shelves.asked = false;
        lock(&self.desk).refresh_playlists();
    }

    /// The picture at `path` as playlist `id`'s cover (read and sent off the UI thread).
    pub fn set_cover_from(&mut self, id: i64, path: std::path::PathBuf, cx: &mut Context<Self>) {
        self.ask_house(
            cx,
            move |h| {
                let bytes = std::fs::read(&path).map_err(wo_house::Error::Io)?;
                h.set_playlist_cover(id, &bytes)
            },
            |this, r| match r {
                Ok(()) => {
                    this.shelves_changed();
                    this.toast("The playlist has its new cover");
                }
                Err(e) => this.toast(format!("Not changed: {e}")),
            },
        );
    }

    pub fn on_pl_do(&mut self, a: &PlDo, window: &mut Window, cx: &mut Context<Self>) {
        let (ask, text) = match a.0.clone() {
            PlOp::New => (Ask::New, String::new()),
            PlOp::Rename(id, name) => (Ask::Rename(id), name),
            PlOp::Delete(id, name) => (Ask::Delete(id, name), String::new()),
            PlOp::NewFolder(for_list) => (Ask::NewFolder(for_list), String::new()),
            PlOp::RenameFolder(id, name) => (Ask::RenameFolder(id), name),
            PlOp::DeleteFolder(id, name) => (Ask::DeleteFolder(id, name), String::new()),
            PlOp::Menu(id, name, at) => {
                let (source, both_ways, plain) = {
                    let d = lock(&self.desk);
                    let p = d.library().playlists.iter().find(|p| p.id == id);
                    (p.and_then(|p| p.source.clone()), p.is_some_and(|p| p.both_ways), p.is_some_and(|p| p.kind.as_deref() == Some("local")))
                };
                let sends = self.sends_there(cx);
                let (folder, theirs, sort, custom, station) = {
                    let d = lock(&self.desk);
                    let p = d.library().playlists.iter().find(|p| p.id == id).cloned();
                    (
                        p.as_ref().and_then(|p| p.folder_id),
                        p.as_ref().and_then(|p| p.owner_name.clone()),
                        p.as_ref().and_then(|p| p.sort.clone()).unwrap_or_else(|| "added_desc".into()),
                        p.as_ref().and_then(|p| p.custom_cover).unwrap_or(false),
                        p.as_ref().is_some_and(|p| p.kind.as_deref() == Some("station")),
                    )
                };
                let mut files: Vec<Item> = self.shelves.folders.iter().map(|f| Item::new(f.name.clone(), PlDo(PlOp::Place(id, Some(f.id)))).checked(folder == Some(f.id))).collect();
                if !files.is_empty() {
                    files.push(Item::Separator);
                }
                files.push(Item::new("New Folder…", PlDo(PlOp::NewFolder(Some(id)))));
                if folder.is_some() {
                    files.push(Item::new("Out of the Folder", PlDo(PlOp::Place(id, None))));
                }
                let mut items = self.place_items(&crate::Page::Playlist { id, name: name.clone() }, None);
                items.extend([Item::Separator, Item::sub("Move to Folder", files)]);
                if theirs.is_none() {
                    let sorts = SORTS.iter().map(|(k, w)| Item::new(*w, PlDo(PlOp::Sort(id, k))).checked(sort == *k)).collect();
                    items.push(Item::Submenu { label: "Sort By".into(), items: sorts, enabled: true });
                    if !station {
                        items.push(Item::Separator);
                        items.push(Item::new("Choose a Cover Picture…", PlDo(PlOp::Cover(id))));
                        if custom {
                            items.push(Item::new("Use the Drawn Cover", PlDo(PlOp::ClearCover(id))));
                        }
                    }
                    items.push(Item::Separator);
                    match source {
                        // (its name is the service's; without it here it is one not opened)
                        Some(s) => {
                            if let Some(url) = s.url {
                                items.push(Item::new(format!("Open on {}", s.label), PlDo(PlOp::OpenThere(url))));
                            }
                            if s.born_here {
                                items.push(Item::new(format!("Stop Keeping on {}…", s.label), PlDo(PlOp::LetGo(id, name.clone()))));
                            }
                            if both_ways {
                                items.push(Item::new("Rename…", PlDo(PlOp::Rename(id, name.clone()))));
                            }
                            // (the liked songs are always there)
                            if !s.liked {
                                items.push(Item::new("Remove from Here…", PlDo(PlOp::Delete(id, name))));
                            }
                        }
                        None => {
                            if sends && plain {
                                items.push(Item::new("Also Keep on Spotify…", PlDo(PlOp::Keep(id, name.clone()))));
                            }
                            items.extend([Item::new("Rename…", PlDo(PlOp::Rename(id, name.clone()))), Item::new("Delete Playlist…", PlDo(PlOp::Delete(id, name)))]);
                        }
                    }
                }
                menu::open(window, at, items, cx);
                return;
            }
            PlOp::FolderMenu(id, name, at) => {
                let items = vec![Item::new("Rename Folder…", PlDo(PlOp::RenameFolder(id, name.clone()))), Item::new("Delete Folder…", PlDo(PlOp::DeleteFolder(id, name)))];
                menu::open(window, at, items, cx);
                return;
            }
            PlOp::AddMenu(at) => {
                menu::open(window, at, vec![Item::new("New Playlist…", PlDo(PlOp::New)), Item::new("New Folder…", PlDo(PlOp::NewFolder(None)))], cx);
                return;
            }
            PlOp::OpenThere(url) => return cx.open_url(&url),
            PlOp::LetGo(id, name) => (Ask::LetGo(id, name), String::new()),
            PlOp::Keep(id, name) => {
                let Some(house) = lock(&self.desk).house_client() else { return };
                let task = cx.background_executor().spawn(async move { house.keep_plan(id).map_err(|e| e.to_string()) });
                cx.spawn_in(window, async move |this, cx| {
                    let r = task.await;
                    let _ = this.update_in(cx, |this, window, cx| match r {
                        Ok(plan) => this.open_name_prompt(Ask::Keep(id, name, plan), "", window, cx),
                        Err(e) => this.toast(format!("Could not ask: {e}")),
                    });
                })
                .detach();
                return;
            }
            PlOp::Pin(id, on) => {
                self.ask_house(cx, move |h| h.pin_playlist(id, on), |this, r| match r {
                    Ok(()) => this.shelves_changed(),
                    Err(e) => this.toast(format!("Not pinned: {e}")),
                });
                return;
            }
            PlOp::Sort(id, sort) => {
                self.ask_house(cx, move |h| h.sort_playlist(id, sort), move |this, r| match r {
                    Ok(()) => {
                        this.shelves_changed();
                        if matches!(this.page, crate::Page::Playlist { id: pid, .. } if pid == id) {
                            this.reopen_list();
                        }
                    }
                    Err(e) => this.toast(format!("Not sorted: {e}")),
                });
                return;
            }
            PlOp::ClearCover(id) => {
                self.ask_house(cx, move |h| h.clear_playlist_cover(id), |this, r| match r {
                    Ok(()) => this.shelves_changed(),
                    Err(e) => this.toast(format!("Not changed: {e}")),
                });
                return;
            }
            PlOp::Cover(id) => {
                let rx = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("A picture for the playlist".into()) });
                cx.spawn(async move |this, cx| {
                    if let Ok(Ok(Some(mut paths))) = rx.await
                        && let Some(path) = paths.pop()
                    {
                        let _ = this.update(cx, |this, cx| this.set_cover_from(id, path, cx));
                    }
                })
                .detach();
                return;
            }
            PlOp::Place(id, folder) => {
                self.ask_house(cx, move |h| h.place_playlist(id, folder), |this, r| match r {
                    Ok(()) => this.shelves_changed(),
                    Err(e) => this.toast(format!("Not moved: {e}")),
                });
                return;
            }
        };
        self.open_name_prompt(ask, &text, window, cx);
    }

    /// The sheet asking `ask`, its field holding `text`.
    pub fn open_name_prompt(&mut self, ask: Ask, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let hint = match ask {
            Ask::EqPreset => "Preset name",
            Ask::NewFolder(_) | Ask::RenameFolder(_) => "Folder name",
            _ => "Playlist name",
        };
        let text = text.to_owned();
        let field = cx.new(|cx| TextInput::new(text, hint, cx));
        cx.subscribe_in(&field, window, |this, _, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Submit) {
                this.pl_prompt_done(true, false, cx);
            }
        })
        .detach();
        let f = gpui::Focusable::focus_handle(field.read(cx), cx);
        window.focus(&f, cx);
        self.pl_prompt = Some(Prompt { ask, field });
        cx.notify();
    }

    /// `there`: a playlist deleted on the service it is on as well.
    fn pl_prompt_done(&mut self, ok: bool, there: bool, cx: &mut Context<Self>) {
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
                        this.nav.rename(|p| {
                            if let Page::Playlist { id: pid, name } = p
                                && *pid == id
                            {
                                *name = n2.clone();
                            }
                        });
                    }
                    Err(e) => this.toast(format!("Not renamed: {e}")),
                });
            }
            Ask::Keep(id, name, _) => {
                self.ask_house(cx, move |h| h.keep_there(id, true), move |this, r| match r {
                    Ok(()) => this.toast(format!("“{name}” is on its way to Spotify")),
                    Err(e) => this.toast(format!("Not kept there: {e}")),
                });
            }
            Ask::LetGo(id, name) => {
                self.ask_house(cx, move |h| h.keep_there(id, false), move |this, r| match r {
                    Ok(()) => {
                        refresh(this);
                        this.toast(format!("“{name}” stays on Spotify as it is, and goes its own way"));
                    }
                    Err(e) => this.toast(format!("Not changed: {e}")),
                });
            }
            Ask::EqPreset if !name.is_empty() => {
                let mut d = lock(&self.desk);
                let p = d.audio_view().prefs;
                d.keep_eq_preset(&name, Some(p.eq_gains));
                d.set_listen_eq(p.eq_on, p.eq_gains, p.eq_preamp, &name);
            }
            Ask::NewFolder(for_list) if !name.is_empty() => {
                self.ask_house(cx, move |h| {
                    let f = h.create_folder(&name)?;
                    if let Some(pid) = for_list {
                        h.place_playlist(pid, Some(f.id))?;
                    }
                    Ok(f)
                }, |this, r| match r {
                    Ok(f) => {
                        this.shelves_changed();
                        this.toast(format!("Folder “{}” made", f.name));
                    }
                    Err(e) => this.toast(format!("No folder: {e}")),
                });
            }
            Ask::RenameFolder(id) if !name.is_empty() => {
                self.ask_house(cx, move |h| h.rename_folder(id, &name), |this, r| match r {
                    Ok(()) => this.shelves_changed(),
                    Err(e) => this.toast(format!("Not renamed: {e}")),
                });
            }
            Ask::DeleteFolder(id, name) => {
                self.ask_house(cx, move |h| h.delete_folder(id), move |this, r| match r {
                    Ok(()) => {
                        this.shelves_changed();
                        this.toast(format!("Folder “{name}” deleted"));
                    }
                    Err(e) => this.toast(format!("Not deleted: {e}")),
                });
            }
            Ask::Delete(id, name) => {
                self.ask_house_cx(cx, move |h| h.delete_playlist(id, there), move |this, r, cx| match r {
                    Ok(()) => {
                        refresh(this);
                        let it = |p: &Page| matches!(p, Page::Playlist { id: pid, .. } if *pid == id);
                        this.nav.forget(it);
                        if it(&this.page) {
                            this.back_or_home(cx);
                            // (nor forward to it)
                            this.nav.forget(it);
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
    let theirs = matches!(&p.ask, Ask::Delete(id, _) if lock(&this.desk).library().playlists.iter().any(|p| p.id == *id && p.source.is_some()));
    let (title, ok, danger) = match &p.ask {
        Ask::Delete(_, name) if theirs => (format!("Remove “{name}” from here?"), "Remove", true),
        Ask::New => ("New Playlist".to_owned(), "Create", false),
        Ask::Rename(_) => ("Rename Playlist".to_owned(), "Rename", false),
        Ask::Delete(_, name) => (format!("Delete “{name}”?"), "Delete", true),
        Ask::EqPreset => ("Save Preset".to_owned(), "Save", false),
        Ask::NewFolder(_) => ("New Folder".to_owned(), "Create", false),
        Ask::RenameFolder(_) => ("Rename Folder".to_owned(), "Rename", false),
        Ask::DeleteFolder(_, name) => (format!("Delete the folder “{name}”?"), "Delete", true),
        Ask::Keep(_, name, _) => (format!("Keep “{name}” on Spotify too?"), "Keep There Too", false),
        Ask::LetGo(_, name) => (format!("Stop keeping “{name}” on Spotify?"), "Stop", false),
    };
    // one that can be changed over there can be deleted there too, if that is asked for
    let there = matches!(&p.ask, Ask::Delete(id, _) if lock(&this.desk).library().playlists.iter().any(|p| p.id == *id && p.both_ways));
    let said = |s: String| div().text_size(px(13.)).text_color(rgb(pal().text_dim)).child(s).into_any_element();
    let body = match &p.ask {
        Ask::Delete(id, _) => {
            let from = lock(&this.desk).library().playlists.iter().find(|p| p.id == *id).and_then(|p| p.source.as_ref().map(|s| s.label.clone()));
            let said = match from {
                Some(s) => format!("It stays on {s}, and its songs stay in your library."),
                None => "The playlist goes from the house; its songs stay.".into(),
            };
            div().text_size(px(13.)).text_color(rgb(pal().text_dim)).child(said).into_any_element()
        }
        Ask::Keep(_, _, k) => said(format!(
            "A private playlist is made there with its {}. {} known there already{}. Songs Spotify has not got stay here only. From then on a change on either side is made on both.",
            crate::library::count(k.songs, "song"),
            k.known,
            if k.to_find > 0 { format!(", {} to be looked for", k.to_find) } else { String::new() },
        )),
        Ask::LetGo(..) => said("Both playlists stay as they are now. A change to one is no longer made to the other.".into()),
        Ask::DeleteFolder(..) => div().text_size(px(13.)).text_color(rgb(pal().text_dim)).child("Its playlists stay, out of any folder.").into_any_element(),
        _ => div().h(px(32.)).px(px(10.)).rounded(px(8.)).bg(rgb(pal().field_bg)).flex().items_center().child(p.field.clone()).into_any_element(),
    };
    Some(
        div()
            .id("pl-scrim")
            // over the controls: their glass (drawn above the app) left out meanwhile
            .child(lumen_ui::glass::occluder())
            .absolute()
            .inset_0()
            .bg(gpui::black().opacity(0.3))
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.pl_prompt_done(false, false, cx)))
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
                            .child(capsule("pl-cancel").px(px(14.)).child(div().text_size(px(13.)).child("Cancel")).on_click(cx.listener(|this, _, _, cx| this.pl_prompt_done(false, false, cx))))
                            .when(there, |d| {
                                d.child(capsule("pl-there").px(px(14.)).child(div().text_size(px(13.)).text_color(rgb(pal().danger)).child("Delete There Too")).on_click(cx.listener(|this, _, _, cx| this.pl_prompt_done(true, true, cx))))
                            })
                            .child(
                                capsule(SharedString::from("pl-ok"))
                                    .px(px(14.))
                                    .bg(rgb(if danger { pal().danger } else { pal().accent }))
                                    .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(0xffffff)).child(ok))
                                    .on_click(cx.listener(|this, _, _, cx| this.pl_prompt_done(true, false, cx))),
                            ),
                    ),
            )
            .into_any_element(),
    )
}
