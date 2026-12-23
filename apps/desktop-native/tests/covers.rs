//! Which of a cover's two thumbnails a list takes: the small one for rows, the large one for cards.

mod stand;

use nemora_core::tags::{TagEdit, write_tags};
use nemora_desktop_native::shelf::Store;
use nemora_desktop_native::songs::{self, SongItem};
use stand::Place;

/// The size in the name of the thumbnail of each song that has a cover.
fn thumbs(songs: Vec<SongItem>) -> Vec<String> {
    let name = |song: SongItem| Some(song.cover?.file_stem()?.to_str()?.rsplit('-').next()?.to_owned());
    songs.into_iter().filter_map(name).collect()
}

#[test]
fn a_shelf_has_large_covers_and_the_rows_small_ones() {
    let place = Place::new();
    let mut picture = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(8, 8, image::Rgb([200, 30, 30]))
        .write_to(&mut picture, image::ImageFormat::Png)
        .unwrap();
    let edit = TagEdit { title: "a".to_owned(), cover: Some(picture.into_inner()), ..TagEdit::default() };
    write_tags(&place.0.join("music").join("a.wav"), &edit).unwrap();
    nemora_shell::app::App::open(&place.profile()).unwrap().scan().unwrap();

    let sort = "dateAddedAscending";
    let read = Store::Profile(place.profile()).read(|reader| {
        let rows = songs::all(reader, "notSelected", sort)?;
        let ids: Vec<String> = rows.iter().map(|song| song.id.to_string()).collect();
        Ok([rows, songs::first(reader, sort, 40)?, songs::shelf(reader, &ids, sort, 40)?].map(thumbs))
    });
    let [rows, newest, shelf] = read.unwrap();
    assert_eq!(rows, ["128"]);
    assert_eq!(newest, ["512"], "the shelf of the newest songs");
    assert_eq!(shelf, ["512"]);
}
