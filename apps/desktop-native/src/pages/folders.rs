//! `MusicFoldersPage/MusicFoldersPage.tsx`: the music folders, and those below them opened in place.

use std::collections::HashSet;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_i18n::Options;

use super::PageView;
use crate::covers::Stock;
use crate::css::{css, tw};
use crate::folders::{self, Folder};
use crate::layers::{Menu, MenuHead, MenuItem, Menus, Prompt, Prompts, Tip};
use crate::parts::Parts;
use crate::primitives::focus::{focus, outline};
use crate::primitives::link::cut;
use crate::primitives::scrollbar::Scroller;
use crate::primitives::{
    Button, Checkbox, Dropdown, EmptyState, TitleContainer, Variant, glyph, label, tabular, text, windowed,
};
use crate::prompts::{add_folders, block_folders, confirm};
use crate::selection::Kind;
use crate::shelf::{self, Changed};
use crate::theme::Tokens;
use crate::words::Words;

/// The order's name among `sortingStates`.
const SORT: &str = "musicFoldersPage";
const SORTS: [&str; 6] =
    ["aToZ", "zToA", "noOfSongsDescending", "noOfSongsAscending", folders::BLOCKED, "whitelistedFolders"];

/// A row and what is under it.
const ROW: f32 = 60.0;
/// How far those in a folder stand from it, and the line beside them.
const STEP: f32 = 35.0;
const LINE: f32 = 3.0;

const ROW_GROUP: &str = "folder-row";

/// A folder as it stands on the page.
struct Line {
    folder: Arc<Folder>,
    depth: usize,
    /// Its place among those beside it.
    place: usize,
}

pub struct FoldersPage {
    parts: Parts,
    folders: Vec<Arc<Folder>>,
    /// The paths of those whose own folders are shown.
    open: HashSet<SharedString>,
    lines: Rc<Vec<Line>>,
    /// The order, by the view's name.
    sort: String,
    /// The library has changed since it was read.
    is_stale: bool,
    is_read: bool,
    reading: Task<()>,
    scroll: Scroller,
}

impl FoldersPage {
    pub fn new(parts: &Parts, cx: &mut Context<Self>) -> Self {
        cx.subscribe(&parts.shelf, |page, _, Changed(batch), cx| {
            if batch.music_folders || batch.blacklist || batch.songs_structural {
                page.is_stale = true;
                cx.notify();
            }
        })
        .detach();
        cx.observe(&parts.selection, |_, _, cx| cx.notify()).detach();
        Self {
            folders: Vec::new(),
            open: HashSet::new(),
            lines: Rc::default(),
            sort: parts.sort(SORT, "aToZ", cx),
            is_stale: true,
            is_read: false,
            reading: Task::ready(()),
            scroll: Scroller::default(),
            parts: parts.clone(),
        }
    }

    /// Reads them again; those on screen stay there until then.
    fn read(&mut self, cx: &mut Context<Self>) {
        self.is_stale = false;
        let (sort, shelf) = (self.sort.clone(), self.parts.shelf.clone());
        self.reading = shelf::ask(
            self,
            &shelf,
            cx,
            move |reader| folders::all(reader, &sort),
            |page, folders, cx| {
                match folders {
                    Ok(folders) => page.folders = folders,
                    Err(error) => log::warn!("the folders: {error}"),
                }
                page.is_read = true;
                page.lay();
                cx.notify();
            },
        );
    }

    /// Lays the folders out in lines, those in an open one under it.
    fn lay(&mut self) {
        fn lay(folders: &[Arc<Folder>], depth: usize, open: &HashSet<SharedString>, lines: &mut Vec<Line>) {
            for (place, folder) in folders.iter().enumerate() {
                lines.push(Line { folder: folder.clone(), depth, place });
                if open.contains(&folder.path) {
                    lay(&folder.folders, depth + 1, open, lines);
                }
            }
        }
        let mut lines = Vec::new();
        lay(&self.folders, 0, &self.open, &mut lines);
        self.lines = Rc::new(lines);
    }

    fn fold(&mut self, path: &SharedString, cx: &mut Context<Self>) {
        if !self.open.remove(path) {
            self.open.insert(path.clone());
        }
        self.lay();
        cx.notify();
    }

    /// Opens the page of this one, or chooses it while some are being chosen.
    fn click(&self, at: usize, modifiers: Modifiers, cx: &mut App) {
        let lines = self.lines.clone();
        let Some(path) = lines.get(at).map(|line| &line.folder.path) else { return };
        let is_choosing = self.parts.selection.read(cx).is_on(Kind::Folders);
        if !modifiers.shift && !modifiers.control && !is_choosing {
            return self.parts.open(Kind::Folders.page(path), cx);
        }
        self.parts.selection.update(cx, |selection, cx| {
            if modifiers.shift {
                selection.up_to(Kind::Folders, lines.iter().map(|line| line.folder.path.as_ref()), path, cx);
            } else {
                selection.toggle(Kind::Folders, path, cx);
            }
        });
    }

    fn show_menu(&self, at: usize, place: Point<Pixels>, window: &mut Window, cx: &mut App) {
        let Some(line) = self.lines.get(at) else { return };
        let menu = menu(&line.folder, &self.parts, window, cx);
        Menus::show(menu, place, window, cx);
    }

    fn header(&self, cx: &mut Context<Self>) -> TitleContainer {
        let words = cx.global::<Words>();
        let selection = self.parts.selection.read(cx);
        let (chosen, is_choosing) = (selection.ids(Kind::Folders).len(), selection.is_on(Kind::Folders));
        let header = TitleContainer::new(words.t("foldersPage.musicFolders"));
        let header = match chosen {
            0 => header.meta(words.count("common.folderWithCount", self.folders.len())),
            chosen => header.chosen(words.count("common.selectionWithCount", chosen)),
        };
        let select = Button::new("folders-select")
            .icon(if is_choosing { "remove_done" } else { "checklist" })
            .active(is_choosing)
            .tooltip(words.t(if is_choosing { "common.unselectAll" } else { "common.select" }))
            .on_click(cx.listener(|page, _, _, cx| {
                page.parts.selection.update(cx, |selection, cx| selection.toggle_mode(Kind::Folders, cx));
            }));
        let sorts = SORTS.map(|id| (words.t(&format!("sortTypes.{id}")), id)).to_vec();
        let sort = words.t(&format!("sortTypes.{}", self.sort));
        let page = cx.weak_entity();
        header.button(add_button(&self.parts, words)).button(select).dropdowns_after(4.0).dropdown(
            Dropdown::new("folders-sort", "swap_vert", sort).tooltip(words.t("common.sortBy")).choices(
                sorts,
                &self.sort,
                move |sort, _, cx| {
                    let _ = page.update(cx, |page, cx| {
                        page.sort = sort.to_owned();
                        page.parts.set_sort(SORT, sort, cx);
                        page.scroll.to_top();
                        page.is_stale = true;
                        cx.notify();
                    });
                },
            ),
        )
    }

    fn row(&self, at: usize, line: &Line, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
        let folder = &line.folder;
        let selection = self.parts.selection.read(cx);
        let is_chosen = selection.has(Kind::Folders, &folder.path);
        let mark = if selection.is_on(Kind::Folders) {
            let (parts, path) = (self.parts.clone(), folder.path.clone());
            let check = Checkbox::new(("folder-check", at), is_chosen).on_change(move |_, _, cx| {
                cx.stop_propagation();
                parts.selection.update(cx, |selection, cx| selection.toggle(Kind::Folders, &path, cx));
            });
            div().child(check)
        } else {
            let number = tabular(label((line.place + 1).to_string(), 12.0, 16.0, 400.0));
            div().w(tw(6.0)).flex().justify_end().child(number)
        };
        let (ink, dim) = if is_chosen { (t.on_accent, t.on_accent) } else { (t.ink, t.ink_dim) };
        let mut facts = words.count("common.songWithCount", folder.song_count).to_string();
        if !folder.folders.is_empty() {
            facts = format!("{} · {facts}", words.count("common.subFolderWithCount", folder.folders.len()));
        }
        let name = cut(text(folder.name.clone(), 13.5, 18.0, 500.0, ink))
            .child(Tip::of_cut_text(("folder-name", at), folder.name.clone()));
        let place = (!folder.place.is_empty()).then(|| {
            cut(label(format!("· {}", folder.place), 12.0, 16.0, 400.0))
                .id(("folder-place", at))
                .opacity(0.0)
                .group_hover(ROW_GROUP, |place| place.opacity(1.0))
        });
        let facts =
            div().flex().min_w_0().gap(css(6.0)).child(label(facts, 12.0, 16.0, 400.0).flex_none()).children(place);
        let blocked = folder.is_blocked.then(|| {
            let title = Options::new().text("title", folder.name.to_string());
            let said = words.with("notifications.songBlacklisted", &title);
            let sign = div().flex_none().debug_selector(|| format!("folder-blocked-{at}"));
            sign.child(glyph("block", 24.0, false)).child(Tip::new(("folder-blocked", at), said))
        });
        let fold = (!folder.folders.is_empty()).then(|| {
            let path = folder.path.clone();
            let is_open = self.open.contains(&path);
            Button::new(("folder-fold", at)).icon(if is_open { "arrow_drop_up" } else { "arrow_drop_down" }).on_click(
                cx.listener(move |page, _, _, cx| {
                    cx.stop_propagation();
                    page.fold(&path, cx);
                }),
            )
        });
        let id = ElementId::Name(folder.path.clone());
        let focus = focus(&id, window, cx);
        let ring = focus.visible.then(|| outline(-2.0, Some(6.0), 0.0, window, cx));
        let fill = match (is_chosen, line.place.is_multiple_of(2)) {
            (true, _) => Some(Rgba { a: 0.9, ..t.accent }),
            (false, true) => Some(Rgba { a: 0.5 * t.surface_2.a, ..t.surface_2 }),
            (false, false) => None,
        };
        let hover = t.surface_2;
        let sign = div()
            .flex_none()
            .size(css(36.0))
            .rounded(css(8.0))
            .flex()
            .items_center()
            .justify_center()
            .when(!is_chosen, |sign| sign.bg(t.surface_2))
            .child(glyph("folder", 20.0, false));
        let info = div().ml(tw(3.5)).flex_1().min_w_0().flex().flex_col();
        let about = div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .child(div().flex_none().ml(tw(1.0)).mr(tw(3.0)).child(mark))
            .child(sign)
            .child(info.child(div().flex().child(name)).child(facts));
        let row = div()
            .id(id)
            .debug_selector(|| format!("folder-{at}"))
            .group(ROW_GROUP)
            .relative()
            .flex_1()
            .min_w_0()
            .h(css(52.0))
            .px(tw(4.0))
            .flex()
            .items_center()
            .gap(tw(4.0))
            .rounded(css(6.0))
            .cursor_pointer()
            .text_color(dim)
            .when_some(fill, |row, fill| row.bg(fill))
            .when(!is_chosen, |row| row.hover(move |row| row.bg(hover)))
            .when(folder.is_blocked, |row| row.opacity(0.5))
            .track_focus(&focus.handle)
            .on_click(cx.listener(move |page, event: &ClickEvent, _, cx| page.click(at, event.modifiers(), cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |page, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    page.show_menu(at, event.position, window, cx);
                }),
            )
            .child(about)
            .children(blocked)
            .children(fold)
            .children(ring);
        let beside = (0..line.depth).map(|depth| {
            let left = css(16.0 + STEP * depth as f32);
            div().absolute().top_0().bottom_0().left(left).w(css(LINE)).bg(t.surface_2)
        });
        div()
            .relative()
            .w_full()
            .h(css(ROW))
            .flex()
            .items_start()
            .pl(css(STEP * line.depth as f32))
            .children(beside)
            .child(row)
            .into_any_element()
    }
}

fn add_button(parts: &Parts, words: &Words) -> Button {
    let parts = parts.clone();
    Button::new("add-folder")
        .label(words.t("foldersPage.addFolder"))
        .icon("create_new_folder")
        .variant(Variant::Primary)
        .on_click(move |_, window, cx| add_folders::show(&parts, window, cx))
}

/// The menu of a folder, or of all the chosen ones. What an act cannot do is left out: a music folder
/// is never in the blacklist, and only a music folder can be removed.
fn menu(folder: &Folder, parts: &Parts, window: &Window, cx: &App) -> Menu {
    let words = cx.global::<Words>();
    let selection = parts.selection.read(cx);
    let paths = selection.with(Kind::Folders, &folder.path);
    let is_chosen = selection.has(Kind::Folders, &folder.path);
    let is_many = paths.len() > 1;
    let picture = parts.covers.cover(None, Stock::Folder, css(36.0), window).map(Into::into);
    let head = if is_many {
        let title = words.count("folder.selectedFolderCount", paths.len());
        MenuHead { title, subtitle: SharedString::default(), second: None, picture, is_round: false }
    } else {
        let below = folder.folders.len();
        MenuHead {
            title: folder.name.clone(),
            subtitle: words.count("common.songWithCount", folder.song_count),
            second: (below > 0).then(|| words.count("common.subFolderWithCount", below)),
            picture,
            is_round: false,
        }
    };
    let (owner, path) = (parts.clone(), folder.path.clone());
    let select = MenuItem::new(words.t(if is_chosen { "common.unselect" } else { "common.select" }), move |_, cx| {
        owner.selection.update(cx, |selection, cx| selection.toggle(Kind::Folders, &path, cx));
    });
    let mut menu = Menu::new().head(head).item(select.icon("checklist"));
    if is_many {
        let owner = parts.clone();
        let turn = MenuItem::new(words.t("folder.toggleBlacklistFolder"), move |_, cx| {
            folders::block(paths.clone(), None, &owner, cx);
            owner.selection.update(cx, |selection, cx| selection.clear(cx));
        });
        return menu.line().item(turn.icon("settings_backup_restore"));
    }
    let (owner, path) = (parts.clone(), folder.path.clone());
    let info = MenuItem::new(words.t("common.info"), move |_, cx| owner.open(Kind::Folders.page(&path), cx));
    let path = folder.path.clone();
    let show = MenuItem::new(words.t("song.showInFileExplorer"), move |_, _| folders::reveal(&path));
    menu = menu.item(info.icon("info")).item(show.icon("folder_open"));
    let (owner, path, name) = (parts.clone(), folder.path.to_string(), folder.name.clone());
    if folder.is_root {
        let remove = MenuItem::new(words.t("removeFolderConfirmationPrompt.removeFolder"), move |window, cx| {
            Prompts::show(remove_prompt(&path, &name, &owner, cx), window, cx);
        });
        menu.line().item(remove.icon("delete"))
    } else if folder.is_listed {
        let restore = MenuItem::new(words.t("song.deblacklist"), move |_, cx| {
            folders::block(vec![path.clone()], Some(false), &owner, cx);
        });
        menu.line().item(restore.icon("settings_backup_restore"))
    } else if !folder.is_blocked {
        let block = MenuItem::new(words.t("folder.blacklistFolder"), move |window, cx| {
            Prompts::show(block_folders::prompt(vec![path.clone()], &owner), window, cx);
        });
        menu.line().item(block.icon("block"))
    } else {
        // One that it is in is in the blacklist.
        menu
    }
}

/// `RemoveFolderConfirmationPrompt.tsx`.
fn remove_prompt(path: &str, name: &str, parts: &Parts, cx: &App) -> Prompt {
    let words = cx.global::<Words>();
    let options = Options::new().text("folderName", name);
    let say = |key: &str| words.with(&format!("removeFolderConfirmationPrompt.{key}"), &options);
    let (parts, path) = (parts.clone(), path.to_owned());
    confirm::question(say("title"), say("message"), (say("removeFolder"), None), 4.0, move |_, cx| {
        folders::remove(path.clone(), &parts, cx);
    })
}

impl PageView for FoldersPage {
    fn select_all(&mut self, cx: &mut Context<Self>) {
        let lines = self.lines.clone();
        self.parts.selection.update(cx, |selection, cx| {
            selection.all(Kind::Folders, lines.iter().map(|line| line.folder.path.as_ref()), cx);
        });
    }
}

impl Render for FoldersPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.is_stale {
            self.read(cx);
        }
        let page = div().flex().flex_col().size_full().pl(css(26.0)).pr(tw(4.0)).pt(tw(5.0));
        let words = cx.global::<Words>();
        // The order that shows the blacklist may well leave nothing of a library that has folders.
        if self.folders.is_empty() && self.sort != folders::BLOCKED {
            let empty = EmptyState::new("folder_open", words.t("foldersPage.empty"));
            let empty = empty.action(add_button(&self.parts, words));
            return page.justify_center().when(self.is_read, |page| page.child(empty));
        }
        let body = if self.folders.is_empty() {
            let empty = EmptyState::new("filter_list", words.t("searchPage.noResults"));
            div().size_full().flex().flex_col().justify_center().when(self.is_read, |body| body.child(empty))
        } else {
            let (count, view) = (self.lines.len(), cx.entity());
            let rows = windowed::rows("folders", count, css(ROW), move |range: Range<usize>, window, cx| {
                view.update(cx, |page, cx| {
                    let lines = page.lines.clone();
                    range.filter_map(|at| Some(page.row(at, lines.get(at)?, window, cx))).collect()
                })
            });
            div().size_full().child(self.scroll.show("folders-scroll", rows, cx))
        };
        page.child(self.header(cx)).child(div().flex_1().min_h_0().mt(tw(5.0)).child(body))
    }
}
