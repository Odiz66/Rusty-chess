use std::io::ErrorKind;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

const POLL_EVERY: Duration = Duration::from_secs(1);

const MISSING_POLL_EVERY: Duration = Duration::from_secs(10);

const AFTER_KEY: Duration = Duration::from_millis(250);

const FORMAT: &str =
    "{{status}}\t{{title}}\t{{artist}}\t{{position}}\t{{mpris:length}}\t{{playerName}}";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MediaState {
    Missing,
    #[default]
    Nothing,
    Playing,
    Paused,
    Stopped,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Media {
    pub state: MediaState,
    pub title: String,
    pub artist: String,
    pub position_s: Option<u32>,
    pub length_s: Option<u32>,
    pub player: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaKey {
    Previous,
    PlayPause,
    Next,
}

impl MediaKey {
    fn verb(self) -> &'static str {
        match self {
            MediaKey::Previous => "previous",
            MediaKey::PlayPause => "play-pause",
            MediaKey::Next => "next",
        }
    }
}

fn microseconds(text: Option<&&str>) -> Option<u32> {
    let us: u64 = text?.trim().parse().ok()?;
    Some((us / 1_000_000) as u32)
}

pub fn parse(line: &str) -> Media {
    let fields: Vec<&str> = line.trim_end_matches(['\n', '\r']).split('\t').collect();
    let state = match fields.first().map(|s| s.trim()) {
        Some("Playing") => MediaState::Playing,
        Some("Paused") => MediaState::Paused,
        Some("Stopped") => MediaState::Stopped,
        _ => MediaState::Nothing,
    };
    let text = |i: usize| {
        fields
            .get(i)
            .map_or(String::new(), |s| s.trim().to_string())
    };
    Media {
        state,
        title: text(1),
        artist: text(2),
        position_s: microseconds(fields.get(3)),
        length_s: microseconds(fields.get(4)).filter(|s| *s > 0),
        player: text(5),
    }
}

pub fn clock(seconds: u32) -> String {
    if seconds >= 3600 {
        format!(
            "{}:{:02}:{:02}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        )
    } else {
        format!("{}:{:02}", seconds / 60, seconds % 60)
    }
}

fn read() -> Media {
    let output = Command::new("playerctl")
        .args(["metadata", "--format", FORMAT])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    match output {
        Err(e) if e.kind() == ErrorKind::NotFound => Media {
            state: MediaState::Missing,
            ..Media::default()
        },
        Ok(output) if output.status.success() => parse(
            String::from_utf8_lossy(&output.stdout)
                .lines()
                .next()
                .unwrap_or(""),
        ),
        _ => Media::default(),
    }
}

fn press(key: MediaKey) {
    Command::new("playerctl")
        .arg(key.verb())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .ok();
}

pub struct MediaControl {
    keys: mpsc::Sender<MediaKey>,
    active: Arc<AtomicBool>,
}

impl MediaControl {
    pub fn press(&self, key: MediaKey) {
        self.keys.send(key).ok();
    }

    pub fn set_active(&self, active: bool) {
        self.active.store(active, Ordering::Relaxed);
    }
}

pub fn watch(active: bool, on_change: impl Fn(Media) + Send + 'static) -> MediaControl {
    let (keys, rx) = mpsc::channel::<MediaKey>();
    let flag = Arc::new(AtomicBool::new(active));
    let running = flag.clone();
    thread::Builder::new()
        .name("media".into())
        .spawn(move || {
            let mut last: Option<Media> = None;
            loop {
                let mut wait = POLL_EVERY;
                if running.load(Ordering::Relaxed) {
                    let media = read();
                    if media.state == MediaState::Missing {
                        wait = MISSING_POLL_EVERY;
                    }
                    if last.as_ref() != Some(&media) {
                        on_change(media.clone());
                        last = Some(media);
                    }
                }
                match rx.recv_timeout(wait) {
                    Ok(key) => {
                        press(key);
                        thread::sleep(AFTER_KEY);
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
        })
        .ok();
    MediaControl { keys, active: flag }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_playerctl_prints() {
        let media = parse("Playing\tNight Drive\tLo-fi Girl\t84000000\t221000000\tspotify\n");
        assert_eq!(media.state, MediaState::Playing);
        assert_eq!(media.title, "Night Drive");
        assert_eq!(media.artist, "Lo-fi Girl");
        assert_eq!(media.position_s, Some(84));
        assert_eq!(media.length_s, Some(221));
        assert_eq!(media.player, "spotify");
        let paused = parse("Paused\tA song\t\t\t0\tfirefox");
        assert_eq!(paused.state, MediaState::Paused);
        assert_eq!(paused.artist, "");
        assert_eq!(paused.position_s, None);
        assert_eq!(paused.length_s, None);
        assert_eq!(parse("").state, MediaState::Nothing);
        assert_eq!(parse("Stopped").title, "");
    }

    #[test]
    fn shows_times_like_a_player() {
        assert_eq!(clock(0), "0:00");
        assert_eq!(clock(84), "1:24");
        assert_eq!(clock(3725), "1:02:05");
    }
}
