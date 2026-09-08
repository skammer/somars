use super::{Service, Track};
use rustfm_scrobble_proxy::{Scrobble, Scrobbler};
use std::fs;
use std::io::{self, IsTerminal, Write};
use std::path::Path;

pub(super) struct Client {
    inner: Scrobbler,
}

impl Client {
    pub(super) fn new(
        api_key: &str,
        api_secret: &str,
        configured_session_key: Option<&str>,
        session_path: &Path,
    ) -> Result<Self, String> {
        let mut inner = Scrobbler::new(api_key, api_secret);
        let session_key = configured_session_key
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToOwned::to_owned)
            .or_else(|| {
                fs::read_to_string(session_path)
                    .ok()
                    .map(|value| value.trim().to_string())
                    .filter(|value| !value.is_empty())
            });

        if let Some(session_key) = session_key {
            inner.authenticate_with_session_key(&session_key);
            return Ok(Self { inner });
        }

        if !io::stdin().is_terminal() {
            return Err(format!(
                "no Last.fm session key; set lastfm-session-key or create {}",
                session_path.display()
            ));
        }

        print!("Last.fm username: ");
        io::stdout().flush().map_err(|error| error.to_string())?;
        let mut username = String::new();
        io::stdin()
            .read_line(&mut username)
            .map_err(|error| error.to_string())?;
        let password =
            rpassword::prompt_password("Last.fm password: ").map_err(|error| error.to_string())?;
        let response = inner
            .authenticate_with_password(username.trim(), &password)
            .map_err(|error| error.to_string())?;
        save_session_key(session_path, &response.key)?;
        Ok(Self { inner })
    }
}

impl Service for Client {
    fn name(&self) -> &str {
        "Last.fm"
    }

    fn now_playing(&self, track: &Track) -> Result<(), String> {
        let scrobble = Scrobble::new(&track.artist, &track.title, track.album.as_deref());
        self.inner
            .now_playing(&scrobble)
            .map(|_| ())
            .map_err(|error| error.to_string())
    }

    fn scrobble(&self, track: &Track, listened_at: u64) -> Result<(), String> {
        let mut scrobble = Scrobble::new(&track.artist, &track.title, track.album.as_deref());
        scrobble.with_timestamp(listened_at);
        self.inner
            .scrobble(&scrobble)
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
}

fn save_session_key(path: &Path, session_key: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    fs::write(path, session_key).map_err(|error| error.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}
