//! Many things of one size inside whatever scrolls them (`VirtualizedList`, `VirtualizedGrid`): it
//! is as tall as all of them, and only those in view are made. Unlike GPUI's `uniform_list` it does
//! not scroll by itself, so a page's header scrolls with its list, and it can stand in columns.

use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::*;

/// Rows kept ready above and below the view, so a step of the wheel finds them made.
const SPARE_ROWS: usize = 2;

type Make = Box<dyn Fn(Range<usize>, &mut Window, &mut App) -> Vec<AnyElement>>;

/// Where the list was drawn last, and how its things stand.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Spot {
    pub bounds: Bounds<Pixels>,
    pub columns: usize,
    pub row: Pixels,
}

impl Spot {
    /// The box of the thing number `at`, in the window.
    pub fn of(&self, at: usize) -> Bounds<Pixels> {
        let columns = self.columns.max(1);
        let width = self.bounds.size.width / columns as f32;
        let corner = point(width * (at % columns) as f32, self.row * (at / columns) as f32);
        Bounds::new(self.bounds.origin + corner, size(width, self.row))
    }
}

pub struct Windowed {
    id: ElementId,
    count: usize,
    row: Pixels,
    /// The least width of a column; none for one column.
    column: Option<Pixels>,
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
    Windowed { id: id.into(), count, row: height, column: None, spot: None, make: Box::new(make) }
}

/// `count` cells of one height in as many columns, no narrower than the cell's width, as there is
/// room for (`repeat(auto-fill, minmax(<width>, 1fr))`). Each thing is in the middle of its cell.
pub fn grid(
    id: impl Into<ElementId>,
    count: usize,
    cell: Size<Pixels>,
    make: impl Fn(Range<usize>, &mut Window, &mut App) -> Vec<AnyElement> + 'static,
) -> Windowed {
    Windowed { column: Some(cell.width), ..rows(id, count, cell.height, make) }
}

impl Windowed {
    /// Keeps where it is drawn in `spot`.
    pub fn keep(mut self, spot: &Rc<Cell<Spot>>) -> Self {
        self.spot = Some(spot.clone());
        self
    }
}

fn columns(width: Pixels, least: Option<Pixels>) -> usize {
    // A width that came out of the layout a hair short still holds its columns.
    least.map_or(1, |least| ((width + px(0.01)) / least).floor().max(1.0) as usize)
}

/// The rows that meet the view, with the spare ones.
fn in_view(top: Pixels, view: Range<Pixels>, row: Pixels, count: usize) -> Range<usize> {
    if count == 0 || row <= px(0.0) || view.end <= view.start {
        return 0..0;
    }
    let at = |y: Pixels| ((y - top) / row).max(0.0);
    let first = (at(view.start).floor() as usize).saturating_sub(SPARE_ROWS);
    let last = at(view.end).ceil() as usize + SPARE_ROWS;
    first.min(count)..last.min(count)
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
        let (count, row, column) = (self.count, self.row, self.column);
        let layout = window.request_measured_layout(style, move |known, available, _, _| {
            let width = known.width.unwrap_or(match available.width {
                AvailableSpace::Definite(width) => width,
                AvailableSpace::MinContent | AvailableSpace::MaxContent => column.unwrap_or_default(),
            });
            size(width, row * count.div_ceil(columns(width, column)) as f32)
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
        let columns = columns(width, self.column);
        if let Some(spot) = &self.spot {
            spot.set(Spot { bounds: Bounds::new(origin, size(width, bounds.size.height)), columns, row: self.row });
        }
        let view = window.content_mask().bounds;
        let lines = in_view(origin.y, view.top()..view.bottom(), self.row, self.count.div_ceil(columns));
        let range = lines.start * columns..(lines.end * columns).min(self.count);
        let cell = size(width / columns as f32, self.row);
        let room = cell.map(AvailableSpace::Definite);
        let is_grid = self.column.is_some();
        let mut things = (self.make)(range.clone(), window, cx);
        for (thing, at) in things.iter_mut().zip(range) {
            let corner = point(cell.width * (at % columns) as f32, self.row * (at / columns) as f32);
            let own = thing.layout_as_root(room, window, cx);
            let inset = if is_grid {
                point((cell.width - own.width) / 2.0, (cell.height - own.height) / 2.0)
            } else {
                Point::default()
            };
            thing.prepaint_at(origin + corner + inset, window, cx);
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
    use gpui_kit::px;

    use super::{columns, in_view};

    #[test]
    fn only_the_rows_in_view_are_made() {
        let view = |top: f32, from: f32, to: f32| in_view(px(top), px(from)..px(to), px(50.0), 100);
        assert_eq!(view(100.0, 0.0, 600.0), 0..12);
        assert_eq!(view(-1000.0, 0.0, 600.0), 18..34);
        assert_eq!(view(-4900.0, 0.0, 600.0), 96..100);
        // Scrolled away either way.
        assert_eq!(view(900.0, 0.0, 600.0), 0..2);
        assert_eq!(view(-9000.0, 0.0, 600.0), 100..100);
        assert_eq!(in_view(px(0.0), px(0.0)..px(600.0), px(50.0), 0), 0..0);
    }

    #[test]
    fn columns_fill_the_width() {
        assert_eq!(columns(px(1000.0), Some(px(200.0))), 5);
        assert_eq!(columns(px(999.995), Some(px(200.0))), 5);
        assert_eq!(columns(px(150.0), Some(px(200.0))), 1);
        assert_eq!(columns(px(1000.0), None), 1);
    }
}
