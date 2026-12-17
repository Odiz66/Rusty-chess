use crate::engine::{PvLine, Score};
use crate::games::Game;
use shakmaty::fen::Fen;
use shakmaty::san::SanPlus;
use shakmaty::uci::UciMove;
use shakmaty::{Chess, Color, EnPassantMode, Move, Position};

const HISTORY_LIMIT: usize = 600;

pub fn flip(score: Score) -> Score {
    match score {
        Score::Cp(cp) => Score::Cp(-cp),
        Score::Mate(n) => Score::Mate(-n),
    }
}

pub fn for_color(score: Score, scored_for: Color, wanted: Color) -> Score {
    if scored_for == wanted {
        score
    } else {
        flip(score)
    }
}

fn uci_move(position: &Chess, text: &str) -> Option<Move> {
    text.parse::<UciMove>().ok()?.to_move(position).ok()
}

pub fn san_line(position: &Chess, uci: &[String], max: usize) -> String {
    let mut pos = position.clone();
    let mut out = Vec::new();
    for text in uci.iter().take(max) {
        let Some(m) = uci_move(&pos, text) else {
            out.push(text.clone());
            break;
        };
        out.push(SanPlus::from_move_and_play_unchecked(&mut pos, m).to_string());
    }
    out.join(" ")
}

pub fn san_line_numbered(position: &Chess, uci: &[String], max: usize) -> String {
    let mut pos = position.clone();
    let mut out = Vec::new();
    for (i, text) in uci.iter().take(max).enumerate() {
        let number = pos.fullmoves().get();
        match pos.turn() {
            Color::White => out.push(format!("{number}.")),
            Color::Black if i == 0 => out.push(format!("{number}...")),
            Color::Black => {}
        }
        let Some(m) = uci_move(&pos, text) else {
            out.push(text.clone());
            break;
        };
        out.push(SanPlus::from_move_and_play_unchecked(&mut pos, m).to_string());
    }
    out.join(" ")
}

pub fn material(position: &Chess, user: Color) -> i32 {
    let board = position.board();
    let worth = |color: Color| {
        let side = board.by_color(color);
        (board.pawns() & side).count() as i32
            + 3 * ((board.knights() & side).count() + (board.bishops() & side).count()) as i32
            + 5 * (board.rooks() & side).count() as i32
            + 9 * (board.queens() & side).count() as i32
    };
    worth(user) - worth(!user)
}

#[derive(Clone, Debug)]
pub struct Ply {
    pub position: Chess,
    pub eval: Option<Score>,
    pub san: Option<String>,
}

impl Ply {
    pub fn new(position: Chess) -> Ply {
        Ply {
            position,
            eval: None,
            san: None,
        }
    }
}

#[derive(Default)]
pub struct History {
    pub plies: Vec<Ply>,
    pub games: u32,
}

fn same(a: &Chess, b: &Chess) -> bool {
    a.board() == b.board()
        && a.turn() == b.turn()
        && a.castles().castling_rights() == b.castles().castling_rights()
}

impl History {
    pub fn restart(&mut self, position: &Chess) {
        self.plies = vec![Ply::new(position.clone())];
        self.games += 1;
    }

    pub fn moved(&mut self, before: &Chess, moves: &[Move]) {
        if !self.plies.last().is_some_and(|p| same(&p.position, before)) {
            self.restart(before);
        }
        let mut position = before.clone();
        for m in moves {
            let san = SanPlus::from_move_and_play_unchecked(&mut position, *m).to_string();
            self.plies.push(Ply {
                san: Some(san),
                ..Ply::new(position.clone())
            });
        }
        self.trim();
    }

    pub fn jumped(&mut self, position: &Chess) {
        if let Some(earlier) = self.plies.iter().rposition(|p| same(&p.position, position)) {
            self.plies.truncate(earlier + 1);
            return;
        }
        self.plies.push(Ply::new(position.clone()));
        self.games += 1;
        self.trim();
    }

    fn trim(&mut self) {
        if self.plies.len() > HISTORY_LIMIT {
            let extra = self.plies.len() - HISTORY_LIMIT;
            self.plies.drain(..extra);
            if self.plies[0].san.take().is_some() {
                self.games += 1;
            }
        }
    }

    pub fn analysed(&mut self, position: &Chess, line: &PvLine) {
        if let Some(last) = self.plies.last_mut()
            && same(&last.position, position)
        {
            last.eval = Some(for_color(line.score, position.turn(), Color::White));
        }
    }

    pub fn positions(&self) -> impl DoubleEndedIterator<Item = &Chess> {
        self.plies.iter().map(|p| &p.position)
    }

    pub fn moves(&self, last: usize) -> Vec<String> {
        let mut pairs: Vec<String> = Vec::new();
        let mut open = false;
        for ply in &self.plies {
            let Some(san) = &ply.san else {
                open = false;
                continue;
            };
            let number = ply.position.fullmoves().get();
            if ply.position.turn() == Color::Black {
                pairs.push(format!("{number}. {san}"));
                open = true;
            } else {
                match pairs.last_mut() {
                    Some(pair) if open => {
                        pair.push(' ');
                        pair.push_str(san);
                    }
                    _ => pairs.push(format!("{}... {san}", number.saturating_sub(1).max(1))),
                }
                open = false;
            }
        }
        let skip = pairs.len().saturating_sub(last);
        pairs.split_off(skip)
    }

    pub fn game(&self) -> Option<Game> {
        let start = self.plies.iter().rposition(|p| p.san.is_none())?;
        let root = &self.plies[start].position;
        let mut words = Vec::new();
        let mut before = root;
        for ply in &self.plies[start + 1..] {
            let san = ply.san.as_deref()?;
            let number = before.fullmoves().get();
            match before.turn() {
                Color::White => words.push(format!("{number}. {san}")),
                Color::Black if words.is_empty() => words.push(format!("{number}... {san}")),
                Color::Black => words.push(san.to_string()),
            }
            before = &ply.position;
        }
        let last = before;
        let result = if last.is_checkmate() {
            match last.turn() {
                Color::White => "0-1",
                Color::Black => "1-0",
            }
        } else if last.is_stalemate() || last.is_insufficient_material() {
            "1/2-1/2"
        } else {
            "*"
        };
        let standard = same(root, &Chess::default()) && root.fullmoves().get() == 1;
        Some(Game {
            moves: words.join(" "),
            start: (!standard).then(|| Fen::from_position(root, EnPassantMode::Legal).to_string()),
            result,
        })
    }

    pub fn graph(&self, user: Color) -> Vec<f32> {
        let mut last = 0.5;
        self.plies
            .iter()
            .map(|p| {
                if let Some(eval) = p.eval {
                    last = for_color(eval, Color::White, user).win_fraction();
                }
                last
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(score: Score, moves: &[&str]) -> PvLine {
        PvLine {
            multipv: 1,
            depth: 20,
            score,
            moves: moves.iter().map(|m| m.to_string()).collect(),
        }
    }

    fn play(pos: &Chess, uci: &str) -> Move {
        uci_move(pos, uci).unwrap()
    }

    #[test]
    fn the_graph_follows_the_scores_from_your_side() {
        let start = Chess::default();
        let mut history = History::default();
        history.restart(&start);
        history.analysed(&start, &line(Score::Cp(30), &["e2e4"]));
        history.moved(&start, &[play(&start, "a2a3")]);
        let after = history.plies.last().unwrap().position.clone();
        history.analysed(&after, &line(Score::Cp(60), &["e7e5"]));
        let white = history.graph(Color::White);
        assert_eq!(white.len(), 2);
        assert!(white[0] > 0.5 && white[1] < 0.5);
        let black = history.graph(Color::Black);
        assert!(black[0] < 0.5 && black[1] > 0.5);
        assert_eq!(history.positions().count(), 2);
    }

    #[test]
    fn a_takeback_goes_back_in_the_history() {
        let start = Chess::default();
        let mut history = History::default();
        history.restart(&start);
        history.analysed(&start, &line(Score::Cp(30), &["e2e4"]));
        history.moved(&start, &[play(&start, "a2a3")]);
        let after = history.plies.last().unwrap().position.clone();
        history.jumped(&start);
        assert_eq!(history.plies.len(), 1);
        assert!(history.plies[0].eval.is_some());
        history.jumped(&after);
        assert_eq!(history.plies.len(), 2);
    }

    #[test]
    fn the_move_list_pairs_white_and_black() {
        let start = Chess::default();
        let mut history = History::default();
        history.restart(&start);
        let mut position = start.clone();
        let mut moves = Vec::new();
        for uci in ["e2e4", "e7e5", "g1f3", "b8c6", "f1b5"] {
            let m = play(&position, uci);
            position.play_unchecked(m);
            moves.push(m);
        }
        history.moved(&start, &moves);
        assert_eq!(history.moves(10), vec!["1. e4 e5", "2. Nf3 Nc6", "3. Bb5"]);
        assert_eq!(history.moves(1), vec!["3. Bb5"]);
        let mut after = position.clone();
        let reply = play(&after, "a7a6");
        after.play_unchecked(reply);
        let mut resumed = History::default();
        resumed.restart(&position);
        resumed.moved(&position, &[reply]);
        assert_eq!(resumed.moves(10), vec!["3... a6"]);
    }

    #[test]
    fn the_game_as_pgn_moves() {
        let start = Chess::default();
        let mut history = History::default();
        assert_eq!(history.game(), None);
        history.restart(&start);
        let mut position = start.clone();
        let mut moves = Vec::new();
        for uci in ["e2e4", "e7e5", "d1h5", "b8c6", "f1c4", "g8f6", "h5f7"] {
            let m = play(&position, uci);
            position.play_unchecked(m);
            moves.push(m);
        }
        history.moved(&start, &moves);
        let game = history.game().unwrap();
        assert_eq!(game.moves, "1. e4 e5 2. Qh5 Nc6 3. Bc4 Nf6 4. Qxf7#");
        assert_eq!(game.result, "1-0");
        assert_eq!(game.start, None);
        let mut middle = History::default();
        let mut after_e4 = start.clone();
        after_e4.play_unchecked(play(&start, "e2e4"));
        middle.restart(&after_e4);
        middle.moved(&after_e4, &[play(&after_e4, "c7c5")]);
        let game = middle.game().unwrap();
        assert_eq!(game.moves, "1... c5");
        assert_eq!(game.result, "*");
        assert!(
            game.start
                .unwrap()
                .starts_with("rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq")
        );
    }

    #[test]
    fn lines_and_scores() {
        let start = Chess::default();
        let line = ["e2e4", "e7e5", "d1h5", "b8c6", "f1c4", "g8f6", "h5f7"].map(String::from);
        assert_eq!(san_line(&start, &line, 7), "e4 e5 Qh5 Nc6 Bc4 Nf6 Qxf7#");
        assert_eq!(san_line(&start, &line, 2), "e4 e5");
        assert_eq!(flip(Score::Mate(3)), Score::Mate(-3));
        assert_eq!(
            for_color(Score::Cp(50), Color::Black, Color::White),
            Score::Cp(-50)
        );
    }

    #[test]
    fn numbered_lines_material_and_long_games() {
        let start = Chess::default();
        let uci: Vec<String> = ["e2e4", "e7e5", "g1f3"]
            .iter()
            .map(|m| m.to_string())
            .collect();
        assert_eq!(san_line_numbered(&start, &uci, 8), "1. e4 e5 2. Nf3");
        let mut after = start.clone();
        after.play_unchecked(play(&start, "e2e4"));
        let reply: Vec<String> = ["c7c5", "g1f3"].iter().map(|m| m.to_string()).collect();
        assert_eq!(san_line_numbered(&after, &reply, 8), "1... c5 2. Nf3");
        assert_eq!(material(&start, Color::White), 0);
        let fen: shakmaty::fen::Fen = "4k3/8/8/8/8/8/PP6/R3K3 w - - 0 1".parse().unwrap();
        let up: Chess = fen.into_position(shakmaty::CastlingMode::Standard).unwrap();
        assert_eq!(material(&up, Color::White), 7);
        assert_eq!(material(&up, Color::Black), -7);
        let mut history = History::default();
        history.restart(&start);
        let games = history.games;
        let mut position = start.clone();
        let shuffle = ["g1f3", "g8f6", "f3g1", "f6g8"];
        for i in 0..HISTORY_LIMIT + 10 {
            let m = play(&position, shuffle[i % 4]);
            history.moved(&position, &[m]);
            position.play_unchecked(m);
        }
        assert_eq!(history.plies.len(), HISTORY_LIMIT);
        assert!(history.games > games);
        let game = history.game().expect("a long game can still be copied");
        assert!(game.start.is_some());
        assert!(!game.moves.is_empty());
    }
}
