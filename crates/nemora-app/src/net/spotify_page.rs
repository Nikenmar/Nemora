//! What an artist's page on Spotify tells of them: the text of their page, their links elsewhere,
//! their monthly listeners, the wide picture at the top of the page and the artists their fans also
//! like. New in 3.1.0, in place of Last.fm's, whose key needs a paid account since 2026-12-01.
//!
//! Only a browser has it. open.spotify.com serves an empty shell, and the player's own code fills it
//! from Spotify's internal API (2026-12-20). The scripts here run in such a page in English, once it
//! has loaded, and find their way by the attributes Spotify tests its page by, not by class names,
//! which are hashes that change with Spotify's builds.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The device setting an artist's page is kept under, followed by their name. The view's user data
/// leaves these out: they are long, and only the artist's page reads them.
pub const KEPT_UNDER: &str = "artistPage.";
/// How long what was read is shown before the page is read again.
pub const FRESH_FOR_MS: i64 = 7 * 24 * 60 * 60 * 1000;
/// The longest text kept. Spotify's longest ran to some 14,000 letters (2026-12-20).
const LONGEST_TEXT: usize = 20_000;
const MOST_SIMILAR: usize = 20;
const MOST_LINKS: usize = 12;
/// What Spotify's address of a header picture has after `/image/`: its avatars have `ab676161` and
/// the picture of the About card `ab676167` (2026-12-20).
const HEADER: &str = "/image/ab676186";

/// What was read of an artist's page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotifyArtistPage {
    /// The artist's id on Spotify.
    pub id: String,
    /// When it was read, in milliseconds.
    pub read_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listeners: Option<u64>,
    /// What is written of them, its paragraphs apart by an empty line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<String>,
    /// The artist wrote it; else Spotify's editors did, mostly Rovi's, who sign at its end.
    #[serde(default)]
    pub is_their_own: bool,
    /// Their pages elsewhere: Instagram, X, Facebook, TikTok and the like.
    #[serde(default)]
    pub links: Vec<String>,
    /// The wide picture at the top of their page, when they have one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header: Option<String>,
    /// "Fans also like", in Spotify's order.
    #[serde(default)]
    pub similar: Vec<SpotifyArtist>,
}

/// An artist with a page on Spotify.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpotifyArtist {
    pub id: String,
    pub name: String,
}

impl SpotifyArtist {
    /// Their page on Spotify.
    pub fn url(&self) -> String {
        page_url(&self.id)
    }
}

/// Whether it is the id of something on Spotify: 22 letters and digits. Only such an id goes into a
/// script.
pub fn is_spotify_id(id: &str) -> bool {
    id.len() == 22 && id.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

/// The artist's page on Spotify.
pub fn page_url(id: &str) -> String {
    format!("https://open.spotify.com/artist/{id}")
}

/// The page of the artist, found by the id it is of: their name, as the title has it.
const PAGE: &str = r#"
  const page = document.querySelector('section[data-testid="artist-page"][data-test-uri="spotify:artist:ID"]');
  const words = (element) => (element?.textContent ?? '').trim();
  const name = words(page?.querySelector('[data-testid="entityTitle"]'));
  // The About card is a button named as the artist, over a picture of theirs. Without such a picture it
  // has their avatar beside the words.
  const card = page && [...page.querySelectorAll('button[aria-label]')]
    .find((button) => button.getAttribute('aria-label') === name
      && (button.style.backgroundImage || button.querySelector('[data-encore-id="text"]')));
"#;

/// A script that reads the page as JSON, or gives null while it has not loaded. `hasCard` says whether
/// the About card is there yet; the shelf of similar artists and the header come a little after it.
/// The text is the card's letters as they are: it clips them to a few lines, so its `innerText` runs
/// the paragraphs together.
pub fn read_script(id: &str) -> Option<String> {
    const READ: &str = r#"
  if (!page) return null;
  const related = page.querySelector('a[data-testid="see-all-link"][href="/artist/ID/related"]');
  let shelf = related;
  while (shelf && shelf !== page && !shelf.querySelector('[data-testid="grid-container"]')) shelf = shelf.parentElement;
  const prefix = 'card-title-spotify:artist:';
  const cards = shelf && shelf !== page ? [...shelf.querySelectorAll('[aria-labelledby^="' + prefix + '"]')] : [];
  const similar = cards.map((card) => {
    const label = card.getAttribute('aria-labelledby');
    return { id: label.slice(prefix.length).split('-')[0], name: words(document.getElementById(label)) };
  });
  // The header is drawn before the page scrolls, outside the page's section.
  const picture = document.querySelector('[data-testid="background-image"]')?.style.backgroundImage ?? '';
  return JSON.stringify({
    listeners: words(page.querySelector('[data-testid="entity-header"] [data-encore-id="visuallyHidden"]')),
    header: (picture.match(/url\("?([^")]+)/) ?? [])[1] ?? null,
    about: card?.querySelector('[dir="auto"]')?.textContent ?? null,
    hasCard: !!card,
    similar,
  });
"#;
    script(id, READ)
}

/// A script that opens the About card as its dialog, and says whether there was a card to open.
pub fn open_about_script(id: &str) -> Option<String> {
    script(id, "\n  if (!card) return false;\n  card.click();\n  return true;\n")
}

/// A script that reads the About dialog as JSON, or gives null while it is not open: the links in it
/// and whether the artist signed the text.
pub fn about_script(id: &str) -> Option<String> {
    const ABOUT: &str = r#"
  const dialog = page?.querySelector('dialog[open]');
  if (!dialog) return null;
  return JSON.stringify({
    links: [...dialog.querySelectorAll('a[href]')].map((link) => link.href),
    isTheirOwn: dialog.innerText.includes('Posted By ' + name),
  });
"#;
    script(id, ABOUT)
}

fn script(id: &str, body: &str) -> Option<String> {
    is_spotify_id(id).then(|| format!("(() => {{{PAGE}{body}}})()").replace("ID", id))
}

impl SpotifyArtistPage {
    /// What [`read_script`] and [`about_script`] gave for the artist `id` at `now`.
    pub fn read(id: &str, page: &Value, about: Option<&Value>, now: i64) -> Self {
        let digits: String =
            page["listeners"].as_str().unwrap_or_default().chars().filter(char::is_ascii_digit).collect();
        let header = page["header"].as_str().filter(|url| url.starts_with("https://") && url.contains(HEADER));
        let mut similar: Vec<SpotifyArtist> = Vec::new();
        for one in page["similar"].as_array().into_iter().flatten() {
            let (Some(other), Some(name)) = (one["id"].as_str(), one["name"].as_str().map(str::trim)) else { continue };
            if is_spotify_id(other) && other != id && !name.is_empty() && similar.iter().all(|known| known.id != other)
            {
                similar.push(SpotifyArtist { id: other.to_owned(), name: name.to_owned() });
            }
        }
        similar.truncate(MOST_SIMILAR);
        let mut links: Vec<String> = Vec::new();
        for link in about.map(|about| &about["links"]).and_then(Value::as_array).into_iter().flatten() {
            if let Some(link) = link.as_str().filter(|link| is_elsewhere(link))
                && !links.iter().any(|known| known == link)
            {
                links.push(link.to_owned());
            }
        }
        links.truncate(MOST_LINKS);
        Self {
            id: id.to_owned(),
            read_at: now,
            listeners: digits.parse().ok(),
            about: page["about"].as_str().and_then(paragraphs),
            is_their_own: about.is_some_and(|about| about["isTheirOwn"].as_bool() == Some(true)),
            links,
            header: header.map(str::to_owned),
            similar,
        }
    }

    /// Whether it was read recently enough to be shown as it is.
    pub fn is_fresh(&self, now: i64) -> bool {
        (0..FRESH_FOR_MS).contains(&(now - self.read_at))
    }
}

/// A page outside Spotify's own.
fn is_elsewhere(link: &str) -> bool {
    let Some(rest) = link.strip_prefix("https://").or_else(|| link.strip_prefix("http://")) else { return false };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default().to_ascii_lowercase();
    let is_spotify = ["spotify.com", "spotify.link", "scdn.co", "spotifycdn.com"]
        .iter()
        .any(|own| host == *own || host.ends_with(&format!(".{own}")));
    !host.is_empty() && !is_spotify
}

/// The text with its lines trimmed and no more than one empty line between paragraphs.
fn paragraphs(text: &str) -> Option<String> {
    let mut kept = String::new();
    let mut is_after_blank = false;
    for line in text.lines().map(str::trim) {
        if line.is_empty() {
            is_after_blank = !kept.is_empty();
            continue;
        }
        if !kept.is_empty() {
            kept.push_str(if is_after_blank { "\n\n" } else { "\n" });
        }
        kept.push_str(line);
        is_after_blank = false;
        if kept.len() > LONGEST_TEXT {
            let end = (0..=LONGEST_TEXT).rev().find(|at| kept.is_char_boundary(*at)).unwrap_or_default();
            kept.truncate(end);
            kept.push('…');
            break;
        }
    }
    (!kept.is_empty()).then_some(kept)
}

/// The name of the site a link leads to, as its owner writes it.
pub fn site_name(link: &str) -> String {
    let rest = link.split_once("://").map_or(link, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default().to_ascii_lowercase();
    let host = host.strip_prefix("www.").or_else(|| host.strip_prefix("m.")).unwrap_or(&host).to_owned();
    const KNOWN: [(&str, &str); 14] = [
        ("instagram.com", "Instagram"),
        ("twitter.com", "X"),
        ("x.com", "X"),
        ("facebook.com", "Facebook"),
        ("tiktok.com", "TikTok"),
        ("youtube.com", "YouTube"),
        ("youtu.be", "YouTube"),
        ("soundcloud.com", "SoundCloud"),
        ("wikipedia.org", "Wikipedia"),
        ("bandcamp.com", "Bandcamp"),
        ("twitch.tv", "Twitch"),
        ("discord.gg", "Discord"),
        ("discord.com", "Discord"),
        ("vk.com", "VK"),
    ];
    KNOWN
        .iter()
        .find(|(site, _)| host == *site || host.ends_with(&format!(".{site}")))
        .map_or(host, |(_, name)| (*name).to_owned())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const ID: &str = "0aBcDeFgHiJkLmNoPqRsTu";

    #[test]
    fn only_an_id_goes_into_a_script() {
        assert!(is_spotify_id(ID));
        assert!(!is_spotify_id("0aBcDeFgHiJkLmNoPqRsT'"));
        assert!(!is_spotify_id("short"));
        assert_eq!(read_script("x\"); alert(1); //"), None);
        let script = read_script(ID).unwrap();
        assert!(script.contains(r#"[data-test-uri="spotify:artist:0aBcDeFgHiJkLmNoPqRsTu"]"#));
        assert!(script.contains(r#"[href="/artist/0aBcDeFgHiJkLmNoPqRsTu/related"]"#));
        assert!(!script.contains("ID"), "{script}");
        assert!(open_about_script(ID).unwrap().starts_with("(() => {"));
        assert!(about_script(ID).unwrap().ends_with("})()"));
    }

    #[test]
    fn a_page_is_read_and_cleaned() {
        let page = json!({
            "listeners": "1,234,567 monthly listeners",
            "header": "https://image-cdn-fa.spotifycdn.com/image/ab67618600009d80aaaa",
            "about": "  First line\n\n\n\nSecond paragraph \nits next line\n\n",
            "hasCard": true,
            "similar": [
                { "id": "1aBcDeFgHiJkLmNoPqRsTu", "name": " Other Band " },
                { "id": "1aBcDeFgHiJkLmNoPqRsTu", "name": "Other Band" },
                { "id": ID, "name": "Themselves" },
                { "id": "not an id", "name": "Nobody" },
                { "id": "2aBcDeFgHiJkLmNoPqRsTu", "name": "" },
            ],
        });
        let about = json!({
            "links": [
                "https://instagram.com/someone/",
                "https://open.spotify.com/artist/1aBcDeFgHiJkLmNoPqRsTu",
                "https://instagram.com/someone/",
                "javascript:void(0)",
                "http://www.tiktok.com/@someone",
            ],
            "isTheirOwn": true,
        });
        let read = SpotifyArtistPage::read(ID, &page, Some(&about), 1000);
        assert_eq!(
            read,
            SpotifyArtistPage {
                id: ID.into(),
                read_at: 1000,
                listeners: Some(1_234_567),
                about: Some("First line\n\nSecond paragraph\nits next line".into()),
                is_their_own: true,
                links: vec!["https://instagram.com/someone/".into(), "http://www.tiktok.com/@someone".into()],
                header: Some("https://image-cdn-fa.spotifycdn.com/image/ab67618600009d80aaaa".into()),
                similar: vec![SpotifyArtist { id: "1aBcDeFgHiJkLmNoPqRsTu".into(), name: "Other Band".into() }],
            }
        );
        // Kept and read back as it was.
        let kept = serde_json::to_value(&read).unwrap();
        assert_eq!(kept["readAt"], 1000);
        assert_eq!(serde_json::from_value::<SpotifyArtistPage>(kept).unwrap(), read);
    }

    #[test]
    fn what_a_page_lacks_is_left_out() {
        // An avatar in the place of the header, no text, no dialog.
        let page = json!({ "listeners": "", "header": "https://i.scdn.co/image/ab6761610000e5eb", "about": " \n " });
        let read = SpotifyArtistPage::read(ID, &page, None, 5);
        assert_eq!((read.listeners, read.about, read.header), (None, None, None));
        assert!(!read.is_their_own && read.links.is_empty() && read.similar.is_empty());
        // The longest text is cut at a letter.
        let long = "ё".repeat(LONGEST_TEXT);
        let cut = SpotifyArtistPage::read(ID, &json!({ "about": long }), None, 5).about.unwrap();
        assert!(cut.ends_with('…') && cut.len() <= LONGEST_TEXT + '…'.len_utf8(), "{}", cut.len());
    }

    #[test]
    fn a_page_is_read_again_a_week_later() {
        let read = SpotifyArtistPage::read(ID, &json!({}), None, 1_000);
        assert!(read.is_fresh(1_000) && read.is_fresh(1_000 + FRESH_FOR_MS - 1));
        assert!(!read.is_fresh(1_000 + FRESH_FOR_MS));
        // A clock set back does not keep it forever.
        assert!(!read.is_fresh(999));
    }

    #[test]
    fn a_link_is_named_by_its_site() {
        assert_eq!(site_name("https://instagram.com/someone/"), "Instagram");
        assert_eq!(site_name("https://www.twitter.com/someone"), "X");
        assert_eq!(site_name("https://m.youtube.com/@someone"), "YouTube");
        assert_eq!(site_name("https://en.wikipedia.org/wiki/Someone"), "Wikipedia");
        assert_eq!(site_name("https://someone.bandcamp.com"), "Bandcamp");
        assert_eq!(site_name("https://www.someone-music.example/tour"), "someone-music.example");
    }
}
