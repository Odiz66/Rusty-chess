use crate::openings::Opening;
use shakmaty::Color;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Game {
    pub moves: String,
    pub start: Option<String>,
    pub result: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stamp {
    pub date: String,
    pub file: String,
}

pub fn games_dir() -> PathBuf {
    dirs::document_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(std::env::temp_dir)
        .join("Rusty-chess games")
}

fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

pub fn stamp(seconds: u64) -> Stamp {
    let (year, month, day) = civil((seconds / 86_400) as i64);
    let rest = seconds % 86_400;
    let (h, m, s) = (rest / 3600, rest / 60 % 60, rest % 60);
    Stamp {
        date: format!("{year:04}.{month:02}.{day:02}"),
        file: format!("{year:04}-{month:02}-{day:02} {h:02}-{m:02}-{s:02}"),
    }
}

pub fn now() -> Stamp {
    stamp(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs()),
    )
}

fn tag(name: &str, value: &str) -> String {
    format!(
        "[{name} \"{}\"]\n",
        value.replace('\\', "").replace('"', "'")
    )
}

pub fn pgn(game: &Game, user: Color, date: &str, opening: Option<Opening>) -> String {
    let (white, black) = match user {
        Color::White => ("You", "Opponent"),
        Color::Black => ("Opponent", "You"),
    };
    let mut text = String::new();
    text.push_str(&tag("Event", "Rusty-chess game"));
    text.push_str(&tag("Site", "?"));
    text.push_str(&tag("Date", date));
    text.push_str(&tag("White", white));
    text.push_str(&tag("Black", black));
    text.push_str(&tag("Result", game.result));
    if let Some(opening) = opening {
        text.push_str(&tag("ECO", opening.eco));
        text.push_str(&tag("Opening", opening.name));
    }
    if let Some(fen) = &game.start {
        text.push_str(&tag("SetUp", "1"));
        text.push_str(&tag("FEN", fen));
    }
    text.push('\n');
    if game.moves.is_empty() {
        text.push_str(game.result);
    } else {
        text.push_str(&format!("{} {}", game.moves, game.result));
    }
    text.push('\n');
    text
}

pub fn lichess_url(game: Option<&Game>, fen: &str, user: Color) -> String {
    let side = match user {
        Color::White => "",
        Color::Black => "?color=black",
    };
    match game {
        Some(game) if game.start.is_none() && !game.moves.is_empty() => format!(
            "https://lichess.org/analysis/pgn/{}{side}",
            game.moves.replace(' ', "_").replace('#', "%23")
        ),
        _ => format!(
            "https://lichess.org/analysis/{}{side}",
            fen.replace(' ', "_")
        ),
    }
}

fn quiet(program: &str) -> Command {
    let mut command = Command::new(program);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

pub fn copy(text: &str) -> bool {
    quiet("wl-copy")
        .arg(text)
        .status()
        .is_ok_and(|s| s.success())
}

pub fn open(target: &str) -> bool {
    match quiet("xdg-open").arg(target).process_group(0).spawn() {
        Ok(mut child) => {
            std::thread::spawn(move || child.wait());
            true
        }
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_from_seconds() {
        assert_eq!(stamp(0).date, "1970.01.01");
        assert_eq!(stamp(0).file, "1970-01-01 00-00-00");
        let s = stamp(1_797_458_107);
        assert_eq!(s.date, "2026.12.16");
        assert_eq!(s.file, "2026-12-16 21-55-07");
        assert_eq!(stamp(951_782_400).date, "2000.02.29");
    }

    #[test]
    fn writes_a_pgn_with_headers() {
        let game = Game {
            moves: "1. e4 e5 2. Qh5 Nc6 3. Bc4 Nf6 4. Qxf7#".to_string(),
            start: None,
            result: "1-0",
        };
        let opening = Opening {
            eco: "C20",
            name: "King's Pawn Game",
        };
        let text = pgn(&game, Color::Black, "2026.12.16", Some(opening));
        assert!(text.starts_with("[Event \"Rusty-chess game\"]\n"));
        assert!(text.contains("[White \"Opponent\"]\n[Black \"You\"]\n"));
        assert!(text.contains("[Opening \"King's Pawn Game\"]"));
        assert!(text.ends_with("4. Qxf7# 1-0\n"));
        assert!(!text.contains("[FEN"));
        let url = lichess_url(Some(&game), "x", Color::White);
        assert_eq!(
            url,
            "https://lichess.org/analysis/pgn/1._e4_e5_2._Qh5_Nc6_3._Bc4_Nf6_4._Qxf7%23"
        );
    }

    #[test]
    fn positions_that_did_not_start_from_the_beginning() {
        let fen = "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1";
        let game = Game {
            moves: "1. e4".to_string(),
            start: Some(fen.to_string()),
            result: "*",
        };
        let text = pgn(&game, Color::White, "2026.12.16", None);
        assert!(text.contains("[SetUp \"1\"]\n[FEN \"4k3/8/8/8/8/8/4P3/4K3 w - - 0 1\"]\n"));
        assert_eq!(
            lichess_url(Some(&game), "4k3/8/8/8/4P3/8/8/4K3 b - - 0 1", Color::Black),
            "https://lichess.org/analysis/4k3/8/8/8/4P3/8/8/4K3_b_-_-_0_1?color=black"
        );
        assert!(lichess_url(None, fen, Color::White).ends_with("4K3_w_-_-_0_1"));
        assert!(games_dir().ends_with("Rusty-chess games"));
    }
}
