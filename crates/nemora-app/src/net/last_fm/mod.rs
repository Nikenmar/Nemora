//! Last.fm read-only endpoints (`apps/desktop/src/platform/core/net/lastFm/**`).

pub mod album_info;
pub mod artist_info;
pub mod similar_tracks;

pub use album_info::{
    LastFmAlbumError, LastFmAlbumInfo, ParsedAlbumTrack, RemoteAlbum, RemoteTrack,
    build_request as build_album_info_request, get_album_info_from_last_fm,
    parse_response as parse_album_info_response, read_response as read_album_info_response,
};
pub use artist_info::{
    LastFmArtistBio, LastFmArtistInfoApi, LastFmArtistInfoData, LastFmArtistInfoError, LastFmArtistSimilar,
    LastFmArtistStats, LastFmArtistTags, LastFmSimilarArtistElement, build_request as build_artist_info_request,
    get_artist_info_from_last_fm, parse_response as parse_artist_info_response,
};
pub use similar_tracks::{
    LastFmSimilarError, ParsedSimilarTrack, SimilarTracksOutput, build_request as build_similar_tracks_request,
    get_similar_tracks, parse_response as parse_similar_tracks_response,
};
