//! What the queue was made from, over its songs.

use std::path::PathBuf;

use gpui_kit::*;
use nemora_app::queue::PlayQueue;
use nemora_i18n::Options;

use crate::covers::Stock;
use crate::css::{css, tw};
use crate::folders;
use crate::online::Online;
use crate::parts::Parts;
use crate::primitives::link::cut;
use crate::primitives::text;
use crate::selection::Kind;
use crate::shelf::Reader;
use crate::theme::Tokens;
use crate::things;
use crate::words::Words;

/// An album, an artist, a folder…
pub struct Origin {
    kind: Kind,
    name: String,
    cover: Option<PathBuf>,
    online: Option<Online>,
    stock: Stock,
}

/// None for a queue of all the songs, and where what it was made from is gone.
pub fn read(reader: &Reader, queue: &PlayQueue) -> Result<Option<Origin>, String> {
    let (Some(kind), Some(id)) = (&queue.kind, &queue.id) else { return Ok(None) };
    let kinds = [Kind::Artists, Kind::Albums, Kind::Playlists, Kind::Genres, Kind::Folders];
    let Some(kind) = kinds.into_iter().find(|known| known.noun() == kind) else { return Ok(None) };
    if kind == Kind::Folders {
        let name = folders::split(id).1.to_owned();
        return Ok(Some(Origin { kind, name, cover: None, online: None, stock: Stock::Folder }));
    }
    let thing = things::by_ids(reader, kind, std::slice::from_ref(id))?.pop();
    Ok(thing.map(|thing| Origin {
        kind,
        name: thing.title.to_string(),
        cover: thing.cover,
        online: thing.online,
        stock: thing.stock,
    }))
}

/// `length`: of the whole queue.
pub fn panel(origin: Option<&Origin>, length: i64, parts: &Parts, cx: &App) -> Div {
    let (t, words, bar) = (cx.global::<Tokens>(), cx.global::<Words>(), parts.deck.read(cx).bar());
    let side = tw(14.0);
    let (name, corner, picture) = if let Some(origin) = origin {
        let corner = if origin.kind == Kind::Artists { side / 2.0 } else { css(6.0) };
        let name = match origin.kind {
            Kind::Folders => words.with("currentQueuePage.folderWithName", &Options::new().text("name", &*origin.name)),
            _ => origin.name.clone().into(),
        };
        let picture =
            parts.covers.online_picture(origin.online.as_ref(), origin.cover.as_deref(), origin.stock, corner);
        (name, corner, picture)
    } else {
        let cover = bar.song.as_ref().and_then(|song| song.cover.as_deref());
        // 3.0.5 has no translation of it.
        let name = if bar.queue.kind.as_deref() == Some("songs") { "All Songs" } else { "" };
        (name.into(), css(6.0), parts.covers.picture(cover, Stock::Song, css(6.0)))
    };
    let shadow = BoxShadow {
        color: Hsla { a: 0.3, ..black() },
        offset: point(px(0.0), css(6.0)),
        blur_radius: css(8.0),
        spread_radius: px(0.0),
        inset: false,
    };
    let dim = |said: SharedString| text(said, 12.0, 16.0, 400.0, t.ink_dim);
    let said = div()
        .min_w_0()
        .child(dim(words.t("currentQueuePage.playingFrom")))
        .child(cut(text(name, 15.0, 20.0, 600.0, t.ink)))
        .child(dim(words.length(length)));
    div()
        .flex_none()
        .my(tw(5.0))
        .mr(tw(4.0))
        .flex()
        .items_center()
        .gap(tw(4.0))
        .p(tw(3.0))
        .rounded(css(12.0))
        .bg(t.surface_1)
        .child(div().flex_none().size(side).rounded(corner).shadow(vec![shadow]).child(picture))
        .child(said)
}
