//! CSS `text-wrap: balance`: a text broken into as few lines as fit, all about as long.

use gpui_kit::*;
use icu_segmenter::LineSegmenter;

/// A text laid out: its lines and the width of the longest one.
#[derive(Debug, Clone, PartialEq)]
pub struct Balanced {
    pub lines: Vec<SharedString>,
    pub width: Pixels,
}

/// The width of `text` on one line.
pub fn width_of(text: &SharedString, size: Pixels, font: &Font, window: &Window) -> Pixels {
    shape(text, size, font, window).width()
}

/// CSS's min-content width of a text that wraps between its words: the width of its longest word.
pub fn longest_word(text: &str, size: Pixels, font: &Font, window: &Window) -> Pixels {
    text.split_whitespace()
        .map(|word| width_of(&SharedString::from(word.to_owned()), size, font, window))
        .fold(px(0.0), |longest, width| if width > longest { width } else { longest })
}

fn shape(text: &SharedString, size: Pixels, font: &Font, window: &Window) -> ShapedLine {
    let run = TextRun {
        len: text.len(),
        font: font.clone(),
        color: black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window.text_system().shape_line(text.clone(), size, &[run], None)
}

/// Breaks `text`, which has no line breaks of its own, to fit into `width`.
pub fn balanced(text: &SharedString, size: Pixels, font: &Font, width: Pixels, window: &Window) -> Balanced {
    if text.is_empty() {
        return Balanced { lines: Vec::new(), width: px(0.0) };
    }
    let shaped = shape(text, size, font, window);
    let ends: Vec<usize> =
        LineSegmenter::new_for_non_complex_scripts(Default::default()).segment_str(text).filter(|at| *at > 0).collect();
    let mut start = 0;
    let mut pieces = Vec::with_capacity(ends.len());
    for end in ends {
        // A space at the end of a line takes no room.
        let seen = start + text[start..end].trim_end().len();
        pieces.push(Piece {
            start,
            end: seen,
            left: shaped.x_for_index(start).into(),
            right: shaped.x_for_index(seen).into(),
        });
        start = end;
    }
    let firsts = balance(&pieces, width.into());
    let mut lines = Vec::with_capacity(firsts.len());
    let mut widest = 0.0_f32;
    for (at, first) in firsts.iter().enumerate() {
        let last = firsts.get(at + 1).copied().unwrap_or(pieces.len()) - 1;
        lines.push(SharedString::from(text[pieces[*first].start..pieces[last].end].to_owned()));
        widest = widest.max(pieces[last].right - pieces[*first].left);
    }
    Balanced { lines, width: px(widest) }
}

/// What stays together: its place in the text and where it is drawn on one line.
struct Piece {
    start: usize,
    end: usize,
    left: f32,
    right: f32,
}

/// The first piece of every line, each line as full as it goes.
fn fill(pieces: &[Piece], width: f32) -> Vec<usize> {
    let mut firsts = vec![0];
    for (at, piece) in pieces.iter().enumerate() {
        let first = firsts[firsts.len() - 1];
        if at > first && piece.right - pieces[first].left > width {
            firsts.push(at);
        }
    }
    firsts
}

/// [`fill`] into the narrowest width that needs no more lines.
fn balance(pieces: &[Piece], width: f32) -> Vec<usize> {
    let lines = fill(pieces, width);
    if lines.len() == 1 {
        return lines;
    }
    let (mut short, mut enough) = (0.0, width);
    // Down to 1/64 px, the unit of the web view's layout.
    while enough - short > 1.0 / 64.0 {
        let middle = (short + enough) / 2.0;
        match fill(pieces, middle).len() > lines.len() {
            true => short = middle,
            false => enough = middle,
        }
    }
    fill(pieces, enough)
}

#[cfg(test)]
mod tests {
    use super::{Piece, balance, fill};

    /// Words of these widths with a space of 1 between them.
    fn words(widths: &[f32]) -> Vec<Piece> {
        let mut left = 0.0;
        let piece = |width: &f32| {
            let piece = Piece { start: 0, end: 0, left, right: left + width };
            left += width + 1.0;
            piece
        };
        widths.iter().map(piece).collect()
    }

    #[test]
    fn lines_are_about_as_long_as_each_other() {
        let words = words(&[3.0, 3.0, 3.0, 3.0]);
        assert_eq!(fill(&words, 12.0), [0, 3]);
        assert_eq!(balance(&words, 12.0), [0, 2]);
        assert_eq!(balance(&words, 15.0), [0]);
    }

    #[test]
    fn a_word_wider_than_the_line_has_one_of_its_own() {
        assert_eq!(balance(&words(&[3.0, 20.0, 3.0]), 10.0), [0, 1, 2]);
    }
}
