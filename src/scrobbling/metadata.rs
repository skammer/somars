//! SomaFM metadata resolution.
//!
//! ICY exposes a display string (`Artist - Title`). The public SomaFM song
//! feed exposes separate artist/title/album fields, avoiding ambiguous splits.

use super::Track;
use serde::Deserialize;
use std::time::{Duration, Instant};
use tracing::warn;
use url::Url;

const CACHE_TIME: Duration = Duration::from_secs(30);
const LOOKUP_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Deserialize)]
struct SongResponse {
    songs: Vec<Song>,
}

#[derive(Debug, Deserialize)]
struct Song {
    title: String,
    artist: String,
    album: String,
    date: String,
}

struct CachedTrack {
    station_id: String,
    raw_title: String,
    resolved_at: Instant,
    track: Track,
}

pub struct Resolver {
    client: reqwest::Client,
    cache: Option<CachedTrack>,
}

impl Resolver {
    pub fn new() -> Self {
        Self {
            client: reqwest::Client::new(),
            cache: None,
        }
    }

    pub async fn resolve(&mut self, station_id: &str, raw_title: &str) -> Option<Track> {
        let raw_title = raw_title.trim();
        if let Some(cache) = &self.cache {
            if cache.station_id == station_id
                && cache.raw_title == raw_title
                && cache.resolved_at.elapsed() < CACHE_TIME
            {
                return Some(cache.track.clone());
            }
        }

        let feed_result = tokio::time::timeout(
            LOOKUP_TIMEOUT,
            self.resolve_from_feed(station_id, raw_title),
        )
        .await
        .map_err(|_| "SomaFM song metadata lookup timed out".to_string())
        .and_then(|result| result);
        let resolved = match feed_result {
            Ok(track) => track.or_else(|| parse_icy_title(station_id, raw_title)),
            Err(error) => {
                warn!(%error, station_id, "SomaFM song metadata lookup failed; using ICY title");
                parse_icy_title(station_id, raw_title)
            }
        }?;
        self.cache = Some(CachedTrack {
            station_id: station_id.to_string(),
            raw_title: raw_title.to_string(),
            resolved_at: Instant::now(),
            track: resolved.clone(),
        });
        Some(resolved)
    }

    async fn resolve_from_feed(
        &self,
        station_id: &str,
        raw_title: &str,
    ) -> Result<Option<Track>, String> {
        let mut url = Url::parse("https://somafm.com/songs/").map_err(|error| error.to_string())?;
        url.path_segments_mut()
            .map_err(|_| "invalid SomaFM song API base URL".to_string())?
            .push(&format!("{station_id}.json"));
        let response = self
            .client
            .get(url)
            .send()
            .await
            .map_err(|error| error.to_string())?
            .error_for_status()
            .map_err(|error| error.to_string())?
            .json::<SongResponse>()
            .await
            .map_err(|error| error.to_string())?;
        Ok(select_song(station_id, raw_title, &response.songs))
    }
}

fn select_song(station_id: &str, raw_title: &str, songs: &[Song]) -> Option<Track> {
    songs.iter().find_map(|song| {
        let rendered = format!("{} - {}", song.artist.trim(), song.title.trim());
        if rendered != raw_title.trim() {
            return None;
        }
        Track::new(
            station_id,
            &song.artist,
            &song.title,
            Some(song.album.trim().to_string()),
            song.date.parse().ok(),
        )
    })
}

pub fn parse_icy_title(station_id: &str, raw_title: &str) -> Option<Track> {
    let (artist, title) = raw_title.trim().split_once(" - ")?;
    Track::new(station_id, artist, title, None, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fallback_keeps_dashes_in_track_title() {
        let track = parse_icy_title("groovesalad", "Artist - Track - Radio Edit").unwrap();
        assert_eq!(track.artist, "Artist");
        assert_eq!(track.title, "Track - Radio Edit");
    }

    #[test]
    fn structured_feed_disambiguates_artist_and_title() {
        let songs = vec![Song {
            title: "Hotel Alyssa -".to_string(),
            artist: "Sabu Martinez (Dj Food & Dk)".to_string(),
            album: String::new(),
            date: "1788379118".to_string(),
        }];
        let track = select_song(
            "beatblender",
            "Sabu Martinez (Dj Food & Dk) - Hotel Alyssa -",
            &songs,
        )
        .unwrap();
        assert_eq!(track.artist, "Sabu Martinez (Dj Food & Dk)");
        assert_eq!(track.title, "Hotel Alyssa -");
        assert_eq!(track.source_started_at, Some(1_788_379_118));
    }

    #[test]
    fn non_music_metadata_is_ignored() {
        assert!(parse_icy_title("groovesalad", "SomaFM listener supported radio").is_none());
    }
}
