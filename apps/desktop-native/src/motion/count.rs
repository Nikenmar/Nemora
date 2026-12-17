//! `useCountUp` (A15): a figure counts up from naught the first time it is drawn. A text such as
//! "2.56 K" or "~137 hours" counts its first number and keeps the rest.

use gpui_kit::*;

use super::{Curve, Timing, ms, share};

/// How long it counts, slowing down (`1 - (1 - t)³`).
const COUNTS: Timing = Timing::new(ms(600), Curve::Count);

/// `value` as `look` draws it, counting up while it is new.
pub fn counting(
    id: impl Into<ElementId>,
    value: impl Into<SharedString>,
    look: impl FnOnce(SharedString) -> AnyElement + 'static,
) -> Counting {
    Counting { id: id.into(), value: value.into(), look: Box::new(look) }
}

/// See [`counting`].
#[derive(IntoElement)]
pub struct Counting {
    id: ElementId,
    value: SharedString,
    look: Box<dyn FnOnce(SharedString) -> AnyElement>,
}

impl RenderOnce for Counting {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let began = *window.use_keyed_state(self.id, cx, |_, cx| cx.background_executor().now()).read(cx);
        let shown = share(began, COUNTS, window, cx).and_then(|share| counted(&self.value, share));
        (self.look)(shown.map_or(self.value, SharedString::from))
    }
}

/// The text with its first number at `share` of its way from naught; none without a number. The
/// number keeps its own decimal mark (3.0.5 put a point for a comma).
fn counted(text: &str, share: f32) -> Option<String> {
    let start = text.find(|c: char| c.is_ascii_digit())?;
    let whole = text[start..].find(|c: char| !c.is_ascii_digit()).map_or(text.len(), |end| start + end);
    let mark = text[whole..].chars().next().filter(|mark| matches!(mark, '.' | ','));
    let fraction = mark.map_or(0, |_| text[whole + 1..].chars().take_while(char::is_ascii_digit).count());
    let end = if fraction > 0 { whole + 1 + fraction } else { whole };
    let number: f64 = text[start..end].replace(',', ".").parse().ok()?;
    // Halves away from naught, as `toFixed` rounds them.
    let scale = 10f64.powi(fraction as i32);
    let now = format!("{:.*}", fraction, (number * f64::from(share) * scale).round() / scale);
    let now = match mark.filter(|_| fraction > 0) {
        Some(',') => now.replace('.', ","),
        _ => now,
    };
    Some(format!("{}{now}{}", &text[..start], &text[end..]))
}

#[cfg(test)]
mod tests {
    use super::counted;

    #[test]
    fn the_first_number_counts_and_the_rest_stays() {
        assert_eq!(counted("~137 hours", 0.5).as_deref(), Some("~69 hours"));
        assert_eq!(counted("2.56 K", 0.5).as_deref(), Some("1.28 K"));
        assert_eq!(counted("2,56 K", 1.0).as_deref(), Some("2,56 K"));
        assert_eq!(counted("12", 0.0).as_deref(), Some("0"));
        assert_eq!(counted("-", 0.5), None);
    }
}
