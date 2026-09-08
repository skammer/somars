use super::{ListenBrainzConfig, Service, Track};
use listenbrainz::raw::request::{ListenType, Payload, SubmitListens, TrackMetadata};
use listenbrainz::raw::Client as RawClient;

pub(super) struct Client {
    inner: RawClient,
    token: String,
    name: String,
}

impl Client {
    pub(super) fn new(config: &ListenBrainzConfig) -> Result<Self, String> {
        if config.token.trim().is_empty() {
            return Err("empty ListenBrainz token".to_string());
        }
        let (inner, name) = match config.url.as_deref() {
            Some(url) if !url.trim().is_empty() => {
                let url = normalize_api_url(url);
                (
                    RawClient::new_with_url(&url),
                    format!("ListenBrainz ({url})"),
                )
            }
            _ => (RawClient::new(), "ListenBrainz".to_string()),
        };
        let validation = inner
            .validate_token(config.token.trim())
            .map_err(|error| error.to_string())?;
        if !validation.valid {
            return Err(validation.message);
        }
        Ok(Self {
            inner,
            token: config.token.trim().to_string(),
            name,
        })
    }

    fn submit(
        &self,
        listen_type: ListenType,
        track: &Track,
        timestamp: Option<i64>,
    ) -> Result<(), String> {
        let payload = [Payload {
            listened_at: timestamp,
            track_metadata: TrackMetadata {
                artist_name: track.artist.as_str(),
                track_name: track.title.as_str(),
                release_name: track.album.as_deref(),
                additional_info: None,
            },
        }];
        self.inner
            .submit_listens(
                &self.token,
                SubmitListens {
                    listen_type,
                    payload: &payload,
                },
            )
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
}

impl Service for Client {
    fn name(&self) -> &str {
        &self.name
    }

    fn now_playing(&self, track: &Track) -> Result<(), String> {
        self.submit(ListenType::PlayingNow, track, None)
    }

    fn scrobble(&self, track: &Track, listened_at: u64) -> Result<(), String> {
        let timestamp = i64::try_from(listened_at).map_err(|error| error.to_string())?;
        self.submit(ListenType::Single, track, Some(timestamp))
    }
}

fn normalize_api_url(url: &str) -> String {
    let url = url.trim().trim_end_matches('/');
    if url.ends_with("/1") {
        format!("{url}/")
    } else {
        format!("{url}/1/")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_instance_root() {
        assert_eq!(
            normalize_api_url("https://api.listenbrainz.org"),
            "https://api.listenbrainz.org/1/"
        );
        assert_eq!(
            normalize_api_url("https://example.test/1/"),
            "https://example.test/1/"
        );
    }
}
