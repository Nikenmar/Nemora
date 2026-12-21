# Changelog

What changed in each Nemora release. The newest is first. Nemora shows the short version of these notes in Settings › About › What's new.

## 3.1.0 · 2026-12-21

- Nemora is now a native Windows app: the same look and the same features, drawn by the graphics card instead of a web page
- Home with its covers is on screen half a second after you start Nemora, and one process of about 145 MB replaces seven that took 440 MB or more
- Your library, playlists, statistics, queue and settings stay where they are, and Nemora opens them as you left them
- Recently added on Home is one row of large covers, like the shelves around it
- Drop a folder on the window to add it to your library, or drag a song onto a pinned playlist
- Your Discord status shows the cover of the song you play, and Sped Up or Slowed beside its title
- Every artist in your library gets a picture, from Spotify first and from Deezer when Spotify has none
- An artist's page shows what Spotify tells of them: monthly listeners, header, description, links and similar artists, offline too
- The equalizer and headphone correction keep the song's level, where they used to turn the whole song down
- Tags can be edited in WAV, Ogg, Opus, M4A and AAC files too, not only MP3 and FLAC
- Plays earn duels, and lyrics saved to a file keep their exact times

An update on top of any 3.0 release. It installs as an update like any release, and 3.0.6 was the last release of the web build.

### The native app

Until now Nemora's window was a web page shown by Microsoft's WebView2. It is now drawn directly with GPUI, a Rust library for fast interfaces, and every page was compared with the old one side by side. The music engine and the library were already native.

| | 3.1.0 | 3.0.6 |
|---|---|---|
| First frame of the window | 0.25-0.28 s | 0.78-0.98 s |
| Home with its covers | 0.5 s | 1.05-1.46 s |
| Memory with Home open | 142-148 MB | 440-493 MB |
| Processes | 1 | 7 |

Both releases were measured four times on the same PC and the same copy of a library. Memory is the private memory of all of Nemora's processes together.

- **Adding music is faster.** A library of 1,799 songs is listed in 2.7 seconds, where 3.0.6 needs 4.7.
- **Less work for the processor.** At rest Nemora takes 0.14 % of one processor core, where 3.0.6 takes 0.76 %. With a song playing it takes 1.1 % instead of 2.1 %, and 0.7 % instead of 2.2 % from the tray. Every figure is in the [benchmark](https://github.com/Nikenmar/Nemora/blob/v3.1.0-stable/docs/benchmark-native.md).
- **What comes over.** The library, playlists, favourites, tierlists, statistics, play queue, sort orders, settings and equalizer, from any 3.0 release. The playback sound, the headphone correction, the point where a song resumes and a saved Song Guessr game come over too. Nothing has to be scanned again.
- **Going back.** 3.0.6 can be installed over 3.1.0 and starts from what 3.1.0 saved. Earlier releases open the library with the queue and settings they had before.
- **WebView2** is no longer needed, and the installer no longer fetches it.

### New

- **Recently added** on Home is a line of large cards under their covers, as many as fit the window, instead of three columns of short rows.
- **Folders from Explorer.** A folder dropped on the window is offered to add to the library.
- **Pinned playlists** in the sidebar take songs dragged onto them.
- **Equalizer and headphone correction** no longer turn the song down. The equalizer lowered everything by your largest boost, and a headphone profile by its own preamp, 6.3 dB for a Sennheiser HD 600. Now a boost is heard in full, and only peaks past full scale are cut off, as they already were with a changed speed or reverb. With large boosts on a loud song at full volume those cuts can be heard; a lower volume in Nemora makes room for them.
- **Tag editing** also covers WAV, Ogg, Opus, M4A and AAC files. 3.0 edited only MP3 and FLAC. A save that fails says so.
- **Ctrl+A** selects every song of the list without a click on the list first.
- **The middle mouse button** scrolls as in a browser: press it anywhere in the window and move the mouse away from where you pressed, and the page scrolls that way, the faster the farther. The mouse becomes the browser's scrolling cursor and points where the page goes. Let go at once, and it scrolls on until the next click or key.
- **The accent from the cover** changes with the cover light, over 600 ms, instead of at once. So does a newly chosen accent.
- **Discord status** shows the cover of the song, and its title says the sound you hear, as the player bar does: "Song - Sped Up", or the name of a version. Discord shows only pictures from the internet, so while Discord is running Nemora sends the song's title and artist to Deezer, and to iTunes if Deezer does not have the song. The cover is of the same recording, or of the original song for a slowed or nightcore upload. A song that neither has keeps Nemora's logo, and the empty square in the corner is gone. The privacy list in Settings says this under what goes over the internet.
- **Artist pictures** are looked for by themselves for every artist in your library, one every two seconds in the background, those with the most songs first. 3.0 looked only when an artist's page was opened, so the lists showed a song's cover for everyone else. The pictures come from Spotify, where artists keep their profiles, through Nemora's own server, and from Deezer when Spotify does not have the artist. An artist is taken only when one of their songs in your library is among their songs there, or, with no such song, when nobody else has their name or when their songs are those of the artist Deezer found; this tells apart the four artists Spotify has called hiræth. Pictures that 3.0 took from Deezer give way to Spotify's. The privacy list in Settings has a line of its own for this.
- **Artist pages from Spotify.** An artist's page shows their monthly listeners, the wide picture from the top of their Spotify page, what is written of them, their links to Instagram, X and other sites, and similar artists: those in your library as cards, the others as links to Spotify. Spotify shows all this only in a browser. So when you open an artist, Nemora reads their page in Microsoft Edge, without a window and without an account, and closes Edge again, which takes about two seconds. What it read stays in your Nemora profile, so the next time it is there at once, without the internet too. It is read again when it is older than a week. The checkbox "Show what Spotify tells of an artist on their page" in Settings › Preferences turns this off.

### Fixed

- **Duels from listening.** Plays were meant to earn duels, but 3.0 never counted them. They are counted now, and the Duel button's tooltip says how many wait.
- **Lyrics saved to a file.** Fractions of a second were written in the wrong place, so a line at 36.8 seconds was saved as 36.08. Lyrics without times also stay without times when they are translated, and lines that end with a bracket are no longer lost.
- **Japanese in Latin letters.** 29 sounds from loanwords, such as ヴァ and ティ, are read correctly, and an emoji no longer swallows the letters after it.
- **Shuffle and the queue.** Turning shuffle off keeps the songs you added while it was on. Blocked songs no longer enter the queue from a card.
- **Blocking a folder.** The dialog is translated, and its checkbox that did nothing is gone. A subfolder taken off the blacklist no longer turns into a music folder of its own.
- **Discord's time bar** runs at the speed you hear. A sped-up song showed more time left than it had, and a change of speed while it played was not passed on.
- **Search** shows the right icons on the Albums and Artists filters.
- **Page headers** no longer show a bright rim at their lower corners, where the blurred cover came through.
- **Stats in a narrow window** keeps its buttons and the period in view.

### Known issues

- **Album details and similar songs** stay empty, as in 3.0.6: Last.fm no longer answers Nemora's requests.
- **Artist pages from Spotify** need Microsoft Edge, which comes with Windows, or Google Chrome. An artist that Nemora does not find on Spotify has none. If Spotify changes how its page is built, what was read before stays, and new pages wait for an update of Nemora.

## 3.0.6 · 2026-12-14

- The playback sound, the headphone correction and the point where a song resumes are kept in your Nemora profile with the rest of your settings, so they come back if the app's own storage is cleared
- Ready for the native Nemora: when you come back from it, this version starts from what it saved

An update on top of 3.0.5. It installs as an update like any release.

### Settings

- **Sound, headphone correction and resume point.** These three lived only in the app window's own storage. When that storage was cleared, they went back to their defaults, while your sort orders, queue and player came back from the profile. They are now kept in the profile too, and come back with the rest.

### The native Nemora

- **Coming back from the native version.** Nemora now records which version saved your state last. If the native version, now in development, saved it after this one, Nemora starts once from that state: sort orders, the queue, the player, the sound, the headphone correction and the resume point. Otherwise nothing changes: this version's own state comes first, as before.

### Under the hood

- **Colours and translations** are also worked out by Nemora's new Rust code, beside the current code, and any difference is noted in a log kept on your computer. What you see still comes from the current code.

## 3.0.5 · 2026-12-13

- Nemora opens straight onto a finished page, without the white flash and the half-drawn frames before it
- Songs, search and the library counters in Settings open many times faster in a large library
- A song you pick starts at once, even while a long search is running
- Home gives the playing song more room on its disc, puts the mix of the day beside it and fits recent additions in three rows
- A music folder that cannot be read for a while, such as a drive that is not connected, no longer takes its songs out of the library
- Adding songs to playlists reports what was really added, and a playlist that could not be updated stays selected to try again

An update on top of 3.0.2. It installs as an update like any release.

### Start

- **No flash on start.** The window used to appear before the page was drawn: a white frame for about a fifth of a second, then the frame without the page, then the page header without its rows. The window now stays off the screen until the start page has its songs and the covers in view, and appears in one piece. On a library of 1,795 songs the finished page shows at the same moment as before. The wait never runs past 1.5 seconds; if the page is not finished by then, the window shows it as it is.
- **The start page opens directly.** With a start page other than Home in Settings, Nemora loaded Home first and then moved to the chosen page. It now opens on that page and does not load Home.

### Faster in a large library

Measured on a library of 1,795 songs, as the median of repeated runs.

- **Songs** loads its rows 50 at a time as you scroll, not the whole library at once. The first rows arrive in 2.8 ms instead of 65-91 ms, with 35 times less data. Selecting all songs and playing them still covers the whole library.
- **Search** fetches only the results it shows, with the true total for each group. A one-letter search takes 7 ms instead of 110-146 ms. Playing a song from the results still queues every matching song.
- **Playing during heavy work.** Library reads no longer hold up playback: starting a song while a full search runs takes 1.7 ms instead of 110-146 ms.
- **Artist, album and Rediscover pages** read only the songs they show: an artist opens in 2.4 ms instead of 11.5-14.8 ms, an album in 1.7 ms instead of 9.2-12.9 ms.
- **Home** makes 8 requests when it opens instead of 16-17, and after a rescan each of its parts refreshes once.
- **Library counters** in Settings › About take one request of 68 bytes instead of five that carried about 4 MB.
- **The queue** saves only the new position when the song changes, not the whole queue again: 31 µs instead of 3.1 ms on 1,795 songs.
- **Reverb** no longer requests memory while the sound plays.

### Home

- **The playing song** has more room, with its cover on a disc. The cover opens full screen, and lyrics are one click away.
- **Mix of the day** sits beside it, with its covers fanned out and sharper.
- **Recently added** fits in three rows of compact song cards as the window resizes.
- **Rediscover** on Home shows the same songs in the same order as the Rediscover playlist and follows its updates.
- **An empty library** shows a centred welcome that asks you to choose a music folder.

### Fixed

- **The last song you pick plays.** When the answer for an earlier pick came late, the player could switch back to that song after starting the newer one. Each pick now cancels the ones before it, their late errors included.
- **Search shows the query in the box.** A late answer for an earlier query could replace the results of the current one, and a query erased within the typing pause could still be saved to recent searches. Only the current query's results show, and only a query you keep for 2 seconds is saved.
- **Adding to playlists reports the real result.** Adding songs reported success even when a playlist was gone or the write failed. Each playlist's result now counts: if some fail, Nemora says how many were updated and keeps the failed ones selected so you can try again.
- **Lists follow changes.** After History was cleared, the open History playlist kept its songs, and a rescan or a tag edit left some pages unrefreshed or refreshed them twice. Each change now refreshes the pages it touches, once.
- **An unreadable folder keeps its songs.** When a music folder could not be read (a drive that is not connected, a folder without access), its songs disappeared from the library until it came back. Nemora now keeps them and shows "Some music folders could not be read". Songs deleted from a folder that was read still leave the library.
- **Play counts** in a song's statistics stay on one line, for example 1.71 K.
- **Artist page.** The menu of the artist's songs has a label and sits beside sorting in the section header.

## 3.0.2 · 2026-11-22

- Keyboard shortcuts work on any keyboard layout: Ctrl+A, Ctrl+H, Ctrl+S and the rest on a Russian one too
- In a text field, Ctrl+arrows move and select by word and Ctrl+Y redoes, instead of skipping songs, changing the volume or the theme
- Ctrl+K puts the cursor in the search field, as the hint in it says
- Up next and by under the playing song take the colour of its cover whatever the accent, in the OBS widget too
- Reever, a voice launcher, has an access level of its own in Settings › AI agents, so holding AI agents back does not silence your voice commands

A small update on top of 3.0.1. It installs as an update like any release.

## 3.0.1 · 2026-11-19

- Accent from the cover: a new switch in Settings › Appearance gives buttons, the selection and progress the colour of the playing song's cover
- The window no longer scrolls away past the player and leaves an empty band under it
- AI agents read a song's lyrics from its file too (an .lrc beside it or its tags), not only the lyrics Nemora already showed

A small update on top of 3.0. It installs as an update like any release.

## 3.0.0 hotfix1 · 2026-11-13

- Choose folders in Add music folders opens the folder picker again, so a new install can add its music ([#1](https://github.com/Nikenmar/Nemora/issues/1))
- Songs from a folder you add show on an open song list right away

A fix on top of 3.0.0, nothing else changes. It installs as an update like any release.

## 3.0.0 · 2026-11-13

- A new look with dark and light themes, eight accent colours and motion throughout
- Smart Shuffle tells you why each song comes next, learns how you listen and can be steered
- Slowed & reverb, versions you keep, and headphone correction
- The taste map, For you mixes and Insights in Stats
- Lyrics for the whole library, search by a lyric line, Japanese titles found from their readings
- AI agents over MCP, Import from Spotify and 13 languages

3.0 is the largest update since Nemora got its own engine. Everything below is new or changed since 2.0.1.

### Look and feel

- **A new design.** The library sits in a calm rounded panel inside a darker frame, in a dark theme and a light one. The font is Geologica and the icons are outline icons.
- **Accent colours.** Blue stays the default, with violet, pink, red, orange, green, teal and graphite to pick in Settings › Appearance.
- **Frame shades.** In the dark theme the frame (title bar, sidebar and player) can be black, charcoal, graphite, grey or light grey.
- **Cover light.** The colours of the playing song's cover tint the window around it.
- **Top bar and sidebar.** Search lives in the top bar (Ctrl+K). The sidebar is grouped, with pinned playlists and the games.
- **Player bar.** Three controls on each side of play, the heart beside the song's title, and a cover, title and heart that hand over smoothly when the song changes. The playing song's row shows bouncing equalizer bars.
- **Motion.** Pages slide in the direction you go, covers fly from the tile you clicked into the page header and from the player into full screen, hearts pop, Add to queue flies to the queue button, page titles shrink as you scroll. Reduce motion keeps all of it still.
- **Visuals** in Settings › Appearance: a cover light that breathes with the music, a live equalizer in the playing row, an ambient full screen after a minute without input, and bars under the full-screen cover. All of them are off until you turn them on.
- **Settings** in two columns with a panel for each section, and theme previews drawn from the real colours.
- **Full screen.** The cover and lyrics are centred together, and the lyrics button (Ctrl+L) takes you back to the page you came from.
- **A new logo.** Nemora has its own mark: an N of three layers in the brand blue, in the title bar, the taskbar, the installer and file icons.

### Smart Shuffle

- **It explains itself.** Each coming song in the queue and in Up next shows a short reason. Click it, or pick Why this song? in a song's menu, to see every part of the choice as a bar.
- **Steer it for the session.** Less of this artist, More like this and Not now in any song's menu. Each one shows as a chip you can remove.
- **It learns how you listen.** Picking a song yourself, replaying it, rewinding to a moment and going back to the start count for it. Skipping after scrubbing and early skips count against it. A skip inside an album or a playlist counts half, and old evidence fades over about two months.
- **Browsing is not skipping.** Flicking through songs to find one teaches it nothing. Skips are weighed by what kind they are and what you were doing.
- **Skip-aware.** A song you skip early twice comes up less often for a while.
- **Fairer rotation.** A song heard yesterday waits longer than one heard last week. Every song in a tier gets its turn, not the same few. Songs by the same artist are spread out in the queue.
- **Forgotten favourites.** Songs you love but have not heard for two months, or did not recognise in Song Guessr, come up more.
- **Favourite moments.** Optional marks on the seek bar where you keep coming back to in a song, and an option to start songs there.
- **Modes and options.** Classic, Comfort, Discovery, Rediscover and Flow modes, Lean to a tierlist, night shuffle (what you play at this time of day), energy flow (no jarring jumps in loudness or brightness), follow the taste map and artist fatigue. The settings are grouped, with Classic and Recommended presets.
- **Duels that teach it.** Some duels pick the songs Smart Shuffle is least sure about, so each answer helps it most. Duels weigh more as a song plays more of them.
- **Tierlists nudge it.** Songs can be kept out of Smart Shuffle while they stay in the tierlist, playlists and queue.
- **Fixed:** Smart Shuffle over the whole library had fallen back to plain random. It leans on your tiers and artists again.

### Taste map

- A new page under Stats lays your library out as islands of songs you listen to together, with names, sizes from how much you play them and the links between them.
- Zoom and pan, colour the map by cover, island, tier, last heard, energy or what Smart Shuffle wants now, open an island's panel, follow the live trail of what is playing.
- Select an area and play it with Smart Shuffle, start a radio from an island, or take a journey from one place on the map to another.

### Sound

- **Slowed & reverb.** A panel over the player bar slows a song down or speeds it up, with the pitch going with the speed or kept, and adds reverb on top. It has presets, and a peak lamp.
- **Versions.** Keep a sound as a song of its own row (for example "Little Dark Age - Slowed + Reverb"), shown in lists, playlists, search and the player. Make version is in the song's menu and in the player bar's menu.
- **Switch version.** Give a song a version's sound in place, without a second row, and go back to the original at any time. The choice is kept in the song's file as a Nemora tag, written through a verified copy and never in place, so it travels with the file.
- **Save as WAV.** Save a version, or the panel's current sound, as a WAV file with the song's tags and cover.
- **Headphone correction.** Pick your headphones from the AutoEQ list or import a profile. It runs on top of the equalizer, and its curve is drawn.
- **A clipper at full scale.** When the sound is processed (a speed, reverb, the equalizer, a fade), a sample past 0 dBFS is held at it and the peak lamp lights yellow. Nothing below full scale changes, and untouched playback stays bit-perfect.

### For you and lyrics

- **Today** on Home: the Mix of the day and Continue, with For you right under them.
- **For you lists:** Rediscover, On repeat, Caught you, This hour, Energetic, Calm and Never heard. Each one opens as a list and saves as a playlist in a click.
- **Lyrics for the whole library**, fetched in the background if you turn it on. Your files come first, then LRCLIB. A song with no lyrics found is tried again after 30 days, and lyrics you wrote yourself are never replaced.
- **Search by a line of lyrics.** Search shows In lyrics results, and Play from this line starts the song there.
- **The moment card.** Share a lyrics line as a picture, to the clipboard or a file.

### Search

- Japanese titles are found from their readings, typed in Latin letters, even with a typo (yoru ni kakeru finds 夜に駆ける).
- A reading typed with the words together or apart finds the same song (risagainai or risa ga inai), and so do loan words written the way they sound.
- Did you mean offers a spelling when nothing matches well.

### Stats

- **Insights** on top: this week against the last, songs on the rise, songs out of rotation, islands of this month and the hours you listen.
- The taste map has its own place in the sidebar under Stats.

### Tierlists, duels and Song Guessr

- Song Guessr and Duels are redesigned, in a shared game window.
- **Duels by keyboard:** Left and Right pick, Down skips, Space previews the other song, Enter and Esc. A duel can be played as a series of 10, and a song can move tier when a duel earns it.
- **Tier suggestions** on the Tierlists page: songs whose duels rate them like the tier above or below. Apply them one by one or dismiss them for good. Nothing moves on its own.
- The tierlist editor works by keyboard (arrows, 1 to 9, 0, Shift with arrows), and the image export opens a Save dialog.
- Song Guessr can quiz you on the songs Smart Shuffle knows least.

### Library and songs

- **The song page** shows year and publisher in the header, and publisher, composer, copyright, ISRC, BPM, disc, format, bit depth, sample rate, bitrate, channels and file size in the details.
- **Resume after a restart.** The song you were playing starts again where it stopped.
- **Import from Spotify.** Paste a public playlist's link (no account needed, up to its first 100 tracks). Its songs are matched against your library by title, artists and length, a slowed, sped-up, remix or live version never stands in for another, doubtful matches are shown to check, and missing ones are listed to copy. The playlist gets Spotify's cover.
- **OBS widget.** The now-playing text reads over any stream footage, and songs change smoothly.

### AI agents

- `nemora-mcp` is installed beside Nemora. It is a local MCP server that lets AI agents (Claude Code, Claude Desktop, Codex, Cursor, VS Code, Gemini CLI and others) read your library and statistics, play music, run the queue and keep your playlists, favourites, lyrics and versions.
- **You choose what they may do** in Settings › AI agents: Off, Read, Control or Full. Only Full allows tag edits and moving files to the Recycle Bin. One click sets it up in each agent.
- Every change an agent makes shows a notice with its name and goes into Nemora's agent log. Playlist and favourite changes can be undone.
- Agents talk to Nemora only on your computer, through a local pipe.

### Languages, privacy and updates

- **13 languages:** English, Russian, Ukrainian, German, Spanish, Portuguese, Italian, French, Japanese, Simplified Chinese, Korean, Arabic and Hindi. A new profile follows the system language (Same as system). A profile you already have keeps its language.
- **Privacy** in Settings › About lists every online request Nemora makes, when it makes it and what it sends.
- **Updates** come in Nemora's own card with the version, its date and what is new. Nothing is downloaded until you press Update now.
- About is rewritten, and the open-source licences list credits what Nemora takes from Nora.

### Fixed

- The seek bar starts at 0 on a new song instead of showing the last song's position.
- The heart fills when you like the playing song from the player bar, full screen, its row or its card.
- The main window no longer grows a little at every start.
- A dropdown or right-click menu closes when the page scrolls or the window resizes, as Windows menus do.
- Drag the file out starts on a real drag and works from the player bar too.
- A song copied into a music folder shows at once on an open Songs page.
- Edit song tags from the player bar opens the song's own file.
- Windows media controls keep working after a song without a title or cover.

### Removed

- **Musixmatch.** Its lyrics, its tag search and its settings are gone. Lyrics you already have stay, and new ones come from your files and LRCLIB.
- **Last.fm scrobbling and accounts.** Artist and album descriptions, similar artists and the tag search still use Last.fm, without an account.
- **Genius** in the tag search.
- **Turkish and Vietnamese.** A profile set to one of them follows the system language.
- Three lyrics settings that did nothing (saving lyrics to .lrc files and their folder). Found lyrics are kept in the library anyway.

### Upgrading from 2.0.1

- 2.0.1 offers the update itself. Your library, statistics, playlists, tierlists and settings carry over.
- Nemora updates the library database on the first start. Before that it saves a copy in `%APPDATA%\Nemora\backups`.
- Going back to 2.x or 1.x is not supported. Their files are left untouched.

## 2.0.1 · 2026-10-19

### Fixed

- Song lists no longer show track numbers in front of songs.
- Newest and Oldest sorting were swapped. Recently Added shows the newest songs again.

## 2.0.0 · 2026-10-19

- Nemora plays through its own audio engine, bit-perfect at full volume.
- Gapless playback between tracks.
- Playback speed keeps the pitch, and speed changes apply without a restart.
- Seeking lands on the exact moment.
- Library and statistics live in one database, imported from 1.x on the first start.
- Songs keep their statistics through tag edits, renames and moves.

### Fixed

- Importing a stats export from the same install no longer doubles ratings.
- An empty playlist no longer shows the songs of the previous page.
