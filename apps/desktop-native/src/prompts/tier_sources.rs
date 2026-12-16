//! `TierlistsPage/NewTierlistPrompt.tsx` and `TierlistEditorPage/EditTierlistSourcesPrompt.tsx`: the
//! folders and playlists a tierlist takes its songs from, for a new one with its name.

use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_app::tierlist::Tierlist;
use nemora_shell::native::Native;
use nemora_shell::{Host, duels};

use crate::covers::Stock;
use crate::css::{css, tw};
use crate::folders;
use crate::layers::{Prompt, Prompts, Tip};
use crate::navigation::Page;
use crate::parts::Parts;
use crate::playlists::notice;
use crate::primitives::focus::{focus, outline};
use crate::primitives::link::cut;
use crate::primitives::{Button, Size, TextField, Variant, icon, text};
use crate::selection::Kind;
use crate::shelf;
use crate::theme::Tokens;
use crate::things;
use crate::words::Words;

/// The corners of a source's card.
const CARD: f32 = 12.0;

/// Takes the chosen folders and playlists.
type Choose = Rc<dyn Fn(Vec<String>, Vec<String>, &mut Window, &mut App)>;

enum About {
    New(Entity<InputState>),
    /// A tierlist there is.
    Sources(Choose),
}

/// A folder or a playlist to take songs from.
struct Place {
    /// The folder's path or the playlist's id.
    id: String,
    name: SharedString,
    /// Of a playlist.
    cover: Option<PathBuf>,
    stock: Stock,
}

struct TierSources {
    about: About,
    folders: Vec<Place>,
    playlists: Vec<Place>,
    /// Those chosen, in the order the user chose them.
    chosen_folders: Vec<String>,
    chosen_playlists: Vec<String>,
    is_under_way: bool,
    parts: Parts,
    _reading: Task<()>,
}

/// The dialog for a new tierlist, which opens once it is there.
pub fn new(parts: &Parts, window: &mut Window, cx: &mut App) -> Prompt {
    let placeholder = cx.global::<Words>().t("tierlistsPage.tierlistName");
    let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
    let view = view(About::New(input.clone()), (Vec::new(), Vec::new()), parts, cx);
    view.update(cx, |_, cx| {
        cx.subscribe_in(&input, window, |prompt, _, event: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                prompt.save(window, cx);
            }
        })
        .detach();
    });
    Prompt::new(move |_, _| view.clone())
        .focusing(move |window, cx| input.update(cx, |input, cx| input.focus(window, cx)))
}

/// The dialog about what a tierlist is made of; `choose` hears the folders and the playlists.
pub fn sources(
    list: &Tierlist,
    parts: &Parts,
    cx: &mut App,
    choose: impl Fn(Vec<String>, Vec<String>, &mut Window, &mut App) + 'static,
) -> Prompt {
    let chosen = (list.source_folder_paths.clone(), list.source_playlist_ids.clone());
    let view = view(About::Sources(Rc::new(choose)), chosen, parts, cx);
    Prompt::new(move |_, _| view.clone())
}

fn view(about: About, chosen: (Vec<String>, Vec<String>), parts: &Parts, cx: &mut App) -> Entity<TierSources> {
    let shelf = parts.shelf.clone();
    cx.new(|cx| {
        let mut prompt = TierSources {
            about,
            folders: Vec::new(),
            playlists: Vec::new(),
            chosen_folders: chosen.0,
            chosen_playlists: chosen.1,
            is_under_way: false,
            parts: parts.clone(),
            _reading: Task::ready(()),
        };
        prompt._reading = shelf::ask(
            &mut prompt,
            &shelf,
            cx,
            |reader| Ok((folders::all(reader, "aToZ")?, things::all(reader, Kind::Playlists, "aToZ")?)),
            |prompt, read, cx| {
                let (folders, playlists) = match read {
                    Ok(read) => read,
                    Err(error) => return log::warn!("what a tierlist can be made of: {error}"),
                };
                let folder = |folder: std::sync::Arc<folders::Folder>| Place {
                    id: folder.path.to_string(),
                    name: folder.name.clone(),
                    cover: None,
                    stock: Stock::Folder,
                };
                prompt.folders = folders.into_iter().map(folder).collect();
                prompt.playlists = playlists
                    .into_iter()
                    .map(|list| Place {
                        id: list.id.to_string(),
                        name: list.title,
                        cover: list.cover,
                        stock: list.stock,
                    })
                    .collect();
                cx.notify();
            },
        );
        prompt
    })
}

impl TierSources {
    fn chosen(&mut self, is_folder: bool) -> &mut Vec<String> {
        if is_folder { &mut self.chosen_folders } else { &mut self.chosen_playlists }
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_under_way {
            return;
        }
        let name = match &self.about {
            About::New(input) => {
                let name = input.read(cx).value().trim().to_owned();
                if name.is_empty() {
                    let said = cx.global::<Words>().t("tierlistsPage.tierlistNameEmpty");
                    self.parts.tell(notice("emptyTierlistName", said), cx);
                    return input.clone().update(cx, |input, cx| input.focus(window, cx));
                }
                Some(name)
            }
            About::Sources(_) => None,
        };
        let (folders, playlists) = (self.chosen_folders.clone(), self.chosen_playlists.clone());
        if folders.is_empty() && playlists.is_empty() {
            let said = cx.global::<Words>().t("tierlistsPage.noSourcePlaylists");
            return self.parts.tell(notice("noSourcePlaylists", said), cx);
        }
        match (&self.about, name) {
            (About::Sources(choose), _) => {
                let choose = choose.clone();
                let said = cx.global::<Words>().t("tierlistsPage.saved");
                self.parts.tell(notice("tierlistSaved", said), cx);
                Prompts::dismiss(window, cx);
                // The page that asked changes the tierlist, and may be the one being drawn.
                window.defer(cx, move |window, cx| choose(folders, playlists, window, cx));
            }
            (About::New(_), name) => self.create(name.unwrap_or_default(), folders, playlists, window, cx),
        }
    }

    fn create(
        &mut self,
        name: String,
        folders: Vec<String>,
        playlists: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let create = move |host: &Native| {
            let made = duels::tierlist_add(host.clone(), host.app(), name, Some(playlists), None, Some(folders))?;
            match made["tierlist"]["tierlistId"].as_str() {
                Some(id) => Ok(id.to_owned()),
                None => Err(made["message"].as_str().unwrap_or_default().to_owned()),
            }
        };
        self.is_under_way = true;
        cx.notify();
        let (prompt, window) = (cx.weak_entity(), window.window_handle());
        self.parts.work("make a tierlist", cx, create, move |made, parts, cx| {
            let said = match &made {
                Ok(_) => notice("tierlistCreated", cx.global::<Words>().t("tierlistsPage.createSuccess")),
                Err(why) => notice("tierlistCreateFailed", why.clone()),
            };
            parts.tell(said, cx);
            let is_there = prompt.update(cx, |prompt, cx| {
                prompt.is_under_way = false;
                cx.notify();
            });
            let Ok(id) = made else { return };
            if is_there.is_ok() {
                let _ = window.update(cx, |_, window, cx| Prompts::dismiss(window, cx));
            }
            parts.open(Page::Tierlist { id }, cx);
        });
    }

    fn card(
        &self,
        at: usize,
        place: &Place,
        is_folder: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let t = cx.global::<Tokens>().clone();
        let kind = if is_folder { "tier-folder" } else { "tier-playlist" };
        let chosen = if is_folder { &self.chosen_folders } else { &self.chosen_playlists };
        let is_chosen = chosen.contains(&place.id);
        let id = ElementId::from((kind, at));
        let focus = focus(&id, window, cx);
        let edge = |width: f32, ink: Rgba| {
            div().absolute().inset(css(-width)).rounded(css(CARD + width)).border(css(width)).border_color(ink)
        };
        let picture = if is_folder {
            div().flex_none().opacity(0.8).child(icon("folder", 24.0, false, t.ink))
        } else {
            let cover = self.parts.covers.picture(place.cover.as_deref(), place.stock, css(6.0));
            div().flex_none().size(tw(10.0)).child(cover)
        };
        let tip = if is_folder { SharedString::from(place.id.clone()) } else { place.name.clone() };
        let tip_id = (if is_folder { "tier-folder-tip" } else { "tier-playlist-tip" }, at);
        let name = cut(text(place.name.clone(), 14.0, 20.0, 500.0, t.ink));
        let name = name.child(if is_folder { Tip::new(tip_id, tip) } else { Tip::of_cut_text(tip_id, tip) });
        let toggled = place.id.clone();
        let fill = Rgba { a: 0.6 * t.surface_2.a, ..t.surface_2 };
        let group = SharedString::from(format!("{kind}-{at}"));
        let hover = div().size_full().absolute().top_0().left_0().opacity(0.0);
        div()
            .id(id)
            .debug_selector(|| format!("{kind}-{at}"))
            .group(group.clone())
            .relative()
            .flex_none()
            .w(tw(56.0))
            .h(tw(16.0))
            .px(tw(3.0))
            .flex()
            .items_center()
            .gap(tw(3.0))
            .rounded(css(CARD))
            .bg(if is_chosen { Rgba { a: 0.2, ..t.echo } } else { fill })
            .cursor_pointer()
            .track_focus(&focus.handle)
            .on_click(cx.listener(move |prompt, _, _, cx| {
                let chosen = prompt.chosen(is_folder);
                match chosen.iter().position(|id| *id == toggled) {
                    Some(at) => drop(chosen.remove(at)),
                    None => chosen.push(toggled.clone()),
                }
                cx.notify();
            }))
            .child(if is_chosen {
                edge(2.0, t.echo).into_any_element()
            } else {
                let edge = edge(1.0, t.ink);
                hover.group_hover(group, |hover| hover.opacity(1.0)).child(edge).into_any_element()
            })
            .child(picture)
            .child(div().flex_1().min_w_0().child(name))
            .when(is_chosen, |card| card.child(icon("check_circle", 16.0, false, t.echo).flex_none()))
            .when(focus.visible, |card| card.child(outline(2.0, Some(CARD), 0.0, window, cx)))
    }

    fn cards(&self, places: &[Place], is_folder: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let cards = places.iter().enumerate().map(|(at, place)| self.card(at, place, is_folder, window, cx));
        let cards: Vec<_> = cards.collect();
        div().w_full().flex().flex_wrap().justify_center().gap(tw(3.0)).p(tw(1.0)).children(cards)
    }
}

impl Render for TierSources {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
        let is_new = matches!(self.about, About::New(_));
        let dim = Rgba { a: 0.7 * t.ink.a, ..t.ink };
        let heading = |words: SharedString| {
            let heading = text(words, 14.0, 20.0, 500.0, dim);
            if is_new { heading } else { heading.self_start() }
        };
        let (folders, playlists) = (std::mem::take(&mut self.folders), std::mem::take(&mut self.playlists));
        let picks = (!folders.is_empty()).then(|| self.cards(&folders, true, window, cx));
        let lists = self.cards(&playlists, false, window, cx);
        (self.folders, self.playlists) = (folders, playlists);
        let title = words.t(if is_new { "tierlistsPage.newTierlist" } else { "tierlistsPage.selectSources" });
        let button = Button::new("tier-sources-save").variant(Variant::Primary).size(Size::Large);
        // 3.0.5 wrote "Create" on the button that saves the sources of a tierlist there is.
        let button = if is_new {
            button.label(words.t("tierlistsPage.create")).icon("add")
        } else {
            button.label(words.t("versions.save")).icon("check")
        };
        let field = match &self.about {
            About::New(input) => {
                let field = TextField::new("tierlist-title", input).of_name();
                Some(div().w_full().max_w(css(448.0)).mb(tw(8.0)).child(field))
            }
            About::Sources(_) => None,
        };
        let sources = if is_new { "tierlistsPage.selectSourcePlaylists" } else { "common.playlist_other" };
        let content = div()
            .w_full()
            .max_w(css(672.0))
            .flex()
            .flex_col()
            .items_center()
            .child(text(title, 24.0, 32.0, 500.0, t.ink).mb(tw(if is_new { 6.0 } else { 4.0 })))
            .children(field)
            .when_some(picks, |content, picks| {
                let heading = heading(words.t("tierlistsPage.folders")).mb(tw(2.0));
                content.child(heading).child(picks.mb(tw(5.0)))
            })
            .child(heading(words.t(sources)).mb(tw(if is_new { 3.0 } else { 2.0 })))
            .child(lists)
            .child(
                div().mt(tw(8.0)).child(
                    button
                        .pending(true)
                        .disabled(self.is_under_way)
                        .on_click(cx.listener(|prompt, _, window, cx| prompt.save(window, cx))),
                ),
            );
        div().w_full().flex().flex_col().items_center().child(content)
    }
}
