use crate::{config::StreamFormat, error::AppError};
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq)]
pub struct Station {
    pub id: String,
    pub title: String,
    pub description: String,
    pub dj: String,
    pub genre: String,
    pub url: String,
    pub image: String,
    pub last_playing: String,
}

#[derive(Debug, Deserialize)]
struct Playlist {
    url: String,
    format: String,
}

#[derive(Debug, Deserialize)]
struct Channel {
    id: String,
    title: String,
    description: String,
    dj: String,
    genre: String,
    image: String,
    #[serde(rename = "lastPlaying")]
    last_playing: String,
    playlists: Vec<Playlist>,
}

#[derive(Debug, Deserialize)]
struct ChannelResponse {
    channels: Vec<Channel>,
}

impl Station {
    async fn parse_pls(client: &reqwest::Client, url: &str) -> Result<String, AppError> {
        let content = client
            .get(url)
            .send()
            .await?
            .error_for_status()?
            .text()
            .await?;
        parse_pls_content(&content)
    }

    pub async fn fetch_all(format: StreamFormat, max_bitrate: u32) -> Result<Vec<Self>, AppError> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .build()?;
        let response: ChannelResponse = client
            .get("https://somafm.com/channels.json")
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;

        let stations = futures::future::join_all(response.channels.into_iter().map(|channel| {
            let client = &client;
            async move {
                let stream_url = resolve_stream(client, &channel, format, max_bitrate)
                    .await
                    .unwrap_or_else(|error| {
                        tracing::warn!(station = %channel.id, %error, "Stream unavailable");
                        String::new()
                    });

                Station {
                    id: channel.id,
                    title: channel.title,
                    description: channel.description,
                    dj: channel.dj,
                    genre: channel.genre,
                    url: stream_url,
                    image: channel.image,
                    last_playing: channel.last_playing,
                }
            }
        }))
        .await;

        Ok(stations)
    }
}

fn parse_pls_content(content: &str) -> Result<String, AppError> {
    content
        .lines()
        .find_map(|line| {
            let (key, value) = line.trim().split_once('=')?;
            let index = key.trim().strip_prefix("File")?.parse::<u32>().ok()?;
            let url = value.trim();
            (index > 0 && !url.is_empty()).then(|| url.to_string())
        })
        .ok_or_else(|| AppError::Station("No stream URL found in PLS file".into()))
}

/// Read the bitrate from the resolved mount, never from a PLS filename:
/// for example, groovesalad130.pls points to groovesalad-128-aac.
fn stream_bitrate(stream: &str, format: StreamFormat) -> Option<u32> {
    let url = url::Url::parse(stream).ok()?;
    let mut parts = url.path().rsplit('-');
    if parts.next()? != format.as_str() {
        return None;
    }
    parts
        .next()?
        .parse::<u32>()
        .ok()
        .filter(|bitrate| *bitrate > 0)
}

fn select_stream(streams: &[String], format: StreamFormat, max_bitrate: u32) -> Option<&str> {
    streams
        .iter()
        .filter_map(|stream| {
            let bitrate = stream_bitrate(stream, format)?;
            (max_bitrate == 0 || bitrate <= max_bitrate).then_some((bitrate, stream.as_str()))
        })
        .max_by_key(|(bitrate, _)| *bitrate)
        .map(|(_, stream)| stream)
}

/// channels.json lists only the highest MP3 rate. The official per-channel
/// direct-links page also advertises lower rates, including AAC-HE.
fn direct_playlists(html: &str, format: StreamFormat) -> Vec<String> {
    let heading = match format {
        StreamFormat::Mp3 => "MP3 ",
        StreamFormat::Aac => "AAC",
    };
    html.split("<h2>")
        .filter_map(|section| {
            let (title, body) = section.split_once("</h2>")?;
            if !title.starts_with(heading) {
                return None;
            }
            let value = body.split_once("Main PLS: ")?.1.split('<').next()?.trim();
            let url = url::Url::parse(value).ok()?;
            matches!(url.scheme(), "http" | "https").then(|| url.to_string())
        })
        .collect()
}

async fn resolve_playlists(client: &reqwest::Client, playlists: &[String]) -> Vec<String> {
    futures::future::join_all(playlists.iter().map(|playlist| async move {
        match Station::parse_pls(client, playlist).await {
            Ok(stream) => Some(stream),
            Err(error) => {
                tracing::warn!(%playlist, %error, "Failed to resolve playlist");
                None
            }
        }
    }))
    .await
    .into_iter()
    .flatten()
    .collect()
}

async fn resolve_stream(
    client: &reqwest::Client,
    channel: &Channel,
    format: StreamFormat,
    max_bitrate: u32,
) -> Result<String, AppError> {
    let playlists: Vec<_> = channel
        .playlists
        .iter()
        .filter(|playlist| {
            playlist.format == format.as_str()
                || (format == StreamFormat::Aac && playlist.format == "aacp")
        })
        .map(|playlist| playlist.url.clone())
        .collect();
    let mut streams = resolve_playlists(client, &playlists).await;
    if max_bitrate == 0
        || streams.iter().all(|stream| {
            stream_bitrate(stream, format).is_some_and(|bitrate| bitrate <= max_bitrate)
        })
    {
        if let Some(stream) = select_stream(&streams, format, max_bitrate) {
            return Ok(stream.to_string());
        }
    }

    let page = client
        .get(format!(
            "https://somafm.com/{}/directstreamlinks.html",
            channel.id
        ))
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    let additional: Vec<_> = direct_playlists(&page, format)
        .into_iter()
        .filter(|playlist| !playlists.contains(playlist))
        .collect();
    streams.extend(resolve_playlists(client, &additional).await);
    select_stream(&streams, format, max_bitrate)
        .map(str::to_string)
        .ok_or_else(|| {
            AppError::Station(format!(
                "No {} stream within bitrate limit {} kbps (0 = unlimited)",
                format.as_str(),
                max_bitrate,
            ))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_highest_bitrate_within_limit_and_format() {
        let streams: Vec<String> = [
            "https://ice1.somafm.com/test-320-mp3",
            "https://ice1.somafm.com/test-128-mp3",
            "https://ice1.somafm.com/test-256-mp3",
            "https://ice1.somafm.com/test-192-aac",
            "https://ice1.somafm.com/test-256-aac",
        ]
        .into_iter()
        .map(str::to_string)
        .collect();
        for (format, limit, expected) in [
            (StreamFormat::Mp3, 0, Some(320)),
            (StreamFormat::Mp3, 320, Some(320)),
            (StreamFormat::Mp3, 256, Some(256)),
            (StreamFormat::Mp3, 192, Some(128)),
            (StreamFormat::Mp3, 64, None),
            (StreamFormat::Aac, 0, Some(256)),
            (StreamFormat::Aac, 224, Some(192)),
            (StreamFormat::Aac, 128, None),
        ] {
            assert_eq!(
                select_stream(&streams, format, limit)
                    .and_then(|stream| stream_bitrate(stream, format)),
                expected
            );
        }
        assert_eq!(select_stream(&[], StreamFormat::Mp3, 0), None);
    }

    #[test]
    fn resolves_real_bitrate_instead_of_playlist_filename() {
        let stream = parse_pls_content(
            "[playlist]\r\nFile1=https://ice1.somafm.com/groovesalad-128-aac?token=a=b\r\nFile2=https://ice2.somafm.com/groovesalad-128-aac",
        ).unwrap();
        assert!(stream.ends_with("?token=a=b"));
        assert_eq!(stream_bitrate(&stream, StreamFormat::Aac), Some(128));
        assert_eq!(
            stream_bitrate("https://somafm.com/groovesalad130.pls", StreamFormat::Aac),
            None
        );
        assert_eq!(
            stream_bitrate("https://ice1.somafm.com/test-0-mp3", StreamFormat::Mp3),
            None
        );
        assert!(parse_pls_content("<html>Not a playlist</html>").is_err());
        assert!(parse_pls_content("File1=").is_err());
    }

    #[test]
    fn discovers_rates_omitted_from_catalog_including_he_aac() {
        let html = r#"
<h2>AAC 128kb</h2><p class="url">Main PLS: https://somafm.com/test130.pls</p>
<h2>MP3 128kb</h2><p class="url">Main PLS: https://somafm.com/test.pls</p>
<h2>AAC-HE 64kb</h2><p class="url">Main PLS: https://somafm.com/test64.pls</p>
<h2>MP3 320kb</h2><p class="url">Main PLS: https://somafm.com/test320.pls</p>
<h2>AAC 256kb</h2><p class="url">Main PLS: https://somafm.com/test256aac.pls</p>
"#;
        assert_eq!(
            direct_playlists(html, StreamFormat::Mp3),
            vec![
                "https://somafm.com/test.pls",
                "https://somafm.com/test320.pls",
            ]
        );
        assert_eq!(
            direct_playlists(html, StreamFormat::Aac),
            vec![
                "https://somafm.com/test130.pls",
                "https://somafm.com/test64.pls",
                "https://somafm.com/test256aac.pls",
            ]
        );
        assert!(direct_playlists("<html>Unavailable</html>", StreamFormat::Mp3).is_empty());
    }

    #[tokio::test]
    #[ignore = "requires live SomaFM catalog, playlists and audio streams"]
    async fn live_stream_selection_and_aac_decode() {
        use rodio::Source;
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .build()
            .unwrap();
        let catalog: ChannelResponse = client
            .get("https://somafm.com/channels.json")
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json()
            .await
            .unwrap();
        for id in ["groovesalad", "bootliquor"] {
            let channel = catalog
                .channels
                .iter()
                .find(|channel| channel.id == id)
                .unwrap();
            for limit in [0, 256, 128] {
                let stream = resolve_stream(&client, channel, StreamFormat::Mp3, limit)
                    .await
                    .unwrap();
                let bitrate = stream_bitrate(&stream, StreamFormat::Mp3).unwrap();
                assert!(limit == 0 || bitrate <= limit);
                if limit == 128 {
                    assert_eq!(bitrate, 128);
                }
                eprintln!("{id} mp3 limit={limit}: {stream}");
            }
            for limit in [128, 64, 32] {
                let stream = resolve_stream(&client, channel, StreamFormat::Aac, limit)
                    .await
                    .unwrap();
                assert!(stream_bitrate(&stream, StreamFormat::Aac).unwrap() <= limit);
                eprintln!("{id} aac limit={limit}: {stream}");
                let mut response = client
                    .get(&stream)
                    .send()
                    .await
                    .unwrap()
                    .error_for_status()
                    .unwrap();
                let mut bytes = Vec::new();
                while bytes.len() < 16_384 {
                    bytes.extend_from_slice(
                        &response.chunk().await.unwrap().expect("audio stream ended"),
                    );
                }
                drop(response);
                let decoder =
                    crate::audio::aac::AacSource::new(std::io::Cursor::new(bytes)).unwrap();
                eprintln!(
                    "{id} AAC decoded: {} Hz, {} channels",
                    decoder.sample_rate(),
                    decoder.channels()
                );
                assert!(decoder.sample_rate() >= 32_000);
                // HE-AAC/SBR/PS has a longer initial decoder delay than AAC-LC.
                let samples: Vec<_> = decoder.take(65_536).collect();
                assert_eq!(samples.len(), 65_536);
                assert!(samples.iter().all(|sample| sample.is_finite()));
                assert!(samples.iter().any(|sample| sample.abs() > 0.0001));
            }
        }
    }
}
