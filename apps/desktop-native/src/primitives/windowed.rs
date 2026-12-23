//! Many things of one size inside whatever scrolls them (`VirtualizedList`, `VirtualizedGrid`): it
//! is as tall as all of them, and only those in view are made. Unlike GPUI's `uniform_list` it does
//! not scroll by itself, so a page's header scrolls with its list, and it can stand in columns or
//! be wrapped like words.

use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::*;

/// Rows made above and below the view unless [`Windowed::spare`] says otherwise: their pictures are on
/// their way before they are seen.
const SPARE_ROWS: f32 = 2.0;

type Make = Box<dyn Fn(Range<usize>, &mut Window, &mut App) -> Vec<AnyElement>>;

/// How the things share the width.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
enum Columns {
    /// Each thing is as wide as the list.
    #[default]
    One,
    /// As many as there is room for at this width, which then share what is left.
    Fill(Pixels),
    /// Each is as wide as it is, with a gap between two, from the left or in the middle.
    Wrap { width: Pixels, gap: Pixels, is_centred: bool },
}

impl Columns {
    fn count(self, width: Pixels) -> usize {
        // A width that came out of the layout a hair short still holds its columns.
        let fit = |width: Pixels, of: Pixels| ((width + px(0.01)) / of).floor().max(1.0) as usize;
        match self {
            Columns::One => 1,
            Columns::Fill(least) => fit(width, least),
            Columns::Wrap { width: own, gap, .. } => fit(width + gap, own + gap),
        }
    }
}

/// Where the list was drawn last, and how its things stand.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Spot {
    pub bounds: Bounds<Pixels>,
    pub columns: usize,
    /// From the top of a row to the top of the next one.
    pub row: Pixels,
    count: usize,
    by: Columns,
}

impl Spot {
    /// The box of the thing number `at`, in the window.
    pub fn of(&self, at: usize) -> Bounds<Pixels> {
        let columns = self.columns.max(1);
        let (line, at) = (at / columns, at % columns);
        let (left, step, width, height) = match self.by {
            Columns::One | Columns::Fill(_) => {
                let width = self.bounds.size.width / columns as f32;
                (px(0.0), width, width, self.row)
            }
            Columns::Wrap { width, gap, is_centred } => {
                let on_line = self.count.saturating_sub(line * columns).clamp(1, columns);
                let left = self.bounds.size.width - width * on_line as f32 - gap * (on_line - 1) as f32;
                (if is_centred { left / 2.0 } else { px(0.0) }, width + gap, width, self.row - gap)
            }
        };
        let corner = point(left + step * at as f32, self.row * line as f32);
        Bounds::new(self.bounds.origin + corner, size(width, height))
    }

    /// The place among the things that a point is at: the one it is over, or the end of its row.
    pub fn at(&self, mouse: Point<Pixels>) -> usize {
        let columns = self.columns.max(1);
        let lines = self.count.div_ceil(columns);
        if lines == 0 || self.row <= px(0.0) || mouse.y < self.bounds.top() {
            return 0;
        }
        let line = ((mouse.y - self.bounds.top()) / self.row) as usize;
        if line >= lines {
            return self.count;
        }
        let row = line * columns..((line + 1) * columns).min(self.count);
        row.clone().find(|&at| mouse.x < self.of(at).right()).unwrap_or(row.end - 1)
    }
}

pub struct Windowed {
    id: ElementId,
    count: usize,
    row: Pixels,
    by: Columns,
    /// Below each row but the last.
    gap: Pixels,
    /// How far above and below the view a row is still made.
    spare: Pixels,
    /// One that is made wherever it stands.
    always: Option<usize>,
    spot: Option<Rc<Cell<Spot>>>,
    make: Make,
}

/// `count` rows of one height. `make` gives those of a range.
pub fn rows(
    id: impl Into<ElementId>,
    count: usize,
    height: Pixels,
    make: impl Fn(Range<usize>, &mut Window, &mut App) -> Vec<AnyElement> + 'static,
) -> Windowed {
    let gap = px(0.0);
    Windowed {
        id: id.into(),
        count,
        row: height,
        by: Columns::One,
        gap,
        spare: height * SPARE_ROWS,
        always: None,
        spot: None,
        make: Box::new(make),
    }
}

/// `count` cells of one height in as many columns, no narrower than the cell's width, as there is
/// room for (`repeat(auto-fill, minmax(<width>, 1fr))`). Each thing is in the middle of its cell.
pub fn grid(
    id: impl Into<ElementId>,
    count: usize,
    cell: Size<Pixels>,
    make: impl Fn(Range<usize>, &mut Window, &mut App) -> Vec<AnyElement> + 'static,
) -> Windowed {
    Windowed { by: Columns::Fill(cell.width), ..rows(id, count, cell.height, make) }
}

/// `count` things of one size, as many on a line as there is room for, with a gap between them
/// (`flex-wrap`). A line stands from the left, or in the middle.
pub fn wrap(
    id: impl Into<ElementId>,
    count: usize,
    thing: Size<Pixels>,
    gap: Pixels,
    is_centred: bool,
    make: impl Fn(Range<usize>, &mut Window, &mut App) -> Vec<AnyElement> + 'static,
) -> Windowed {
    let by = Columns::Wrap { width: thing.width, gap, is_centred };
    Windowed { by, gap, ..rows(id, count, thing.height + gap, make) }
}

impl Windowed {
    /// Keeps where it is drawn in `spot`.
    pub fn keep(mut self, spot: &Rc<Cell<Spot>>) -> Self {
        self.spot = Some(spot.clone());
        self
    }

    /// Makes only the rows that come this near to the view: a row nobody sees costs every frame as much
    /// as one that is seen.
    pub fn spare(mut self, near: Pixels) -> Self {
        self.spare = near;
        self
    }

    /// The thing number `at` is made even out of view: the one that has the keyboard's focus hears no
    /// key otherwise.
    pub fn always(mut self, at: Option<usize>) -> Self {
        self.always = at.filter(|&at| at < self.count);
        self
    }
}

/// The rows that meet the view, or come this near to it.
fn in_view(top: Pixels, view: Range<Pixels>, row: Pixels, count: usize, near: Pixels) -> Range<usize> {
    if count == 0 || row <= px(0.0) || view.end <= view.start {
        return 0..0;
    }
    // A negative number of rows is none.
    let first = ((view.start - near - top) / row).floor();
    let last = ((view.end + near - top) / row).ceil();
    (first as usize).min(count)..(last as usize).min(count)
}

impl Element for Windowed {
    type RequestLayoutState = ();
    type PrepaintState = Vec<AnyElement>;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        _: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.flex_shrink = 0.0;
        let (count, row, by, gap) = (self.count, self.row, self.by, self.gap);
        let layout = window.request_measured_layout(style, move |known, available, _, _| {
            let width = known.width.unwrap_or(match (available.width, by) {
                (AvailableSpace::Definite(width), _) => width,
                (_, Columns::Fill(width) | Columns::Wrap { width, .. }) => width,
                (_, Columns::One) => px(0.0),
            });
            size(width, (row * count.div_ceil(by.count(width)) as f32 - gap).max(px(0.0)))
        });
        (layout, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Vec<AnyElement> {
        let origin = bounds.origin + window.last_layout_residual();
        let width = bounds.size.width + window.last_layout_size_residual().width;
        let columns = self.by.count(width);
        let bounds = Bounds::new(origin, size(width, bounds.size.height));
        let spot = Spot { bounds, columns, row: self.row, count: self.count, by: self.by };
        if let Some(keep) = &self.spot {
            keep.set(spot);
        }
        let view = window.content_mask().bounds;
        let lines = in_view(origin.y, view.top()..view.bottom(), self.row, self.count.div_ceil(columns), self.spare);
        let range = (lines.start * columns).min(self.count)..(lines.end * columns).min(self.count);
        let is_grid = matches!(self.by, Columns::Fill(_));
        let mut things = (self.make)(range.clone(), window, cx);
        let always = self.always.filter(|at| !range.contains(at));
        if let Some(at) = always {
            things.extend((self.make)(at..at + 1, window, cx));
        }
        for (thing, at) in things.iter_mut().zip(range.chain(always)) {
            let cell = spot.of(at);
            let own = thing.layout_as_root(cell.size.map(AvailableSpace::Definite), window, cx);
            let inset = if is_grid {
                point((cell.size.width - own.width) / 2.0, (cell.size.height - own.height) / 2.0)
            } else {
                Point::default()
            };
            let origin = cell.origin + inset;
            // Each of those that are wrapped begins at a whole device pixel, as what has
            // `contain: paint` does in Chromium, so all are drawn equally large.
            let is_whole = matches!(self.by, Columns::Wrap { .. });
            let scale = window.scale_factor();
            let whole = |at: Pixels| px((f32::from(at) * scale).round() / scale);
            thing.prepaint_at(if is_whole { origin.map(whole) } else { origin }, window, cx);
        }
        things
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        things: &mut Vec<AnyElement>,
        window: &mut Window,
        cx: &mut App,
    ) {
        for thing in things {
            thing.paint(window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Bounds, point, px, size};

    use super::{Columns, Spot, in_view};

    #[test]
    fn only_the_rows_in_view_are_made() {
        let view = |top: f32, from: f32, to: f32| in_view(px(top), px(from)..px(to), px(50.0), 100, px(100.0));
        assert_eq!(view(100.0, 0.0, 600.0), 0..12);
        assert_eq!(view(-1000.0, 0.0, 600.0), 18..34);
        assert_eq!(view(-4900.0, 0.0, 600.0), 96..100);
        // Near the view, only the spare ones; scrolled away either way, none.
        assert_eq!(view(650.0, 0.0, 600.0), 0..1);
        assert_eq!(view(900.0, 0.0, 600.0), 0..0);
        assert_eq!(view(-9000.0, 0.0, 600.0), 100..100);
        assert_eq!(in_view(px(0.0), px(0.0)..px(600.0), px(50.0), 0, px(100.0)), 0..0);
        let bare = |top: f32, near: f32| in_view(px(top), px(0.0)..px(600.0), px(50.0), 100, px(near));
        assert_eq!((bare(-120.0, 0.0), bare(-105.0, 0.0), bare(-105.0, 10.0)), (2..15, 2..15, 1..15));
    }

    #[test]
    fn columns_fill_the_width() {
        let fill = Columns::Fill(px(200.0));
        assert_eq!(fill.count(px(1000.0)), 5);
        assert_eq!(fill.count(px(999.995)), 5);
        assert_eq!(fill.count(px(150.0)), 1);
        assert_eq!(Columns::One.count(px(1000.0)), 1);
    }

    /// Things of 90 by 50 with a gap of 10, three on a line.
    fn wrapped(count: usize, is_centred: bool) -> Spot {
        let by = Columns::Wrap { width: px(90.0), gap: px(10.0), is_centred };
        let columns = by.count(px(310.0));
        Spot {
            bounds: Bounds::new(point(px(5.0), px(100.0)), size(px(310.0), px(0.0))),
            columns,
            row: px(60.0),
            count,
            by,
        }
    }

    #[test]
    fn wrapped_things_stand_from_the_left_or_in_the_middle() {
        assert_eq!(wrapped(4, false).columns, 3);
        let corner = |spot: Spot, at: usize| spot.of(at).origin;
        assert_eq!(corner(wrapped(4, false), 2), point(px(205.0), px(100.0)));
        assert_eq!(corner(wrapped(4, false), 3), point(px(5.0), px(160.0)));
        assert_eq!(corner(wrapped(4, true), 0), point(px(15.0), px(100.0)));
        assert_eq!(corner(wrapped(4, true), 3), point(px(115.0), px(160.0)));
        assert_eq!(wrapped(4, true).of(3).size, size(px(90.0), px(50.0)));
    }

    #[test]
    fn a_point_is_at_a_place_among_the_wrapped() {
        let at = |x: f32, y: f32| wrapped(5, false).at(point(px(x), px(y)));
        assert_eq!(at(0.0, 0.0), 0);
        assert_eq!((at(10.0, 110.0), at(90.0, 110.0), at(96.0, 110.0), at(300.0, 110.0)), (0, 0, 1, 2));
        assert_eq!((at(10.0, 170.0), at(110.0, 170.0), at(300.0, 170.0)), (3, 4, 4));
        assert_eq!(at(10.0, 400.0), 5);
        assert_eq!(wrapped(0, false).at(point(px(10.0), px(110.0))), 0);
    }
}
