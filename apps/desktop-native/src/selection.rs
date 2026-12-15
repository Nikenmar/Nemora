//! Several things chosen at once (`multipleSelectionsData`): of one kind, in the order they were
//! chosen, for the whole window, so they stay chosen from page to page.

use gpui_kit::Context;

/// What is chosen; another kind starts over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Songs,
    Artists,
    Albums,
    Genres,
    Playlists,
    Folders,
}

/// Whoever marks what is chosen observes this entity.
#[derive(Debug, Default)]
pub struct Selection {
    kind: Option<Kind>,
    ids: Vec<String>,
}

impl Selection {
    /// Whether things of this kind are being chosen, though none may be yet.
    pub fn is_on(&self, kind: Kind) -> bool {
        self.kind == Some(kind)
    }

    /// The chosen ones of this kind.
    pub fn ids(&self, kind: Kind) -> &[String] {
        if self.is_on(kind) { &self.ids } else { &[] }
    }

    pub fn has(&self, kind: Kind, id: &str) -> bool {
        self.ids(kind).iter().any(|chosen| chosen == id)
    }

    fn set(&mut self, kind: Option<Kind>, ids: Vec<String>, cx: &mut Context<Self>) {
        if self.kind != kind || self.ids != ids {
            (self.kind, self.ids) = (kind, ids);
            cx.notify();
        }
    }

    /// Starts choosing things of this kind, or ends it.
    pub fn toggle_mode(&mut self, kind: Kind, cx: &mut Context<Self>) {
        let kind = (!self.is_on(kind)).then_some(kind);
        self.set(kind, Vec::new(), cx);
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.set(None, Vec::new(), cx);
    }

    /// Chooses this one, or no longer.
    pub fn toggle(&mut self, kind: Kind, id: &str, cx: &mut Context<Self>) {
        let mut ids = self.ids(kind).to_vec();
        match ids.iter().position(|chosen| chosen == id) {
            Some(at) => {
                ids.remove(at);
            }
            None => ids.push(id.to_owned()),
        }
        self.set(Some(kind), ids, cx);
    }

    /// Chooses everything from the one chosen last up to this one of the list, and that one alone
    /// when there is none.
    pub fn up_to<'a>(&mut self, kind: Kind, list: impl IntoIterator<Item = &'a str>, id: &str, cx: &mut Context<Self>) {
        let list: Vec<&str> = list.into_iter().collect();
        let mut ids = self.ids(kind).to_vec();
        let place = |id: &str| list.iter().position(|listed| *listed == id);
        match ids.last().map(|last| (place(last), place(id))) {
            Some((Some(from), Some(to))) if from <= to => add(&mut ids, list[from..=to].iter().copied()),
            Some((Some(from), Some(to))) => add(&mut ids, list[to..=from].iter().rev().copied()),
            Some(_) => {}
            None => ids.push(id.to_owned()),
        }
        // The last one is where the next stretch starts.
        if let Some(at) = ids.iter().position(|chosen| chosen == id) {
            let id = ids.remove(at);
            ids.push(id);
        }
        self.set(Some(kind), ids, cx);
    }

    /// Chooses the whole list.
    pub fn all<'a>(&mut self, kind: Kind, list: impl IntoIterator<Item = &'a str>, cx: &mut Context<Self>) {
        let mut ids = self.ids(kind).to_vec();
        add(&mut ids, list);
        self.set(Some(kind), ids, cx);
    }

    /// What an act on this one is to be done to: every chosen one when it is among them.
    pub fn with(&self, kind: Kind, id: &str) -> Vec<String> {
        if self.has(kind, id) { self.ids.clone() } else { vec![id.to_owned()] }
    }
}

fn add<'a>(ids: &mut Vec<String>, more: impl IntoIterator<Item = &'a str>) {
    let mut known: std::collections::HashSet<String> = ids.iter().cloned().collect();
    ids.extend(more.into_iter().filter(|id| known.insert((*id).to_owned())).map(str::to_owned));
}

#[cfg(test)]
mod tests {
    use gpui_kit::{AppContext, TestAppContext};

    use super::*;

    const LIST: [&str; 5] = ["a", "b", "c", "d", "e"];

    #[gpui_kit::test]
    fn a_stretch_goes_from_the_last_one_either_way(cx: &mut TestAppContext) {
        let selection = cx.new(|_| Selection::default());
        selection.update(cx, |s, cx| {
            s.up_to(Kind::Songs, LIST, "c", cx);
            assert_eq!(s.ids(Kind::Songs), ["c"]);
            s.up_to(Kind::Songs, LIST, "e", cx);
            assert_eq!(s.ids(Kind::Songs), ["c", "d", "e"]);
            s.up_to(Kind::Songs, LIST, "b", cx);
            assert_eq!(s.ids(Kind::Songs), ["c", "d", "e", "b"]);
            s.all(Kind::Songs, LIST, cx);
            assert_eq!(s.ids(Kind::Songs).len(), 5);
            assert_eq!(s.with(Kind::Songs, "z"), ["z"]);
            assert_eq!(s.with(Kind::Songs, "a").len(), 5);
        });
    }

    #[gpui_kit::test]
    fn another_kind_starts_over(cx: &mut TestAppContext) {
        let selection = cx.new(|_| Selection::default());
        selection.update(cx, |s, cx| {
            s.toggle(Kind::Songs, "a", cx);
            s.toggle(Kind::Songs, "b", cx);
            s.toggle(Kind::Songs, "a", cx);
            assert_eq!(s.ids(Kind::Songs), ["b"]);
            s.toggle(Kind::Albums, "x", cx);
            assert!(!s.is_on(Kind::Songs));
            assert_eq!(s.ids(Kind::Albums), ["x"]);
            s.toggle_mode(Kind::Albums, cx);
            assert!(!s.is_on(Kind::Albums) && s.ids(Kind::Albums).is_empty());
            s.toggle_mode(Kind::Albums, cx);
            assert!(s.is_on(Kind::Albums) && s.ids(Kind::Albums).is_empty());
        });
    }
}
