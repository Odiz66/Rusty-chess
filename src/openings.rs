use shakmaty::san::San;
use shakmaty::zobrist::Zobrist64;
use shakmaty::{Chess, EnPassantMode, Position};
use std::collections::HashMap;
use std::sync::OnceLock;

const OPENINGS: &str = include_str!("openings.tsv");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opening {
    pub eco: &'static str,
    pub name: &'static str,
}

impl Opening {
    pub fn label(&self) -> String {
        format!("{}, {}", self.name, self.eco)
    }
}

fn key(position: &Chess) -> u64 {
    position.zobrist_hash::<Zobrist64>(EnPassantMode::Legal).0
}

fn play(pgn: &str) -> Option<Chess> {
    let mut position = Chess::default();
    for token in pgn.split_whitespace().filter(|t| !t.contains('.')) {
        let m = token.parse::<San>().ok()?.to_move(&position).ok()?;
        position.play_unchecked(m);
    }
    Some(position)
}

fn table() -> &'static HashMap<u64, Opening> {
    static TABLE: OnceLock<HashMap<u64, Opening>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut table = HashMap::new();
        for row in OPENINGS.lines().skip(1) {
            let mut columns = row.split('\t');
            let (Some(eco), Some(name), Some(pgn)) =
                (columns.next(), columns.next(), columns.next())
            else {
                continue;
            };
            if let Some(position) = play(pgn) {
                table.insert(key(&position), Opening { eco, name });
            }
        }
        table
    })
}

pub fn lookup(position: &Chess) -> Option<Opening> {
    table().get(&key(position)).copied()
}

pub fn name_of<'a>(positions: impl DoubleEndedIterator<Item = &'a Chess>) -> Option<Opening> {
    positions.rev().find_map(lookup)
}

#[cfg(test)]
mod tests {
    use super::*;
    use shakmaty::uci::UciMove;

    fn after(moves: &[&str]) -> Vec<Chess> {
        let mut position = Chess::default();
        let mut seen = vec![position.clone()];
        for m in moves {
            let m = m.parse::<UciMove>().unwrap().to_move(&position).unwrap();
            position.play_unchecked(m);
            seen.push(position.clone());
        }
        seen
    }

    #[test]
    fn knows_the_main_openings() {
        assert!(table().len() > 3000);
        let italian = after(&["e2e4", "e7e5", "g1f3", "b8c6", "f1c4"]);
        let opening = name_of(italian.iter()).unwrap();
        assert_eq!(opening.eco, "C50");
        assert!(opening.name.starts_with("Italian Game"));
        assert_eq!(opening.label(), format!("{}, C50", opening.name));
        let berlin = after(&["e2e4", "e7e5", "g1f3", "b8c6", "f1b5", "g8f6"]);
        assert!(name_of(berlin.iter()).unwrap().name.contains("Berlin"));
    }

    #[test]
    fn keeps_the_last_known_name_after_the_book_ends() {
        let game = after(&["d2d4", "d7d5", "c2c4", "a7a6", "h2h3", "h7h6", "a2a3"]);
        let opening = name_of(game.iter()).unwrap();
        assert!(opening.name.starts_with("Queen's Gambit"));
        assert_eq!(name_of(game[..1].iter()), None);
    }
}
