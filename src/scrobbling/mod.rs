//! Service-independent scrobbling orchestration.
//!
//! The service adapters and tracker deliberately depend on track/playback
//! events only, so they can later move into standalone crates.

mod lastfm;
mod listenbrainz;
pub mod metadata;

use serde::{Deserialize, Serialize};
use std::env;
use std::path::Path;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tracing::{error, info, warn};

const DEFAULT_SCROBBLE_TIME: Duration = Duration::from_secs(4 * 60);
const MIN_TRACK_LENGTH: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct Config {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lastfm_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lastfm_secret: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lastfm_session_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listenbrainz_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_play_time: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub listenbrainz: Vec<ListenBrainzConfig>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct ListenBrainzConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    pub token: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Track {
    pub station_id: String,
    pub artist: String,
    pub title: String,
    pub album: Option<String>,
    pub source_started_at: Option<u64>,
}

impl Track {
    pub fn new(
        station_id: impl Into<String>,
        artist: impl Into<String>,
        title: impl Into<String>,
        album: Option<String>,
        source_started_at: Option<u64>,
    ) -> Option<Self> {
        let station_id = station_id.into();
        let artist = artist.into().trim().to_string();
        let title = title.into().trim().to_string();
        if station_id.is_empty() || artist.is_empty() || title.is_empty() {
            return None;
        }
        Some(Self {
            station_id,
            artist,
            title,
            album: album.filter(|album| !album.trim().is_empty()),
            source_started_at,
        })
    }

    fn same_identity(&self, other: &Self) -> bool {
        self.station_id == other.station_id
            && self.artist == other.artist
            && self.title == other.title
    }
}

trait Service: Send {
    fn name(&self) -> &str;
    fn now_playing(&self, track: &Track) -> Result<(), String>;
    fn scrobble(&self, track: &Track, listened_at: u64) -> Result<(), String>;
}

#[derive(Clone, Debug)]
pub struct ScrobblingHandle {
    tx: mpsc::Sender<Command>,
    pub services: Vec<String>,
}

impl ScrobblingHandle {
    pub fn track(&self, track: Track) {
        let _ = self.tx.send(Command::Track(track));
    }

    pub fn pause(&self) {
        let _ = self.tx.send(Command::Pause);
    }

    pub fn resume(&self) {
        let _ = self.tx.send(Command::Resume);
    }

    pub fn stop(&self) {
        let _ = self.tx.send(Command::Stop);
    }
}

pub fn start(config: &Config, session_path: &Path) -> Option<ScrobblingHandle> {
    let mut services: Vec<Box<dyn Service>> = Vec::new();
    let key = env_value("LASTFM_KEY").or_else(|| config.lastfm_key.clone());
    let secret = env_value("LASTFM_SECRET").or_else(|| config.lastfm_secret.clone());
    let session_key = env_value("LASTFM_SESSION_KEY").or_else(|| config.lastfm_session_key.clone());

    match (key, secret) {
        (Some(key), Some(secret)) => {
            match lastfm::Client::new(&key, &secret, session_key.as_deref(), session_path) {
                Ok(client) => services.push(Box::new(client)),
                Err(error) => report_initialization_error("Last.fm", &error),
            }
        }
        (None, None) => {}
        _ => {
            report_initialization_error("Last.fm", "both lastfm-key and lastfm-secret are required")
        }
    }

    let global_token =
        env_value("LISTENBRAINZ_TOKEN").or_else(|| config.listenbrainz_token.clone());
    let listenbrainz_configs = if config.listenbrainz.is_empty() {
        global_token
            .map(|token| vec![ListenBrainzConfig { url: None, token }])
            .unwrap_or_default()
    } else {
        if global_token.is_some() {
            warn!("listenbrainz-token ignored because [[listenbrainz]] is configured");
        }
        config.listenbrainz.clone()
    };

    for listenbrainz_config in &listenbrainz_configs {
        match listenbrainz::Client::new(listenbrainz_config) {
            Ok(client) => services.push(Box::new(client)),
            Err(error) => report_initialization_error("ListenBrainz", &error),
        }
    }

    if services.is_empty() {
        return None;
    }

    let service_names = services
        .iter()
        .map(|service| service.name().to_string())
        .collect();
    let (tx, rx) = mpsc::channel();
    let min_play_time = config.min_play_time.map(Duration::from_secs);
    if let Err(error) = std::thread::Builder::new()
        .name("somars-scrobbler".to_string())
        .spawn(move || Worker::new(services, min_play_time).run(rx))
    {
        report_initialization_error("scrobbling worker", &error.to_string());
        return None;
    }

    Some(ScrobblingHandle {
        tx,
        services: service_names,
    })
}

fn env_value(name: &str) -> Option<String> {
    env::var(name).ok().filter(|value| !value.trim().is_empty())
}

fn report_initialization_error(service: &str, message: &str) {
    eprintln!("{service} scrobbling disabled: {message}");
    error!(service, error = message, "Scrobbling initialization failed");
}

#[derive(Debug)]
enum Command {
    Track(Track),
    Pause,
    Resume,
    Stop,
}

struct CurrentTrack {
    track: Track,
    received_at: Instant,
    listened_at: u64,
    accumulated: Duration,
    resumed_at: Option<Instant>,
    began_at_boundary: bool,
    announced: bool,
    scrobbled: bool,
}

impl CurrentTrack {
    fn elapsed(&self, now: Instant) -> Duration {
        self.accumulated
            + self
                .resumed_at
                .map(|started| now.saturating_duration_since(started))
                .unwrap_or_default()
    }

    fn pause(&mut self, now: Instant) {
        if let Some(started) = self.resumed_at.take() {
            self.accumulated += now.saturating_duration_since(started);
        }
    }
}

struct Worker {
    services: Vec<Box<dyn Service>>,
    min_play_time: Option<Duration>,
    current: Option<CurrentTrack>,
    playing: bool,
}

impl Worker {
    fn new(services: Vec<Box<dyn Service>>, min_play_time: Option<Duration>) -> Self {
        Self {
            services,
            min_play_time,
            current: None,
            playing: false,
        }
    }

    fn run(mut self, rx: mpsc::Receiver<Command>) {
        loop {
            match rx.recv_timeout(Duration::from_secs(1)) {
                Ok(command) => self.handle(command),
                Err(RecvTimeoutError::Timeout) => self.maybe_scrobble(None),
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
    }

    fn handle(&mut self, command: Command) {
        match command {
            Command::Track(track) => self.set_track(track),
            Command::Pause => {
                self.playing = false;
                if let Some(current) = &mut self.current {
                    current.pause(Instant::now());
                }
            }
            Command::Resume => {
                self.playing = true;
                let should_announce = self
                    .current
                    .as_ref()
                    .map(|current| !current.announced)
                    .unwrap_or(false);
                if let Some(current) = &mut self.current {
                    current.resumed_at.get_or_insert_with(Instant::now);
                }
                if should_announce {
                    self.announce_current();
                }
            }
            Command::Stop => {
                self.maybe_scrobble(None);
                self.current = None;
                self.playing = false;
            }
        }
    }

    fn set_track(&mut self, track: Track) {
        if let Some(current) = &mut self.current {
            if current.track.same_identity(&track) {
                if current.track.album.is_none() {
                    current.track.album = track.album;
                }
                if current.track.source_started_at.is_none() {
                    current.track.source_started_at = track.source_started_at;
                }
                return;
            }
        }

        let began_at_boundary = self
            .current
            .as_ref()
            .map(|current| self.playing && current.track.station_id == track.station_id)
            .unwrap_or(false);
        self.maybe_scrobble(Some(&track));

        let now = Instant::now();
        let now_epoch = unix_now();
        let listened_at = if began_at_boundary {
            track
                .source_started_at
                .filter(|timestamp| *timestamp <= now_epoch.saturating_add(300))
                .unwrap_or(now_epoch)
        } else {
            now_epoch
        };
        self.current = Some(CurrentTrack {
            track,
            received_at: now,
            listened_at,
            accumulated: Duration::ZERO,
            resumed_at: self.playing.then_some(now),
            began_at_boundary,
            announced: false,
            scrobbled: false,
        });
        if self.playing {
            self.announce_current();
        }
    }

    fn announce_current(&mut self) {
        let Some(current) = &mut self.current else {
            return;
        };
        for service in &self.services {
            match service.now_playing(&current.track) {
                Ok(()) => {
                    info!(service = service.name(), artist = %current.track.artist, track = %current.track.title, "Now playing submitted")
                }
                Err(error) => {
                    error!(service = service.name(), %error, "Now playing submission failed")
                }
            }
        }
        current.announced = true;
    }

    fn maybe_scrobble(&mut self, next: Option<&Track>) {
        let now = Instant::now();
        let Some(current) = &self.current else {
            return;
        };
        if current.scrobbled {
            return;
        }

        let elapsed = current.elapsed(now);
        let duration = next.and_then(|next| track_duration(current, next, now));
        if !qualifies(elapsed, duration, self.min_play_time) {
            return;
        }

        let track = current.track.clone();
        let listened_at = current.listened_at;
        for service in &self.services {
            match service.scrobble(&track, listened_at) {
                Ok(()) => {
                    info!(service = service.name(), artist = %track.artist, track = %track.title, "Track scrobbled")
                }
                Err(error) => {
                    error!(service = service.name(), %error, "Scrobble submission failed")
                }
            }
        }
        if let Some(current) = &mut self.current {
            current.scrobbled = true;
        }
    }
}

fn track_duration(current: &CurrentTrack, next: &Track, now: Instant) -> Option<Duration> {
    if current.track.station_id != next.station_id {
        return None;
    }
    match (current.track.source_started_at, next.source_started_at) {
        (Some(start), Some(end)) if end > start => Some(Duration::from_secs(end - start)),
        _ if current.began_at_boundary => Some(now.saturating_duration_since(current.received_at)),
        _ => None,
    }
}

fn qualifies(
    elapsed: Duration,
    track_duration: Option<Duration>,
    min_play_time: Option<Duration>,
) -> bool {
    if track_duration.is_some_and(|duration| duration <= MIN_TRACK_LENGTH) {
        return false;
    }
    let required = min_play_time.unwrap_or_else(|| {
        track_duration
            .map(|duration| (duration / 2).min(DEFAULT_SCROBBLE_TIME))
            .unwrap_or(DEFAULT_SCROBBLE_TIME)
    });
    elapsed >= required
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Debug, PartialEq, Eq)]
    enum Submission {
        NowPlaying(Track),
        Scrobble(Track, u64),
    }

    struct RecordingService {
        submissions: Arc<Mutex<Vec<Submission>>>,
    }

    impl Service for RecordingService {
        fn name(&self) -> &str {
            "test"
        }

        fn now_playing(&self, track: &Track) -> Result<(), String> {
            self.submissions
                .lock()
                .unwrap()
                .push(Submission::NowPlaying(track.clone()));
            Ok(())
        }

        fn scrobble(&self, track: &Track, listened_at: u64) -> Result<(), String> {
            self.submissions
                .lock()
                .unwrap()
                .push(Submission::Scrobble(track.clone(), listened_at));
            Ok(())
        }
    }

    #[test]
    fn default_rule_is_half_or_four_minutes() {
        assert!(qualifies(
            Duration::from_secs(90),
            Some(Duration::from_secs(180)),
            None
        ));
        assert!(!qualifies(
            Duration::from_secs(89),
            Some(Duration::from_secs(180)),
            None
        ));
        assert!(qualifies(
            Duration::from_secs(240),
            Some(Duration::from_secs(900)),
            None
        ));
    }

    #[test]
    fn short_tracks_are_never_scrobbled() {
        assert!(!qualifies(
            Duration::from_secs(30),
            Some(Duration::from_secs(30)),
            Some(Duration::ZERO)
        ));
    }

    #[test]
    fn unknown_duration_uses_four_minutes() {
        assert!(!qualifies(Duration::from_secs(239), None, None));
        assert!(qualifies(Duration::from_secs(240), None, None));
    }

    #[test]
    fn worker_submits_resolved_artist_and_title_once() {
        let submissions = Arc::new(Mutex::new(Vec::new()));
        let service = RecordingService {
            submissions: submissions.clone(),
        };
        let mut worker = Worker::new(vec![Box::new(service)], Some(Duration::ZERO));
        worker.playing = true;
        let track = Track::new(
            "groovesalad",
            "Bluetech",
            "Enter The Lovely",
            Some("Sines and Singularities".to_string()),
            Some(1_788_367_512),
        )
        .unwrap();

        worker.set_track(track.clone());
        worker.maybe_scrobble(None);
        worker.maybe_scrobble(None);

        let submissions = submissions.lock().unwrap();
        assert_eq!(submissions.len(), 2);
        assert_eq!(submissions[0], Submission::NowPlaying(track.clone()));
        assert!(matches!(
            &submissions[1],
            Submission::Scrobble(submitted, _) if submitted == &track
        ));
    }
}
