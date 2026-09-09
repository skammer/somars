//! Help popup component
//!
//! Displays application information, scrobbling setup and live stream details.

use crate::{action::Action, components, i18n::t};

use color_eyre::eyre::Result;
use components::Component;
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Padding, Paragraph},
    Frame,
};
use tokio::sync::mpsc::UnboundedSender;

/// Help popup component
pub struct Help {
    /// Whether the help popup is visible
    visible: bool,
    services: Vec<String>,
    station: Option<crate::station::Station>,
    playback_state: crate::PlaybackState,
    volume: f32,
    details: Option<Action>,
    scroll: u16,
    /// Action sender
    action_tx: Option<UnboundedSender<Action>>,
}

impl Help {
    /// Create a new help component
    pub fn new() -> Self {
        Self {
            visible: false,
            services: Vec::new(),
            station: None,
            playback_state: crate::PlaybackState::Stopped,
            volume: 1.0,
            details: None,
            scroll: 0,
            action_tx: None,
        }
    }

    /// Show the help popup
    pub fn show(&mut self) {
        self.visible = true;
    }

    /// Hide the help popup
    #[allow(dead_code)]
    pub fn hide(&mut self) {
        self.visible = false;
    }

    /// Check if the help is visible
    #[allow(dead_code)]
    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn with_services(services: Vec<String>) -> Self {
        Self {
            services,
            ..Self::new()
        }
    }

    fn build_help_text(&self, width: usize) -> Vec<Line<'static>> {
        let heading = Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD);
        let muted = Style::default().fg(Color::DarkGray);
        let value = Style::default().fg(Color::White);
        let mut lines = Vec::new();
        for line in textwrap::wrap("somars - A rusty soma.fm player", width) {
            lines.push(Line::styled(
                line.into_owned(),
                value.add_modifier(Modifier::BOLD),
            ));
        }
        for line in textwrap::wrap(env!("CARGO_PKG_HOMEPAGE"), width) {
            lines.push(Line::styled(
                line.into_owned(),
                Style::default().fg(Color::Cyan),
            ));
        }
        lines.extend([Line::from(""), Line::styled(t("about-scrobbling"), heading)]);
        for name in ["Last.fm", "ListenBrainz"] {
            let services: Vec<_> = self
                .services
                .iter()
                .filter(|service| {
                    service.as_str() == name || service.starts_with(&format!("{name} ("))
                })
                .collect();
            if services.is_empty() {
                Self::push_row(&mut lines, name, &t("about-disabled"), muted, width);
            } else {
                for service in services {
                    Self::push_row(
                        &mut lines,
                        name,
                        &t("about-configured"),
                        Style::default().fg(Color::Green),
                        width,
                    );
                    if let Some((_, url)) = service.split_once(" (") {
                        Self::push_row(
                            &mut lines,
                            "URL",
                            url.strip_suffix(')').unwrap_or(url),
                            muted,
                            width,
                        );
                    }
                }
            }
        }
        lines.extend([Line::from(""), Line::styled(t("about-stream"), heading)]);
        let (state, color) = match self.playback_state {
            crate::PlaybackState::Playing => ("playing", Color::Green),
            crate::PlaybackState::Paused => ("paused", Color::Yellow),
            crate::PlaybackState::Stopped => ("stopped", Color::DarkGray),
        };
        Self::push_row(
            &mut lines,
            &t("about-status"),
            &t(state),
            Style::default().fg(color),
            width,
        );
        if let Some(station) = &self.station {
            Self::push_row(
                &mut lines,
                &t("about-station"),
                &station.title,
                value.add_modifier(Modifier::BOLD),
                width,
            );
            if !matches!(self.playback_state, crate::PlaybackState::Stopped) {
                if let Some(Action::StreamDetails {
                    url,
                    format,
                    bitrate,
                    sample_rate,
                    channels,
                }) = &self.details
                {
                    if url == &station.url {
                        Self::push_row(&mut lines, &t("about-format"), format, value, width);
                        let bitrate = bitrate
                            .map(|v| format!("{v} kbps"))
                            .unwrap_or_else(|| t("about-unknown-bitrate"));
                        Self::push_row(&mut lines, &t("about-bitrate"), &bitrate, value, width);
                        Self::push_row(
                            &mut lines,
                            &t("about-audio"),
                            &format!("{sample_rate} Hz · {channels} {}", t("about-channels")),
                            value,
                            width,
                        );
                    }
                }
                Self::push_row(&mut lines, "URL", &station.url, muted, width);
            }
        }
        Self::push_row(
            &mut lines,
            &t("volume"),
            &format!("{:.0}%", self.volume * 100.0),
            value,
            width,
        );
        lines
    }

    /// Wrap values independently so continuation lines retain the data column.
    fn push_row(
        lines: &mut Vec<Line<'static>>,
        label: &str,
        value: &str,
        style: Style,
        width: usize,
    ) {
        let label_style = Style::default().fg(Color::Gray);
        let label_width = 12;
        if width <= label_width + 4 || label.chars().count() > label_width {
            for line in textwrap::wrap(label, width) {
                lines.push(Line::styled(line.into_owned(), label_style));
            }
            for line in textwrap::wrap(value, width) {
                lines.push(Line::styled(line.into_owned(), style));
            }
            return;
        }
        for (index, line) in textwrap::wrap(value, width - label_width - 2)
            .into_iter()
            .enumerate()
        {
            let label = if index == 0 { label } else { "" };
            lines.push(Line::from(vec![
                Span::styled(format!("{label:label_width$}  "), label_style),
                Span::styled(line.into_owned(), style),
            ]));
        }
    }
}

impl Component for Help {
    fn register_action_handler(&mut self, tx: UnboundedSender<Action>) -> Result<()> {
        self.action_tx = Some(tx);
        Ok(())
    }

    fn handle_key_event(&mut self, key: KeyEvent) -> Result<Option<Action>> {
        match key.code {
            KeyCode::PageDown if self.visible => {
                self.scroll = self.scroll.saturating_add(5);
                Ok(None)
            }
            KeyCode::PageUp if self.visible => {
                self.scroll = self.scroll.saturating_sub(5);
                Ok(None)
            }
            KeyCode::Char('?') | KeyCode::Char('/') => {
                // Toggle help visibility
                // Note: / is often the same key as ? without shift
                Ok(Some(Action::ToggleHelp))
            }
            KeyCode::Esc => {
                // Close help if visible
                if self.visible {
                    self.visible = false;
                }
                Ok(None)
            }
            _ => Ok(None),
        }
    }

    fn update(&mut self, action: Action) -> Result<Option<Action>> {
        match action {
            Action::SetSelectedStation(station) => {
                self.station = station;
            }
            Action::SetPlaybackState(state) => {
                if matches!(state, crate::PlaybackState::Stopped)
                    && !matches!(self.playback_state, crate::PlaybackState::Stopped)
                {
                    self.details = None;
                }
                self.playback_state = state;
            }
            Action::SetVolume(volume) => {
                self.volume = volume;
            }
            Action::StreamDetails { .. } => {
                self.details = Some(action);
            }
            Action::ToggleHelp => {
                // Always show the help when ToggleHelp is received
                // This avoids the toggle race condition
                if !self.visible {
                    self.visible = true;
                }
            }
            Action::Help => {
                self.show();
            }
            _ => {}
        }
        Ok(None)
    }

    fn draw(&mut self, frame: &mut Frame, area: Rect) -> Result<()> {
        if !self.visible {
            return Ok(());
        }

        let width = area.width.min(86);
        let content_width = width.saturating_sub(4).max(1) as usize;
        let lines = self.build_help_text(content_width);
        let height = area.height.min(lines.len().saturating_add(2) as u16);
        let popup_area = Rect::new(
            area.x + area.width.saturating_sub(width) / 2,
            area.y + area.height.saturating_sub(height) / 2,
            width,
            height,
        );
        let max_scroll = lines
            .len()
            .saturating_sub(height.saturating_sub(2) as usize) as u16;
        self.scroll = self.scroll.min(max_scroll);
        let footer = if max_scroll > 0 {
            t("about-scroll")
        } else {
            format!("v{}", env!("CARGO_PKG_VERSION"))
        };
        let help_widget = Paragraph::new(lines).scroll((self.scroll, 0)).block(
            Block::default()
                .title(t("help-title"))
                .title_bottom(
                    Line::styled(footer, Style::default().fg(Color::Gray)).right_aligned(),
                )
                .borders(Borders::ALL)
                .border_type(BorderType::Double)
                .padding(Padding::new(1, 1, 0, 0)),
        );

        frame.render_widget(ratatui::widgets::Clear, popup_area);
        frame.render_widget(help_widget, popup_area);
        Ok(())
    }
}

impl Default for Help {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{backend::TestBackend, Terminal};

    fn render(help: &mut Help, width: u16, height: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal
            .draw(|frame| help.draw(frame, frame.area()).unwrap())
            .unwrap();
        terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect()
    }

    #[test]
    fn about_popup_layout_and_live_state() {
        for locale in ["en", "ru"] {
            crate::i18n::init(Some(locale.into()));
            let mut help = Help::with_services(vec!["Last.fm".into(), "ListenBrainz".into()]);
            help.show();
            let station = crate::station::Station {
                id: "groovesalad".into(),
                title: "Groove Salad".into(),
                description: String::new(),
                dj: String::new(),
                genre: String::new(),
                url: "https://ice1.somafm.com/groovesalad-128-aac".into(),
                image: String::new(),
                last_playing: String::new(),
            };
            help.update(Action::SetSelectedStation(Some(station.clone())))
                .unwrap();
            help.update(Action::StreamDetails {
                url: station.url.clone(),
                format: "AAC".into(),
                bitrate: Some(128),
                sample_rate: 44100,
                channels: 2,
            })
            .unwrap();
            // A render during startup must preserve details until playback begins.
            help.update(Action::SetPlaybackState(crate::PlaybackState::Stopped))
                .unwrap();
            help.update(Action::SetPlaybackState(crate::PlaybackState::Playing))
                .unwrap();
            for (width, height) in [(100, 30), (80, 24), (60, 20)] {
                let text = render(&mut help, width, height);
                assert!(text.contains("somars - A rusty soma.fm player"));
                assert!(text.contains(env!("CARGO_PKG_HOMEPAGE")));
                assert!(text.contains("Last.fm"));
                assert!(text.contains("ListenBrainz"));
                assert!(text.contains("128 kbps"));
                assert!(text.contains("44100 Hz"));
                assert!(!text.contains("--log-level"));
                assert_eq!(help.scroll, 0);
            }
            render(&mut help, 40, 8);
            help.handle_key_event(KeyEvent::new(
                KeyCode::PageDown,
                crossterm::event::KeyModifiers::NONE,
            ))
            .unwrap();
            let text = render(&mut help, 40, 8);
            assert!(help.scroll > 0);
            assert!(text.contains("PgUp/PgDn"));
            help.scroll = 0;
            help.update(Action::SetPlaybackState(crate::PlaybackState::Paused))
                .unwrap();
            assert!(render(&mut help, 80, 24).contains("128 kbps"));
            let mut other = station.clone();
            other.url = "https://ice1.somafm.com/dronezone-128-mp3".into();
            help.update(Action::SetSelectedStation(Some(other)))
                .unwrap();
            assert!(!render(&mut help, 80, 24).contains("128 kbps"));
            help.update(Action::SetPlaybackState(crate::PlaybackState::Stopped))
                .unwrap();
            assert!(help.details.is_none());
            help.services.clear();
            assert!(render(&mut help, 80, 24).contains(&t("about-disabled")));
        }
    }
}
