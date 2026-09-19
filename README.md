# somars - A Terminal-Based SomaFM Player

![somars screenshot](screenshot.png)

A Rust implementation of a SomaFM internet radio player with TUI interface and UDP control.

## Features
- Terminal User Interface (TUI) with station browser
- MP3 stream playback
- Volume control
- Playback history tracking
- UDP remote control interface
- Persistent volume, station, logging, UDP, and audio settings
- Automatic playback recovery
- Native desktop media integration (Linux MPRIS, macOS Now Playing, Windows SMTC)
- Optional Last.fm and ListenBrainz scrobbling
- Cross-platform support (Linux/macOS/Windows)

## Installation

```bash
cargo install somars --locked
```

On Debian/Ubuntu, install the ALSA development files required for audio output:

```bash
sudo apt-get install pkg-config libasound2-dev
```

## Usage

```bash
somars [OPTIONS]
```

### Command-line options

- `--log-level <1|2>` - Log verbosity (1=minimal, 2=verbose)
- `-s, --station <ID>` - Auto-play station on startup (e.g. `groovesalad`)
- `-l, --listen` - Enable the UDP control listener
- `-p, --port <NUM>` - Set the UDP listener/broadcast port [default: 8069]
- `-b, --broadcast <MSG>` - Broadcast a UDP command and exit
- `-L, --locale <LOCALE>` - Set locale (`en` or `ru`) [default: system locale]
- `--print-config-path` - Print the default config path and exit
- `--config <PATH>` - Load and save an alternative config file
- `-h, --help` - Print help
- `-V, --version` - Print version

## Configuration

The config file is created after a clean exit. Find its default location with:

```bash
somars --print-config-path
```

Default configuration:

```toml
volume = 1.0
log_level = 1
udp_port = 8069
udp_enabled = false
stream_format = "mp3"
stream_max_bitrate = 0
audio_prefetch_seconds = 20
audio_startup_prefetch_seconds = 3
audio_buffer_size_bytes = 8388608
audio_output_buffer_frames = 4096
```

`last_station` is added after a station has been played. Command-line options override corresponding config values for the current run.

`stream_format` selects `"mp3"` or `"aac"` (AAC-LC or HE-AAC/aacPlus). `stream_max_bitrate` is the maximum nominal bitrate in kbps; `0` means unlimited. Restart after changing these settings. Somars selects the highest available bitrate within the limit in the requested format, including lower-rate streams advertised on SomaFM's direct-links pages. It does not switch formats or exceed the limit when no matching stream is available; the station remains listed and reports an error when played.

For example, `stream_format = "mp3"` with `stream_max_bitrate = 256` permits MP3 256 or lower, excluding MP3 320. Use `stream_format = "aac"` with `stream_max_bitrate = 128` for AAC up to 128 kbps; limits of 64 or 32 select the corresponding HE-AAC streams when available. Rates are read from resolved stream URLs, not playlist filenames or fixed quality presets. This is a stream selection limit, not a network traffic shaper or transcoder.

AAC uses the bundled FDK AAC decoder for MPEG-2/MPEG-4 ADTS, including HE-AAC SBR/PS. Building from source requires a C++ compiler in addition to the existing platform dependencies. The Rust bindings are MIT-licensed; bundled libfdk-aac has its own license.

### Scrobbling

Scrobbling is opt-in. Add either service to the same config file:

```toml
lastfm-key = "Last.fm API key"
lastfm-secret = "Last.fm API secret"

listenbrainz-token = "ListenBrainz user token"
```

On first interactive startup with Last.fm enabled, `somars` asks for the Last.fm username and password, exchanges them for a long-lived session key, and saves it as `lastfm-session` beside the config file with user-only permissions. Alternatively set `lastfm-session-key` in the config or `LASTFM_SESSION_KEY` in the environment.

#### Multiple ListenBrainz servers

To send listens to multiple ListenBrainz-compatible servers, add one `[[listenbrainz]]` block per server to `config.toml`. For example, to use ListenBrainz and a self-hosted instance:

```toml
[[listenbrainz]]
url = "https://api.listenbrainz.org"
token = "ListenBrainz user token"

[[listenbrainz]]
url = "https://music.example.com"
token = "Self-hosted instance user token"
```

Replace `https://music.example.com` with your instance's API base URL and each token with the user token issued by that server, then restart `somars`. The `/1/` API suffix is added automatically if omitted. Add more `[[listenbrainz]]` blocks for additional servers.

Now-playing updates and scrobbles are sent to every successfully initialized server. All servers share the same `min-play-time` threshold. Keep top-level settings, including `min-play-time` and Last.fm credentials, before the first `[[listenbrainz]]` block.

When any `[[listenbrainz]]` blocks are present, both the shorthand `listenbrainz-token` and the `LISTENBRAINZ_TOKEN` environment variable are ignored; each block must contain its own `token`. Without these blocks, `LISTENBRAINZ_TOKEN` overrides `listenbrainz-token`. `LASTFM_KEY` and `LASTFM_SECRET` override their matching config values in either configuration.

#### Scrobbling threshold (`min-play-time`)

`min-play-time` sets how many seconds of a track you must listen to before it qualifies for scrobbling. It applies to all configured Last.fm and ListenBrainz services. Paused time does not count.

By default, this optional setting is **unset**, and `somars` uses the Last.fm rule:

- Known track duration: half the duration or 240 seconds, whichever is shorter.
- Unknown track duration: 240 seconds. Radio streams do not publish duration, so `somars` derives completed-track duration from SomaFM's structured song feed when the next track arrives.
- Tracks with a known duration of 30 seconds or less are excluded, even with a custom threshold.

To use a fixed 60-second threshold, add this at the top level of `config.toml`, before any table headers such as `[[listenbrainz]]`:

```toml
min-play-time = 60
```

Replace `60` with the desired number of seconds and restart `somars`. This replaces the default timing rule, including for tracks whose duration is unknown. Remove the setting to restore the default behavior.

Artist, title, album, and broadcast start time come from `https://somafm.com/songs/<station-id>.json`. The ICY `Artist - Title` string is used only as a fallback; metadata without both artist and title is ignored.

## UDP Command Interface

The default port is 8069. `--port` overrides it for both listening and broadcasting.
The listener binds to all network interfaces and has no authentication; only enable it on a trusted network or restrict access with a firewall.

### Supported commands

```
play          - Start/resume playback
stop          - Stop playback
volume up     - Increase volume by 5 percentage points
volume down   - Decrease volume by 5 percentage points
volume <N>    - Set volume (0.0-2.0)
tune <ID>     - Switch to station by ID
tune next     - Switch to next station (wraps around)
tune prev     - Switch to previous station (wraps around)
select up     - Move selection up in station list
select down   - Move selection down in station list
toggle        - Toggle between play and stop
toggle pause  - Toggle pause/resume
seq <N> <CMD> - Send a command with UDP ack; replies with "ok <N>"
```

### Control via netcat

```bash
# Send play command (default port 8069)
echo "play" | nc -u -w0 localhost 8069

# Send to custom port
echo "volume 0.5" | nc -u -w0 localhost 9070
```

### Broadcast command

```bash
# Broadcast stop command to all instances on default port
somars --broadcast "stop"

# Broadcast to custom port
somars --port 9070 --broadcast "tune groovesalad"

# Using socat with broadcast
echo "tune groovesalad" | socat -u - udp-datagram:255.255.255.255:8069,reuseport,broadcast
```

## Key Controls
- `↑/↓` - Navigate stations
- `Enter` - Play selected station
- `Space` - Toggle pause/play
- `+/-` - Adjust volume
- `?` or `/` - Open app information, scrobbling setup and current stream stats
- `Esc` - Close app information (PgUp/PgDn scroll on small terminals)
- `q` - Quit

## Desktop media controls

While `somars` is running, native desktop media controls can control playback
and station navigation. Current station and ICY track metadata are published to
Linux MPRIS, macOS Now Playing, and Windows System Media Transport Controls.

![somars macOS media controls](screenshot-mac-controls.png)

On Linux, `playerctl` is also supported:

```bash
playerctl --player=somars play-pause
playerctl --player=somars next
playerctl --player=somars metadata
```


## Linux audio troubleshooting

On Linux, somars opens the default ALSA output. A successful build followed by
`pcm_dmix ... unable to open slave` means ALSA could not open the configured
output device. Installing `alsa-utils` provides diagnostic tools; it does not
configure audio routing for somars.

On Arch Linux, first check the available devices and test the default output
(the last command plays a test sound; lower your volume first):

```bash
aplay -l
aplay -L
speaker-test -D default -c 2 -l 1
```

If you already use **PipeWire**, install `pipewire-alsa` to route ALSA clients
through it, and check your user services:

```bash
sudo pacman -S pipewire-alsa
systemctl --user status pipewire wireplumber
wpctl status
```

If you use **PulseAudio** instead, install `pulseaudio-alsa`. Choose the bridge
matching your existing audio server. Custom `~/.asoundrc` or `/etc/asound.conf`
settings can override the default device; check them if the default output
still fails. For a direct ALSA setup, check device selection, permissions,
and whether another process holds the device.

See ArchWiki: [PipeWire ALSA clients](https://wiki.archlinux.org/title/PipeWire#ALSA_clients),
[PulseAudio ALSA configuration](https://wiki.archlinux.org/title/PulseAudio#ALSA),
and [ALSA troubleshooting](https://wiki.archlinux.org/title/Advanced_Linux_Sound_Architecture/Troubleshooting).

If somars exits with staircase-shaped error text, run `stty sane`
to restore normal terminal input and line breaks. This is a separate terminal
cleanup bug, not evidence of a failed installation.

For repeated underruns after audio starts, try increasing
`audio_output_buffer_frames` in the config, for example from `4096` to `8192`.

## License
MIT License

---

**Note:** This project is not affiliated with SomaFM. Please support SomaFM at [somafm.com](https://somafm.com).
