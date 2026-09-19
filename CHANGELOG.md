# Changelog

## 0.2.6
- Fixed staircase-shaped startup errors and broken terminal input when audio initialization fails by removing duplicate terminal setup before audio initialization.
- Improved audio startup error guidance and documented Arch Linux ALSA diagnostics and routing through PipeWire or PulseAudio.

## 0.2.5
- Replaced duplicate help shortcuts with application information, per-service scrobbling status, and current stream details (format, ICY bitrate, sample rate, channels, and volume).
- Organized the information popup into aligned rows with colored headings and statuses in English and Russian.
- Fixed the clipped homepage link with content-sized layout and PgUp/PgDn scrolling on small terminals.

## 0.2.4
- Added FDK AAC decoding for AAC-LC and HE-AAC/aacPlus streams, including MPEG-2 ADTS.
- Added `stream_format` (MP3 or AAC) and `stream_max_bitrate` (kbps, 0 for unlimited) settings, selecting streams without exceeding the configured limit.
- Discover lower-bitrate alternatives from SomaFM's direct-links pages when the catalog's highest bitrate exceeds the limit.

## 0.2.3
### Features/Changes
- Added optional Last.fm and ListenBrainz scrobbling with multiple ListenBrainz-compatible targets.
- Added structured SomaFM artist/title/album resolution and Last.fm-compatible play-time rules that exclude paused time.
- Documented custom scrobbling thresholds and configuration for multiple ListenBrainz servers.

## 0.2.2
### Bug fixes
- Replaced the Swift-based macOS media-session bridge with native Objective-C bindings, allowing `cargo install somars` to build with Command Line Tools without full Xcode.

## 0.2.1
### Features/Changes
- Added native media controls and playback metadata on Linux (MPRIS), macOS, and Windows.
- Persisted configuration and the last selected station between runs.
- Added explicit locale selection alongside automatic English/Russian locale detection.
- Added playback recovery with bounded retries and exponential backoff.
- Reworked the TUI, event handling, audio pipeline, configuration, and logging architecture.
- Reduced idle rendering and bounded history growth.
- Updated the audio and networking dependency stack.

### Bug fixes
- Fixed play/pause state, playback recovery, UDP port binding, and UDP message handling.
- Fixed ICY metadata parsing when metadata spans multiple network reads.
- Fixed configuration loading, log-level persistence, duplicate key handling, list layout, and history scrolling.
- Fixed help text, missing translations, and shutdown warnings.

## 0.1.3
### Features/Changes
- Added English and Russian localization with system locale detection.
- Added the UDP `toggle` command.
- Changed multi-word UDP commands to use spaces, such as `tune next`.
- Reduced the playback buffer to improve responsiveness.

### Bug fixes
- Fixed locale detection and thread-safety issues in localization.

## 0.1.2
### Features/Changes
- Added separate `--listen` and `--port` options for UDP control.
- Added UDP broadcasting through `--broadcast`.
- Added `tune next`, `tune prev`, `select up`, and `select down` UDP commands.
- Changed Space to toggle playback.

### Bug fixes
- Fixed UDP command handling and unified listener/broadcast port selection.

## 0.1.1
### Features/Changes
- Control player over UDP

## 0.1.0
Initial release

### Features/Changes
- Somafm playback
- Keyboard controls
- Metadata loader
- Logging levels
