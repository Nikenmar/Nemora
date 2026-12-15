//! A title in as many lines as it needs, up to a number of them, all about as long (`line-clamp`,
//! `text-wrap: balance`). It takes the whole width it is given.

use gpui_kit::*;

use super::balanced::balanced;
use super::{text, tracked};
use crate::css::{css, css_line};
use crate::theme::Tokens;

type Size2 = gpui_kit::Size<Pixels>;

pub struct Headline {
    title: SharedString,
    size: f32,
    line: f32,
    weight: f32,
    tracking: f32,
    most: usize,
}

impl Headline {
    /// A title of this font size and line height, in CSS pixels.
    pub fn new(title: impl Into<SharedString>, size: f32, line: f32) -> Self {
        Self { title: title.into(), size, line, weight: 600.0, tracking: -0.01, most: 2 }
    }

    pub fn weight(mut self, weight: f32) -> Self {
        self.weight = weight;
        self
    }

    /// Its letter spacing, in em.
    pub fn tracking(mut self, em: f32) -> Self {
        self.tracking = em;
        self
    }

    /// The most lines it may take.
    pub fn most(mut self, most: usize) -> Self {
        self.most = most;
        self
    }

    fn lines(&self, width: Pixels, window: &Window) -> Vec<SharedString> {
        let mut font = window.text_style().font();
        font.weight = FontWeight(self.weight);
        font.features = FontFeatures(std::sync::Arc::new(vec![letter_spacing_feature(self.tracking)]));
        let mut lines = balanced(&self.title, css(self.size), &font, width, window).lines;
        if lines.len() > self.most {
            // What is cut is cut at the end of the last line.
            let rest = lines.split_off(self.most - 1).join(" ");
            lines.push(rest.into());
        }
        lines
    }
}

impl Element for Headline {
    type RequestLayoutState = ();
    type PrepaintState = AnyElement;

    fn id(&self) -> Option<ElementId> {
        None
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
        let title = Self { title: self.title.clone(), ..*self };
        let layout = window.request_measured_layout(style, move |known, available, window, _| {
            let width = known.width.unwrap_or(match available.width {
                AvailableSpace::Definite(width) => width,
                AvailableSpace::MinContent | AvailableSpace::MaxContent => return Size2::default(),
            });
            size(width, css_line(title.line) * title.lines(width, window).len() as f32)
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
    ) -> AnyElement {
        let ink = cx.global::<Tokens>().ink;
        let lines = self.lines(bounds.size.width, window);
        let line = |line| tracked(text(line, self.size, self.line, self.weight, ink), self.tracking).truncate();
        let mut title = div().w(bounds.size.width).children(lines.into_iter().map(line)).into_any_element();
        title.prepaint_as_root(bounds.origin, bounds.size.map(AvailableSpace::Definite), window, cx);
        title
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        title: &mut AnyElement,
        window: &mut Window,
        cx: &mut App,
    ) {
        title.paint(window, cx);
    }
}
