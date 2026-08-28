use crate::{action::Action, station::Station, PlaybackState};
use anyhow::{bail, Context};
use block2::RcBlock;
use dispatch::Queue;
use objc2::{rc::Retained, runtime::AnyObject, AnyThread, ClassType};
use objc2_app_kit::NSImage;
use objc2_foundation::{NSMutableDictionary, NSNumber, NSString, NSURL};
use objc2_media_player::{
    MPMediaItemArtwork, MPMediaItemPropertyAlbumTitle, MPMediaItemPropertyArtist,
    MPMediaItemPropertyArtwork, MPMediaItemPropertyTitle, MPNowPlayingInfoCenter,
    MPNowPlayingInfoMediaType, MPNowPlayingInfoPropertyAssetURL,
    MPNowPlayingInfoPropertyDefaultPlaybackRate, MPNowPlayingInfoPropertyIsLiveStream,
    MPNowPlayingInfoPropertyMediaType, MPNowPlayingInfoPropertyPlaybackRate,
    MPNowPlayingInfoPropertyServiceIdentifier, MPNowPlayingPlaybackState, MPRemoteCommand,
    MPRemoteCommandCenter, MPRemoteCommandEvent, MPRemoteCommandHandlerStatus,
};
use std::{
    cell::RefCell,
    collections::{hash_map::DefaultHasher, HashSet},
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    ptr::NonNull,
    sync::{Arc, Mutex},
};
use tracing::warn;

const MAX_ARTWORK_BYTES: u64 = 10 * 1024 * 1024;

#[derive(Clone, Debug)]
struct SessionState {
    playback_state: PlaybackState,
    station: Option<(Station, Option<String>)>,
    artwork_path: Option<PathBuf>,
}

struct MainThreadSession {
    center: Retained<MPNowPlayingInfoCenter>,
    artwork_path: Option<PathBuf>,
    artwork: Option<Retained<MPMediaItemArtwork>>,
    _commands: Vec<CommandRegistration>,
}

struct CommandRegistration {
    command: Retained<MPRemoteCommand>,
    token: Retained<AnyObject>,
}

impl Drop for CommandRegistration {
    fn drop(&mut self) {
        // SAFETY: token came from this command's addTargetWithHandler call.
        unsafe { self.command.removeTarget(Some(&self.token)) };
    }
}

thread_local! {
    static MAIN_THREAD_SESSION: RefCell<Option<MainThreadSession>> = const {
        RefCell::new(None)
    };
}

#[derive(Debug)]
pub struct MediaSessionHandle {
    state: Arc<Mutex<SessionState>>,
    artwork_requests: Arc<Mutex<HashSet<String>>>,
}

impl MediaSessionHandle {
    pub fn start(action_tx: tokio::sync::mpsc::UnboundedSender<Action>, _volume: f32) -> Self {
        Queue::main().exec_async(move || initialize(action_tx));
        Self {
            state: Arc::new(Mutex::new(SessionState {
                playback_state: PlaybackState::Stopped,
                station: None,
                artwork_path: None,
            })),
            artwork_requests: Arc::new(Mutex::new(HashSet::new())),
        }
    }

    pub fn set_playback_state(&self, state: PlaybackState) {
        self.update(|session| session.playback_state = state);
    }

    pub fn set_station(&self, station: Station) {
        self.set_station_metadata(station, None);
    }

    pub fn set_track_title(&self, station: Station, title: String) {
        self.set_station_metadata(station, Some(title));
    }

    pub fn set_volume(&self, _volume: f32) {}

    fn update(&self, update: impl FnOnce(&mut SessionState)) {
        let snapshot = {
            let Ok(mut state) = self.state.lock() else {
                return;
            };
            update(&mut state);
            state.clone()
        };
        dispatch(snapshot);
    }

    fn set_station_metadata(&self, station: Station, track_title: Option<String>) {
        let artwork_url = station.image.trim().to_string();
        let cached_path = cached_artwork_path(&artwork_url);
        let snapshot = {
            let Ok(mut state) = self.state.lock() else {
                return;
            };
            let same_artwork = state
                .station
                .as_ref()
                .is_some_and(|(current, _)| current.image.trim() == artwork_url);
            state.artwork_path = if same_artwork {
                state.artwork_path.clone().or(cached_path)
            } else {
                cached_path
            };
            state.station = Some((station, track_title));
            state.clone()
        };
        let needs_download = !artwork_url.is_empty() && snapshot.artwork_path.is_none();
        dispatch(snapshot);
        if needs_download {
            self.request_artwork(artwork_url);
        }
    }

    fn request_artwork(&self, artwork_url: String) {
        let should_start = self
            .artwork_requests
            .lock()
            .is_ok_and(|mut requests| requests.insert(artwork_url.clone()));
        if !should_start {
            return;
        }

        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            if let Ok(mut requests) = self.artwork_requests.lock() {
                requests.remove(&artwork_url);
            }
            warn!(url = %artwork_url, "cannot download macOS artwork outside Tokio runtime");
            return;
        };
        let state = Arc::clone(&self.state);
        let requests = Arc::clone(&self.artwork_requests);
        runtime.spawn(async move {
            let result = download_artwork(&artwork_url).await;
            if let Ok(mut requests) = requests.lock() {
                requests.remove(&artwork_url);
            }

            match result {
                Ok(path) => {
                    let snapshot = {
                        let Ok(mut state) = state.lock() else {
                            return;
                        };
                        let is_current = state
                            .station
                            .as_ref()
                            .is_some_and(|(station, _)| station.image.trim() == artwork_url);
                        if !is_current {
                            return;
                        }
                        state.artwork_path = Some(path);
                        state.clone()
                    };
                    dispatch(snapshot);
                }
                Err(error) => {
                    warn!(%error, url = %artwork_url, "failed to download macOS artwork");
                }
            }
        });
    }
}

impl Drop for MediaSessionHandle {
    fn drop(&mut self) {
        Queue::main().exec_async(|| {
            MAIN_THREAD_SESSION.with(|session| {
                session.borrow_mut().take();
            });
        });
    }
}

fn initialize(action_tx: tokio::sync::mpsc::UnboundedSender<Action>) {
    // SAFETY: Apple documents both accessors as process-wide shared objects.
    let commands = unsafe { MPRemoteCommandCenter::sharedCommandCenter() };
    let session = MainThreadSession {
        center: unsafe { MPNowPlayingInfoCenter::defaultCenter() },
        artwork_path: None,
        artwork: None,
        _commands: command_registrations(&commands, action_tx),
    };
    MAIN_THREAD_SESSION.with(|slot| *slot.borrow_mut() = Some(session));
}

fn dispatch(state: SessionState) {
    Queue::main().exec_async(move || apply(state));
}

fn apply(state: SessionState) {
    MAIN_THREAD_SESSION.with(|session| {
        let mut session = session.borrow_mut();
        let Some(session) = session.as_mut() else {
            return;
        };
        if let Some((station, track_title)) = state.station.as_ref() {
            publish_metadata(
                session,
                station,
                track_title.as_deref(),
                &state.playback_state,
                state.artwork_path.as_deref(),
            );
        }
        // SAFETY: called on main thread with valid MediaPlayer enum value.
        unsafe {
            session
                .center
                .setPlaybackState(to_native_playback_state(&state.playback_state));
        }
    });
}

fn command_registrations(
    commands: &MPRemoteCommandCenter,
    action_tx: tokio::sync::mpsc::UnboundedSender<Action>,
) -> Vec<CommandRegistration> {
    // SAFETY: command center owns and returns valid command instances.
    unsafe {
        vec![
            register_command(commands.playCommand(), action_tx.clone(), Action::Play),
            register_command(commands.pauseCommand(), action_tx.clone(), Action::Pause),
            register_command(commands.stopCommand(), action_tx.clone(), Action::Stop),
            register_command(
                commands.togglePlayPauseCommand(),
                action_tx.clone(),
                Action::TogglePause,
            ),
            register_command(
                commands.nextTrackCommand(),
                action_tx.clone(),
                Action::TuneNext,
            ),
            register_command(commands.previousTrackCommand(), action_tx, Action::TunePrev),
        ]
    }
}

fn register_command(
    command: Retained<MPRemoteCommand>,
    action_tx: tokio::sync::mpsc::UnboundedSender<Action>,
    action: Action,
) -> CommandRegistration {
    // SAFETY: command came from process-wide MPRemoteCommandCenter.
    unsafe { command.setEnabled(true) };
    let handler = RcBlock::new(move |_: NonNull<MPRemoteCommandEvent>| {
        if action_tx.send(action.clone()).is_ok() {
            MPRemoteCommandHandlerStatus::Success
        } else {
            MPRemoteCommandHandlerStatus::CommandFailed
        }
    });
    // SAFETY: captured sender is thread-safe; signature matches MediaPlayer handler contract.
    let token = unsafe { command.addTargetWithHandler(&handler) };
    CommandRegistration { command, token }
}

fn publish_metadata(
    session: &mut MainThreadSession,
    station: &Station,
    track_title: Option<&str>,
    playback_state: &PlaybackState,
    artwork_path: Option<&Path>,
) {
    let info = NSMutableDictionary::<NSString, AnyObject>::new();

    // SAFETY: each value matches the documented type for its MediaPlayer key.
    unsafe {
        insert_object(
            &info,
            MPMediaItemPropertyTitle,
            NSString::from_str(track_title.unwrap_or(&station.title)),
        );
        insert_object(
            &info,
            MPMediaItemPropertyAlbumTitle,
            NSString::from_str(&station.title),
        );
        insert_object(
            &info,
            MPNowPlayingInfoPropertyIsLiveStream,
            NSNumber::new_bool(true),
        );
        insert_object(
            &info,
            MPNowPlayingInfoPropertyMediaType,
            NSNumber::new_usize(MPNowPlayingInfoMediaType::Audio.0),
        );
        insert_object(
            &info,
            MPNowPlayingInfoPropertyServiceIdentifier,
            NSString::from_str("somars"),
        );
        insert_object(
            &info,
            MPNowPlayingInfoPropertyDefaultPlaybackRate,
            NSNumber::new_f64(1.0),
        );
        insert_object(
            &info,
            MPNowPlayingInfoPropertyPlaybackRate,
            NSNumber::new_f64(if matches!(playback_state, PlaybackState::Playing) {
                1.0
            } else {
                0.0
            }),
        );
        if let Some(url) = NSURL::URLWithString(&NSString::from_str(&station.url)) {
            insert_object(&info, MPNowPlayingInfoPropertyAssetURL, url);
        }
        if !station.dj.is_empty() {
            insert_object(
                &info,
                MPMediaItemPropertyArtist,
                NSString::from_str(&station.dj),
            );
        }
    }

    if session.artwork_path.as_deref() != artwork_path {
        session.artwork_path = artwork_path.map(Path::to_path_buf);
        session.artwork = artwork_path.and_then(load_artwork);
    }

    if let Some(artwork) = session.artwork.clone() {
        // SAFETY: artwork is correct value type for MPMediaItemPropertyArtwork.
        unsafe { insert_object(&info, MPMediaItemPropertyArtwork, artwork) };
    }

    // SAFETY: dictionary uses NSString keys and valid Objective-C values.
    unsafe { session.center.setNowPlayingInfo(Some(&info)) };
}

fn insert_object<T: ClassType + 'static>(
    info: &NSMutableDictionary<NSString, AnyObject>,
    key: &NSString,
    value: Retained<T>,
) {
    let value: Retained<AnyObject> = value.into();
    info.insert(key, &value);
}

fn load_artwork(path: &Path) -> Option<Retained<MPMediaItemArtwork>> {
    let path_string = NSString::from_str(path.to_string_lossy().as_ref());
    let image = NSImage::initWithContentsOfFile(NSImage::alloc(), &path_string);
    let Some(image) = image else {
        warn!(path = %path.display(), "failed to load macOS artwork");
        return None;
    };
    let size = image.size();
    let image_handler = RcBlock::new(move |_| NonNull::from(&*image));

    // SAFETY: handler returns a retained NSImage for artwork lifetime.
    Some(unsafe {
        MPMediaItemArtwork::initWithBoundsSize_requestHandler(
            MPMediaItemArtwork::alloc(),
            size,
            &image_handler,
        )
    })
}

fn cached_artwork_path(url: &str) -> Option<PathBuf> {
    if url.is_empty() {
        return None;
    }
    let path = artwork_cache_path(url);
    std::fs::metadata(&path)
        .is_ok_and(|metadata| metadata.is_file() && metadata.len() > 0)
        .then_some(path)
}

fn artwork_cache_path(url: &str) -> PathBuf {
    let mut hasher = DefaultHasher::new();
    url.hash(&mut hasher);
    dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("somars")
        .join("artwork")
        .join(format!("{:016x}", hasher.finish()))
}

async fn download_artwork(url: &str) -> anyhow::Result<PathBuf> {
    let path = artwork_cache_path(url);
    if std::fs::metadata(&path).is_ok_and(|metadata| metadata.is_file() && metadata.len() > 0) {
        return Ok(path);
    }

    let response = reqwest::get(url)
        .await
        .with_context(|| format!("request failed: {url}"))?
        .error_for_status()
        .with_context(|| format!("server rejected artwork: {url}"))?;
    if response
        .content_length()
        .is_some_and(|length| length > MAX_ARTWORK_BYTES)
    {
        bail!("artwork exceeds {MAX_ARTWORK_BYTES} bytes");
    }
    let bytes = response
        .bytes()
        .await
        .with_context(|| format!("failed to read artwork: {url}"))?;
    if bytes.is_empty() {
        bail!("artwork response is empty");
    }
    if bytes.len() as u64 > MAX_ARTWORK_BYTES {
        bail!("artwork exceeds {MAX_ARTWORK_BYTES} bytes");
    }

    let parent = path.parent().context("artwork cache has no parent")?;
    tokio::fs::create_dir_all(parent)
        .await
        .context("failed to create artwork cache")?;
    let temporary_path = path.with_extension(format!("tmp-{}", std::process::id()));
    tokio::fs::write(&temporary_path, &bytes)
        .await
        .context("failed to write artwork cache")?;
    tokio::fs::rename(&temporary_path, &path)
        .await
        .context("failed to commit artwork cache")?;
    Ok(path)
}

fn to_native_playback_state(state: &PlaybackState) -> MPNowPlayingPlaybackState {
    match state {
        PlaybackState::Playing => MPNowPlayingPlaybackState::Playing,
        PlaybackState::Paused => MPNowPlayingPlaybackState::Paused,
        PlaybackState::Stopped => MPNowPlayingPlaybackState::Stopped,
    }
}
