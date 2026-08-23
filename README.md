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
audio_prefetch_seconds = 20
audio_startup_prefetch_seconds = 3
audio_buffer_size_bytes = 8388608
audio_output_buffer_frames = 4096
```

`last_station` is added after a station has been played. Command-line options override corresponding config values for the current run.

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
- `?` or `/` - Open help
- `Esc` - Close help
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

If audio initialization fails, verify that an output device is available and not busy, and that the ALSA development files above are installed. For repeated underruns, try increasing `audio_output_buffer_frames` in the config, for example from `4096` to `8192`.

## License
MIT License

---

**Note:** This project is not affiliated with SomaFM. Please support SomaFM at [somafm.com](https://somafm.com).
