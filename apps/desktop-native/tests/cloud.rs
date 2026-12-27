//! Cloud Sync through the settings page of two windows, each with a library of its own, over a GitHub
//! made up here with real git behind it. A release build never asks any but the real one.
#![cfg(debug_assertions)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::TestAppContext;
use nemora_app::cloud::music::Music;
use nemora_app::cloud::{Order, Stage};
use nemora_core::playlists;
use nemora_desktop_native::navigation::Page;
use nemora_desktop_native::prompts::delete_songs;
use serde_json::json;

mod stand;

use stand::{Place, Stand, ids};

/// One account with one private repository. Whoever asks for a code has typed it already.
fn github(folder: &Path) -> String {
    let git = folder.join("vault.git");
    std::fs::create_dir_all(&git).unwrap();
    for args in [
        &["init", "--bare", "--initial-branch=main", "."][..],
        &["config", "uploadpack.allowFilter", "true"],
        &["config", "uploadpack.allowAnySHA1InWant", "true"],
    ] {
        assert!(self::git(&git).args(args).output().expect("git is needed for this test").status.success());
    }
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let own = address.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (own, git) = (own.clone(), git.clone());
            std::thread::spawn(move || answer(stream, &own, &git));
        }
    });
    address
}

/// The machine's own settings of git stay out of it.
fn git(folder: &Path) -> Command {
    let mut git = Command::new("git");
    git.current_dir(folder).env("GIT_CONFIG_GLOBAL", folder.join("none")).env("GIT_CONFIG_NOSYSTEM", "1");
    git
}

fn answer(mut stream: TcpStream, own: &str, folder: &Path) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let (mut first, mut length, mut is_in_chunks) = (String::new(), 0, false);
    reader.read_line(&mut first)?;
    loop {
        let mut header = String::new();
        reader.read_line(&mut header)?;
        let Some((name, value)) = header.trim_end().split_once(": ") else { break };
        if name.eq_ignore_ascii_case("content-length") {
            length = value.parse().unwrap();
        }
        is_in_chunks |= name.eq_ignore_ascii_case("transfer-encoding");
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    while is_in_chunks {
        let mut size = String::new();
        reader.read_line(&mut size)?;
        let Ok(size) = usize::from_str_radix(size.trim_end(), 16) else { return Ok(()) };
        let mut chunk = vec![0; size + 2];
        reader.read_exact(&mut chunk)?;
        is_in_chunks = size > 0;
        body.extend_from_slice(&chunk[..size]);
    }
    let path = first.split(' ').nth(1).unwrap().split('?').next().unwrap();
    let said = match path {
        "/login/device/code" => json!({
            "device_code": "d", "user_code": "WDJB-MJHT", "verification_uri": format!("{own}/login/device"), "expires_in": 900, "interval": 1,
        }),
        "/login/oauth/access_token" => json!({ "access_token": "made up" }),
        "/api/user" => json!({ "login": "listener" }),
        "/api/user/installations" => json!({ "installations": [{ "id": 7 }] }),
        "/api/user/installations/7/repositories" => json!({ "repositories": [{
            "full_name": "listener/nemora-vault", "clone_url": format!("{own}/listener/nemora-vault.git"), "private": true,
        }]}),
        _ => json!(null),
    };
    let mut out = said.to_string().into_bytes();
    if let Some(service) = path.split("/git-").nth(1) {
        let mut run = git(folder);
        run.args([service, "--stateless-rpc", "."]).env("GIT_PROTOCOL", "version=2");
        let mut child = run.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
        child.stdin.take().unwrap().write_all(&body)?;
        out = child.wait_with_output()?.stdout;
    }
    write!(stream, "HTTP/1.1 200 Said\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", out.len())?;
    stream.write_all(&out)
}

fn stage(stand: &mut Stand) -> Option<Stage> {
    stand.bar();
    let cloud = stand.shell.read_with(stand.cx, |shell, _| shell.parts().cloud.clone());
    cloud.read_with(stand.cx, |cloud, _| cloud.status().map(|status| status.stage.clone()))
}

/// Signs in, looks at what would come and go, and begins.
fn join(stand: &mut Stand) {
    stand.open(Page::Settings { section: Some("cloud".into()) });
    stand.wait_for("cloud-sign-in");
    stand.click("cloud-sign-in");
    stand.wait_for("cloud-open-github");
    stand.wait_for("cloud-join");
    stand.click("cloud-join");
    stand.wait_until("it syncs", |stand| stage(stand) == Some(Stage::On));
    stand.wait_until("it has synced", |stand| {
        let cloud = stand.shell.read_with(stand.cx, |shell, _| shell.parts().cloud.clone());
        cloud.read_with(stand.cx, |cloud, _| {
            let status = cloud.status().unwrap();
            status.synced_at.is_some() && status.doing.is_none() && status.problem.is_none()
        })
    });
}

fn names(stand: &mut Stand) -> Vec<String> {
    let mut names: Vec<_> =
        stand.with_app(|app| playlists::list(&app.read()).unwrap().into_iter().map(|list| list.name).collect());
    names.sort();
    names
}

fn music(stand: &mut Stand) -> Music {
    let cloud = stand.shell.read_with(stand.cx, |shell, _| shell.parts().cloud.clone());
    cloud.read_with(stand.cx, |cloud, _| cloud.status().unwrap().music.clone())
}

/// A song goes from here and from the repository by the user's word, and comes back from its bin.
fn deleted_everywhere_and_back(stand: &mut Stand) {
    let cloud = stand.shell.read_with(stand.cx, |shell, _| shell.parts().cloud.clone());
    cloud.update(stand.cx, |cloud, cx| cloud.order(Order::SendMusic(true), cx));
    stand.wait_until("the music is in the repository", |stand| {
        let weighed = music(stand).weighed;
        weighed.is_some_and(|weighed| weighed.same == 3 && weighed.to_send.songs == 0)
    });
    let song = stand.with_app(ids)[0].clone();
    let parts = stand.shell.read_with(stand.cx, |shell, _| shell.parts().clone());
    let file = parts
        .deck
        .read_with(stand.cx, |deck, _| deck.live().unwrap().files(std::slice::from_ref(&song))[0].path.clone());
    stand.cx.update(|window, cx| delete_songs::ask(vec![song], &parts, window, cx));
    for id in ["delete-everywhere", "delete-for-good", "delete-songs"] {
        stand.wait_for(id);
        stand.click(id);
    }
    stand.wait_until("it is in the bin", |stand| music(stand).bin.len() == 1);
    assert!(!file.exists() && music(stand).stored.songs == 2);
    stand.wait_for("cloud-bin-restore-all");
    stand.click("cloud-bin-restore-all");
    stand.wait_until("it is back", |stand| music(stand).bin.is_empty() && file.exists());
}

#[gpui_kit::test]
fn a_playlist_made_in_one_window_is_in_the_other(cx: &mut TestAppContext) {
    let (one, other, over) = (Place::new(), Place::new(), Arc::new(AtomicBool::new(false)));
    let address = github(&one.0);
    // SAFETY: the only test of this program, before it has started a thread that reads them.
    unsafe { std::env::set_var("NEMORA_SYNC_GITHUB", &address) };
    {
        let mut stand = stand::open_synced(&one, &over, cx);
        stand.with_app(|app| app.write(|db| playlists::create(db, "Road")).unwrap());
        join(&mut stand);
        assert_eq!(std::fs::read_dir(one.profile().join("backups")).unwrap().count(), 1);
        // Made after the sync: it goes out as the window closes.
        stand.with_app(|app| app.write(|db| playlists::create(db, "Sea")).unwrap());
        stand.stop();
    }
    {
        let mut stand = stand::open_synced(&other, &over, cx);
        assert_eq!(names(&mut stand), Vec::<String>::new());
        join(&mut stand);
        assert_eq!(names(&mut stand), ["Road", "Sea"]);
        deleted_everywhere_and_back(&mut stand);
        stand.stop();
    }
    {
        // The next start goes on by itself: nothing is asked again.
        let mut stand = stand::open_synced(&other, &over, cx);
        assert_eq!(stage(&mut stand), Some(Stage::On));
        stand.open(Page::Settings { section: Some("cloud".into()) });
        stand.wait_for("cloud-leave");
        stand.click("cloud-leave");
        stand.wait_until("it is off", |stand| stage(stand) == Some(Stage::Off));
        assert_eq!(names(&mut stand), ["Road", "Sea"]);
        stand.stop();
    }
    over.store(true, Ordering::Relaxed);
}
