//! `cargo run -p nemora-app --example view_state -- <profile>/nemora.db`: reads the view's state from a
//! profile, read-only, and says for each slice whether reading and writing it back gives the stored
//! text unchanged, as it must for a slice the web view wrote.

use nemora_app::store;
use nemora_app::view_state::SLICES;
use nemora_core::db::Db;

fn main() {
    let path = std::env::args().nth(1).expect("usage: view_state <nemora.db>");
    let db = Db::open_read_only(std::path::Path::new(&path)).expect("open the profile");
    let stored = store::read(&db).expect("read the view's state");
    for (name, error) in &stored.unreadable {
        println!("{name}: unreadable: {error}");
    }
    for name in SLICES {
        let text = nemora_core::settings::device(&db, &format!("view.{name}")).unwrap();
        let written = stored.state.text(name).unwrap();
        let verdict = match text.as_ref().and_then(|value| value.as_str()) {
            None => "not stored, defaults".to_owned(),
            Some(text) if text == written => format!("same ({} bytes)", text.len()),
            Some(text) => format!(
                "differs\n  stored  {}\n  written {}",
                &text[..text.len().min(300)],
                &written[..written.len().min(300)]
            ),
        };
        println!("{name}: {verdict}");
    }
}
