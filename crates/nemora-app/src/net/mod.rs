//! Network subsystem ported from `apps/desktop/src/platform/core/net/**` and
//! `apps/desktop/src/platform/core/secrets/safeStorage.ts` (K2 stage L3).
//!
//! Every service module separates pure request construction, pure response parsing, and
//! transport execution through [`NetClient`], which enforces the [`PrivacyPolicy`] and
//! [`OnlineCheck`] gate before touching [`HttpTransport`].

pub mod artist_info;
pub mod artist_pictures;
pub mod build_env;
pub mod client;
pub mod hash_text;
pub mod is_online;
pub mod last_fm;
pub mod repository;
pub mod safe_storage;
pub mod similarity;
pub mod song_cover;
pub mod song_info_lastfm;
pub mod song_metadata;
pub mod spotify_artworks;
pub mod spotify_page;
pub mod translate_text;

pub use artist_info::{
    ArtistInfoError, ArtistInfoFromNet, DeezerArtistInfo, SimilarArtist, SimilarArtistInfo,
    build_deezer_artist_search_request, get_artist_info_from_net, parse_deezer_artist_search_response,
    select_artist_artworks, valid_deezer_artist_image,
};
pub use artist_pictures::{ArtistPictures, DEEZER, SPOTIFY, SpotifyRest, find_artist_pictures};
pub use build_env::{
    BuildEnv, CompileTimeBuildEnv, MAIN_VITE_DISCORD_CLIENT_ID, MAIN_VITE_ENCRYPTION_SECRET, MAIN_VITE_LAST_FM_API_KEY,
    MAIN_VITE_SENTRY_DSN, MapBuildEnv, compile_time_var,
};
pub use client::{
    HttpMethod, HttpRequest, HttpResponse, HttpTransport, NetClient, PrivacyEntry, PrivacyPolicy, TransportError,
    USER_AGENT, UreqTransport,
};
pub use hash_text::{DigestEncoding, HashAlgorithm, HashError, hash_text, md5_digest};
pub use is_online::{FixedOnlineCheck, OnlineCheck, OnlineWatch, SystemOnlineCheck, is_connected_to_internet};
pub use last_fm::{
    LastFmAlbumError, LastFmAlbumInfo, LastFmArtistBio, LastFmArtistInfoApi, LastFmArtistInfoData,
    LastFmArtistInfoError, LastFmArtistSimilar, LastFmArtistStats, LastFmArtistTags, LastFmSimilarArtistElement,
    LastFmSimilarError, ParsedAlbumTrack, ParsedSimilarTrack, RemoteAlbum, RemoteTrack, SimilarTracksOutput,
    build_album_info_request, build_artist_info_request, build_similar_tracks_request, get_album_info_from_last_fm,
    get_artist_info_from_last_fm, get_similar_tracks, parse_album_info_response, parse_artist_info_response,
    parse_similar_tracks_response, read_album_info_response,
};
pub use repository::{
    Artist, ArtworkPaths, AudioInfo, Blacklist, NamedAlbumRef, NamedArtistRef, NamedGenreRef, NetworkRepository,
    OnlineArtistArtworks, PaletteData, PaletteSwatch, SavableAlbum, SavableArtist, SavableSongData, TitledAlbumRef,
    TitledSongRef, audio_info_from_savable_song, is_song_blacklisted, normalize_win32_path,
};
pub use safe_storage::{
    ENCRYPTION_SECRET_VAR, SafeStorageError, compare, decrypt, encrypt, encrypt_with_iv, scrypt_key,
};
pub use similarity::{SIMILARITY_THRESHOLD, first_closest_match, normalize, normalized_similarity, similarity_score};
pub use song_cover::{SongNames, find_song_cover};
pub use song_info_lastfm::{
    LastFmImage, LastFmSongInfoError, LastFmStreamable, LastFmTag, LastFmTopTags, LastFmTrackAlbum, LastFmTrackArtist,
    LastFmTrackData, LastFmTrackInfoApi, LastFmWiki, build_request as build_song_info_request,
    fetch_song_info_from_last_fm, parse_response as parse_song_info_response,
};
pub use song_metadata::{
    MetadataCache, MetadataProvidersUnavailableError, SongMetadataError, SongMetadataResult, SongMetadataSource,
    build_deezer_search_request, build_deezer_track_request, build_itunes_search_request, build_lastfm_search_request,
    fetch_song_metadata_from_internet, fetch_song_metadata_from_internet_with_tz, parse_deezer_search_response,
    parse_deezer_track_response, parse_deezer_track_response_with_tz, parse_itunes_search_response,
    parse_itunes_search_response_with_tz, parse_js_date_year, parse_lastfm_search_response,
    search_song_metadata_results_in_internet, search_song_metadata_results_in_internet_with_tz,
};
pub use spotify_artworks::{
    SpotifyArtworks, SpotifyArtworksError, build_request as build_spotify_artworks_request,
    fetch_song_artworks_from_spotify, parse_response as parse_spotify_artworks_response,
};
pub use spotify_page::{SpotifyArtist, SpotifyArtistPage};
pub use translate_text::{
    RawTranslateResponse, TranslateOutput, TranslatedSentence, TranslationError,
    build_request as build_translate_request, parse_response as parse_translate_response, translate_text,
};

/// Serde deserializer for `Option<Option<T>>` fields where `None` means absent, `Some(None)` means
/// JSON `null`, and `Some(Some(v))` means a value.
pub(crate) fn deserialize_nullable<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: serde::Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    serde::Deserialize::deserialize(deserializer).map(Some)
}
