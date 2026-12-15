//! What is known of a song beyond its page's head, a line for each thing
//! (`SongAdditionalInfoContainer.tsx`).

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_core::tags::FileDetails;
use nemora_core::time::civil_from_days;

use crate::css::{css, tw};
use crate::primitives::{fold_head, text};
use crate::songs::SongItem;
use crate::theme::Tokens;
use crate::words::Words;

/// The card, with its lines while it is open. `file` is what the file says, once it was read.
pub fn card(
    song: &SongItem,
    added_ms: i64,
    file: Option<&FileDetails>,
    is_open: bool,
    on_open: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Div {
    let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
    let title = words.t("songInfoPage.additionalSongInfo");
    let head = fold_head("song-details", ("info", title), (16.0, 24.0, 500.0), is_open, on_open, cx).h(tw(8.0));
    let card = div().w_full().rounded(css(12.0)).bg(Rgba { a: 0.7, ..t.surface_2 }).p(tw(4.0)).child(head);
    if !is_open {
        return card;
    }
    let line = |(at, (name, value)): (usize, (SharedString, SharedString))| {
        let under_mouse = Rgba { a: 0.5, ..t.canvas };
        div()
            .id(("song-detail", at))
            .debug_selector(|| format!("song-detail-{at}"))
            .rounded(css(6.0))
            .p(tw(2.0))
            .when(at % 2 == 0, |line| line.bg(Rgba { a: 0.25, ..t.canvas }))
            .hover(move |line| line.bg(under_mouse))
            .child(text(name, 14.0, 20.0, 400.0, t.ink_dim))
            .child(text(value, 16.0, 24.0, 400.0, t.ink).pl(tw(2.0)).whitespace_normal())
    };
    let lines = lines(song, added_ms, file, words).into_iter().enumerate().map(line);
    card.child(div().mt(tw(2.0)).flex().flex_col().gap(tw(2.0)).children(lines))
}

fn lines(
    song: &SongItem,
    added_ms: i64,
    file: Option<&FileDetails>,
    words: &Words,
) -> Vec<(SharedString, SharedString)> {
    let mut lines = Vec::new();
    let mut add = |key: &str, value: Option<String>| {
        if let Some(value) = value.filter(|value| !value.is_empty()) {
            lines.push((words.t(&format!("common.{key}")), value.into()));
        }
    };
    let none = FileDetails::default();
    let said = file.unwrap_or(&none);
    let path = song.path.as_deref();
    let format = path.and_then(|path| path.extension()).map(|format| format.to_string_lossy().to_uppercase());
    add("songTitle", Some(song.title.to_string()));
    add("duration", Some(words.length(song.duration_ms).to_string()));
    add("artist_other", Some(song.artists.join(", ")));
    add("album_one", song.album.as_ref().map(ToString::to_string));
    add("albumTrackNo", song.track.filter(|track| *track != 0).map(|track| track.to_string()));
    add("discNo", said.disc_no.map(|disc| disc.to_string()));
    add("releasedYear", Some(song.year.to_string()));
    add("publisher", said.publisher.clone());
    add("composer", said.composer.clone());
    add("copyright", said.copyright.clone());
    add("isrc", said.isrc.clone());
    add("bpm", said.bpm.clone());
    add("songAddedOn", Some(moment(added_ms)));
    add("fileFormat", format);
    add("sampleRate", said.sample_rate.map(|rate| format!("{rate} Hz")));
    add("bitDepth", said.bit_depth.map(|depth| format!("{depth} bit")));
    add("bitRate", said.bitrate_kbps.map(|rate| format!("{rate} Kbps")));
    let channels = said.channels.map(|count| words.count("common.channelWithCount", usize::from(count)).to_string());
    add("noOfAudioChannels", channels);
    add("fileSize", file.map(|file| size_of(file.size_bytes, words)));
    add("songLocation", path.map(|path| path.to_string_lossy().into_owned()));
    lines
}

/// A moment as `Date.toUTCString` tells it: "Wed, 16 Dec 2026 09:05:00 GMT".
fn moment(at_ms: i64) -> String {
    const DAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let seconds = at_ms.div_euclid(1000);
    let (day, second) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    let (year, month, date) = civil_from_days(day);
    let (weekday, month) = (DAYS[day.rem_euclid(7) as usize], MONTHS[(month - 1) as usize]);
    let (hour, minute, second) = (second / 3600, second / 60 % 60, second % 60);
    format!("{weekday}, {date:02} {month} {year} {hour:02}:{minute:02}:{second:02} GMT")
}

/// The size of a file with one digit after the point (`parseByteSizes.ts`).
fn size_of(bytes: u64, words: &Words) -> String {
    if bytes < 1 << 10 {
        return words.count("data.byteWithCount", bytes as usize).to_string();
    }
    let (mut size, mut unit) = (bytes as f64, "");
    for next in ["KB", "MB", "GB"] {
        if !unit.is_empty() && size < 1024.0 {
            break;
        }
        (size, unit) = (size / 1024.0, next);
    }
    format!("{} {unit}", (size * 10.0).round() / 10.0)
}

#[cfg(test)]
mod tests {
    use super::moment;

    #[test]
    fn a_moment_is_told_as_the_view_told_it() {
        assert_eq!(moment(0), "Thu, 01 Jan 1970 00:00:00 GMT");
        assert_eq!(moment(1_797_411_900_000), "Wed, 16 Dec 2026 09:05:00 GMT");
    }
}
