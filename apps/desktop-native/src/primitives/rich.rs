//! A text of several looks, broken into lines as one, some words of which may open something.

use std::ops::Range;
use std::rc::Rc;

use gpui_kit::*;

use crate::css::{css, css_line};
use crate::theme::Tokens;

type Open = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(Clone, Copy)]
enum Look {
    Strong,
    Echo,
    /// Echo, and underlined.
    Link,
}

#[derive(IntoElement)]
pub struct Rich {
    id: ElementId,
    text: String,
    looks: Vec<(Range<usize>, Look)>,
    links: Vec<(Range<usize>, Open)>,
    size: (f32, f32),
    is_dim: bool,
}

impl Rich {
    /// Text of this size and line height.
    pub fn new(id: impl Into<ElementId>, size: f32, line: f32) -> Self {
        Self {
            id: id.into(),
            text: String::new(),
            looks: Vec::new(),
            links: Vec::new(),
            size: (size, line),
            is_dim: false,
        }
    }

    /// In the grey ink, all but the strong words.
    pub fn dim(mut self) -> Self {
        self.is_dim = true;
        self
    }

    fn add(&mut self, words: &str) -> Range<usize> {
        let from = self.text.len();
        self.text.push_str(words);
        from..self.text.len()
    }

    pub fn plain(mut self, words: &str) -> Self {
        self.add(words);
        self
    }

    pub fn strong(mut self, words: &str) -> Self {
        let range = self.add(words);
        self.looks.push((range, Look::Strong));
        self
    }

    pub fn echo(mut self, words: &str) -> Self {
        let range = self.add(words);
        self.looks.push((range, Look::Echo));
        self
    }

    pub fn link(mut self, words: &str, open: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        let range = self.add(words);
        self.looks.push((range.clone(), Look::Link));
        self.links.push((range, Rc::new(open)));
        self
    }
}

impl RenderOnce for Rich {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.global::<Tokens>();
        let echo = Some(t.echo.into());
        let strong = Some(t.ink.into());
        let looks = self.looks.into_iter().map(|(range, look)| {
            let look = match look {
                Look::Strong => {
                    HighlightStyle { color: strong, font_weight: Some(FontWeight(600.0)), ..Default::default() }
                }
                Look::Echo => HighlightStyle { color: echo, ..Default::default() },
                Look::Link => HighlightStyle {
                    color: echo,
                    font_weight: Some(FontWeight::MEDIUM),
                    underline: Some(UnderlineStyle { thickness: px(1.0), color: echo, wavy: false }),
                    ..Default::default()
                },
            };
            (range, look)
        });
        let text = StyledText::new(self.text).with_highlights(looks);
        let (ranges, opens): (Vec<_>, Vec<_>) = self.links.into_iter().unzip();
        div()
            .text_size(css(self.size.0))
            .line_height(css_line(self.size.1))
            .text_color(if self.is_dim { t.ink_dim } else { t.ink })
            .whitespace_normal()
            .child(InteractiveText::new(self.id, text).on_click(ranges, move |at, window, cx| opens[at](window, cx)))
    }
}
