use crate::engine::{PvLine, Score};
use shakmaty::san::SanPlus;
use shakmaty::uci::UciMove;
use shakmaty::{Board, CastlingMode, Chess, Color, Move, Position};

const HISTORY_LIMIT: usize = 600;

const THREAT_GAIN: f32 = 0.15;

const LINE_PLIES: usize = 5;

const MATERIAL_PLIES: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    Best,
    Excellent,
    Good,
    Inaccuracy,
    Mistake,
    Blunder,
}

impl Class {
    pub fn name(self) -> &'static str {
        match self {
            Class::Best => "Best",
            Class::Excellent => "Excellent",
            Class::Good => "Good",
            Class::Inaccuracy => "Inaccuracy",
            Class::Mistake => "Mistake",
            Class::Blunder => "Blunder",
        }
    }

    pub fn suffix(self) -> &'static str {
        match self {
            Class::Inaccuracy => "?!",
            Class::Mistake => "?",
            Class::Blunder => "??",
            _ => "",
        }
    }
}

pub fn classify(before: f32, after: f32, was_best: bool) -> Class {
    let loss = before - after;
    if was_best || loss < 0.005 {
        Class::Best
    } else if loss < 0.02 {
        Class::Excellent
    } else if loss < 0.05 {
        Class::Good
    } else if loss < 0.10 {
        Class::Inaccuracy
    } else if loss < 0.20 {
        Class::Mistake
    } else {
        Class::Blunder
    }
}

pub fn move_accuracy(before: f32, after: f32) -> f32 {
    let lost = ((before - after).max(0.0) * 100.0) as f64;
    (103.1668 * (-0.04354 * lost).exp() - 3.1669).clamp(0.0, 100.0) as f32
}

pub fn game_accuracy(moves: &[f32]) -> Option<f32> {
    if moves.is_empty() {
        return None;
    }
    let n = moves.len() as f32;
    let mean = moves.iter().sum::<f32>() / n;
    let harmonic = n / moves.iter().map(|a| 1.0 / a.max(1.0)).sum::<f32>();
    Some((mean + harmonic) / 2.0)
}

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

pub fn move_text(position: &Chess, m: Move) -> String {
    let number = position.fullmoves();
    let dots = if position.turn() == Color::White {
        "."
    } else {
        "..."
    };
    format!("{number}{dots} {}", SanPlus::from_move(position.clone(), m))
}

#[derive(Clone, Debug)]
pub struct Ply {
    pub position: Chess,
    pub eval: Option<Score>,
    pub best: Vec<String>,
    pub played: Option<Move>,
}

impl Ply {
    pub fn new(position: Chess) -> Ply {
        Ply {
            position,
            eval: None,
            best: Vec::new(),
            played: None,
        }
    }
}

#[derive(Default)]
pub struct History {
    pub plies: Vec<Ply>,
}

fn same(a: &Chess, b: &Chess) -> bool {
    a.board() == b.board()
        && a.turn() == b.turn()
        && a.castles().castling_rights() == b.castles().castling_rights()
}

impl History {
    pub fn restart(&mut self, position: &Chess) {
        self.plies = vec![Ply::new(position.clone())];
    }

    pub fn moved(&mut self, before: &Chess, moves: &[Move]) {
        if !self.plies.last().is_some_and(|p| same(&p.position, before)) {
            self.restart(before);
        }
        let mut position = before.clone();
        for m in moves {
            if let Some(last) = self.plies.last_mut() {
                last.played = Some(*m);
            }
            position.play_unchecked(*m);
            self.plies.push(Ply::new(position.clone()));
        }
        self.trim();
    }

    pub fn jumped(&mut self, position: &Chess) {
        if let Some(earlier) = self.plies.iter().rposition(|p| same(&p.position, position)) {
            self.plies.truncate(earlier + 1);
            if let Some(last) = self.plies.last_mut() {
                last.played = None;
            }
            return;
        }
        self.plies.push(Ply::new(position.clone()));
        self.trim();
    }

    fn trim(&mut self) {
        if self.plies.len() > HISTORY_LIMIT {
            let extra = self.plies.len() - HISTORY_LIMIT;
            self.plies.drain(..extra);
        }
    }

    pub fn analysed(&mut self, position: &Chess, line: &PvLine) {
        if let Some(last) = self.plies.last_mut()
            && same(&last.position, position)
        {
            last.eval = Some(for_color(line.score, position.turn(), Color::White));
            last.best = line.moves.clone();
        }
    }

    pub fn positions(&self) -> impl DoubleEndedIterator<Item = &Chess> {
        self.plies.iter().map(|p| &p.position)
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

    fn pairs(&self) -> impl Iterator<Item = (&Ply, Move, &Ply)> {
        self.plies
            .windows(2)
            .filter_map(|w| w[0].played.map(|m| (&w[0], m, &w[1])))
    }

    pub fn accuracy(&self, color: Color) -> Option<f32> {
        let moves: Vec<f32> = self
            .pairs()
            .filter(|(before, _, _)| before.position.turn() == color)
            .filter_map(|(before, _, after)| {
                let b = for_color(before.eval?, Color::White, color).win_fraction();
                let a = for_color(after.eval?, Color::White, color).win_fraction();
                Some(move_accuracy(b, a))
            })
            .collect();
        game_accuracy(&moves)
    }

    pub fn review(&self, user: Color) -> Option<MoveReview> {
        let (before, played, after) = self
            .pairs()
            .filter(|(before, _, _)| before.position.turn() == user)
            .last()?;
        let text = move_text(&before.position, played);
        let (Some(eval_before), Some(eval_after)) = (before.eval, after.eval) else {
            return Some(MoveReview {
                text,
                class: None,
                eval: None,
                summary: "Checking your move...".to_string(),
                best_line: None,
                played_line: None,
            });
        };
        let mine_before = for_color(eval_before, Color::White, user);
        let mine_after = for_color(eval_after, Color::White, user);
        let played_uci = UciMove::from_move(played, CastlingMode::Standard).to_string();
        let was_best = before.best.first() == Some(&played_uci);
        let class = classify(
            mine_before.win_fraction(),
            mine_after.win_fraction(),
            was_best,
        );
        let best_san = before
            .best
            .first()
            .map(|m| san_line(&before.position, std::slice::from_ref(m), 1));
        let mut played_moves = vec![played_uci];
        played_moves.extend(after.best.iter().cloned());
        let summary = match (class, &best_san) {
            (Class::Best, _) | (_, None) => "That was the best move".to_string(),
            (Class::Excellent, Some(best)) => format!("Almost as good as {best}"),
            (Class::Good, Some(best)) => format!("{best} was a little better"),
            (_, Some(best)) => match reason(
                &before.position,
                &before.best,
                &played_moves,
                mine_before,
                mine_after,
            ) {
                Some(why) => format!("Better was {best}, {why}"),
                None => format!("Better was {best}"),
            },
        };
        let best_line = (!was_best && !before.best.is_empty()).then(|| {
            format!(
                "{}  ({})",
                san_line(&before.position, &before.best, LINE_PLIES),
                mine_before.label()
            )
        });
        let played_line = Some(format!(
            "{}  ({})",
            san_line(&before.position, &played_moves, LINE_PLIES),
            mine_after.label()
        ));
        Some(MoveReview {
            text: format!("{text}{}", class.suffix()),
            class: Some(class),
            eval: Some(mine_after.label()),
            summary,
            best_line,
            played_line,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MoveReview {
    pub text: String,
    pub class: Option<Class>,
    pub eval: Option<String>,
    pub summary: String,
    pub best_line: Option<String>,
    pub played_line: Option<String>,
}

fn balance(board: &Board, color: Color) -> i32 {
    let side = |c: Color| {
        let m = board.material_side(c);
        m.pawn as i32
            + 3 * (m.knight as i32 + m.bishop as i32)
            + 5 * m.rook as i32
            + 9 * m.queen as i32
    };
    side(color) - side(color.other())
}

fn bishop_pair(board: &Board, color: Color) -> bool {
    board.material_side(color).bishop >= 2
}

fn after_line(position: &Chess, uci: &[String], plies: usize) -> Chess {
    let mut pos = position.clone();
    for text in uci.iter().take(plies) {
        match uci_move(&pos, text) {
            Some(m) => pos.play_unchecked(m),
            None => break,
        }
    }
    pos
}

fn material_word(pawns: i32) -> &'static str {
    match pawns {
        1 => "a pawn",
        2 => "two pawns",
        3 | 4 => "a piece",
        5..=7 => "a rook",
        _ => "the queen",
    }
}

pub fn reason(
    start: &Chess,
    best: &[String],
    played: &[String],
    best_score: Score,
    played_score: Score,
) -> Option<String> {
    let mover = start.turn();
    if let Score::Mate(n) = best_score
        && n > 0
    {
        return Some(format!("with mate in {n}"));
    }
    if let Score::Mate(n) = played_score
        && n < 0
    {
        return Some(format!("avoiding mate in {}", -n));
    }
    let best_end = after_line(start, best, MATERIAL_PLIES);
    let played_end = after_line(start, played, MATERIAL_PLIES);
    let now = balance(start.board(), mover);
    let gain_best = balance(best_end.board(), mover) - now;
    let gain_played = balance(played_end.board(), mover) - now;
    if gain_best - gain_played >= 1 {
        return Some(if gain_best >= 1 {
            format!("winning {}", material_word(gain_best))
        } else {
            format!("without losing {}", material_word(gain_best - gain_played))
        });
    }
    if bishop_pair(start.board(), mover)
        && bishop_pair(best_end.board(), mover)
        && !bishop_pair(played_end.board(), mover)
    {
        return Some("keeping the bishop pair".to_string());
    }
    let castles = best
        .first()
        .and_then(|m| uci_move(start, m))
        .is_some_and(|m| m.is_castle());
    if castles {
        return Some("castling to safety".to_string());
    }
    None
}

pub fn null_move(position: &Chess) -> Option<Chess> {
    if position.is_check() {
        return None;
    }
    position.clone().swap_turn().ok()
}

pub fn threat(current: Score, position: &Chess, null: &PvLine) -> Option<String> {
    let first = null.moves.first()?;
    let passed = null_move(position)?;
    let now = flip(current).win_fraction();
    let then = null.score.win_fraction();
    let mates = matches!(null.score, Score::Mate(n) if n > 0);
    if !mates && then - now < THREAT_GAIN {
        return None;
    }
    let m = uci_move(&passed, first)?;
    Some(SanPlus::from_move(passed, m).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use shakmaty::fen::Fen;

    fn position(fen: &str) -> Chess {
        fen.parse::<Fen>()
            .unwrap()
            .into_position(CastlingMode::Standard)
            .unwrap()
    }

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
    fn classes_follow_the_lost_winning_chances() {
        assert_eq!(classify(0.6, 0.6, false), Class::Best);
        assert_eq!(classify(0.6, 0.3, true), Class::Best);
        assert_eq!(classify(0.6, 0.59, false), Class::Excellent);
        assert_eq!(classify(0.6, 0.57, false), Class::Good);
        assert_eq!(classify(0.6, 0.53, false), Class::Inaccuracy);
        assert_eq!(classify(0.6, 0.45, false), Class::Mistake);
        assert_eq!(classify(0.6, 0.2, false), Class::Blunder);
        assert_eq!(Class::Inaccuracy.suffix(), "?!");
        assert_eq!(Class::Blunder.name(), "Blunder");
    }

    #[test]
    fn accuracy_like_lichess() {
        assert!((move_accuracy(0.5, 0.5) - 100.0).abs() < 0.01);
        assert!(move_accuracy(0.5, 0.4) < 70.0);
        assert!(move_accuracy(0.5, 0.0) < 10.0);
        assert!(move_accuracy(1.0, 0.0) < 1.0);
        assert_eq!(game_accuracy(&[]), None);
        let mixed = game_accuracy(&[100.0, 100.0, 20.0]).unwrap();
        assert!(mixed > 20.0 && mixed < 73.4);
    }

    #[test]
    fn reviews_the_last_move_of_the_user() {
        let start = Chess::default();
        let mut history = History::default();
        history.restart(&start);
        history.analysed(&start, &line(Score::Cp(30), &["e2e4", "e7e5"]));
        let a3 = play(&start, "a2a3");
        history.moved(&start, &[a3]);
        let after = history.plies.last().unwrap().position.clone();
        assert_eq!(
            history.review(Color::White).unwrap().summary,
            "Checking your move..."
        );
        history.analysed(&after, &line(Score::Cp(60), &["e7e5", "e2e4"]));
        let review = history.review(Color::White).unwrap();
        assert_eq!(review.text, "1. a3?!");
        assert_eq!(review.class, Some(Class::Inaccuracy));
        assert_eq!(review.eval.as_deref(), Some("-0.6"));
        assert!(review.summary.starts_with("Better was e4"));
        assert!(review.best_line.unwrap().starts_with("e4 e5"));
        assert!(review.played_line.unwrap().starts_with("a3 e5 e4"));
        assert!(history.review(Color::Black).is_none());
        let accuracy = history.accuracy(Color::White).unwrap();
        assert!(accuracy < 100.0 && accuracy > 50.0);
        assert_eq!(history.accuracy(Color::Black), None);
        let graph = history.graph(Color::White);
        assert_eq!(graph.len(), 2);
        assert!(graph[0] > 0.5 && graph[1] < 0.5);
    }

    #[test]
    fn a_takeback_removes_the_move_from_the_review() {
        let start = Chess::default();
        let mut history = History::default();
        history.restart(&start);
        history.analysed(&start, &line(Score::Cp(30), &["e2e4"]));
        history.moved(&start, &[play(&start, "a2a3")]);
        let after = history.plies.last().unwrap().position.clone();
        history.analysed(&after, &line(Score::Cp(60), &["e7e5"]));
        assert!(history.review(Color::White).is_some());
        history.jumped(&start);
        assert_eq!(history.plies.len(), 1);
        assert!(history.review(Color::White).is_none());
        assert!(history.plies[0].eval.is_some());
        history.jumped(&after);
        assert_eq!(history.plies.len(), 2);
    }

    #[test]
    fn best_moves_are_praised() {
        let start = Chess::default();
        let mut history = History::default();
        history.restart(&start);
        history.analysed(&start, &line(Score::Cp(30), &["e2e4", "e7e5"]));
        history.moved(&start, &[play(&start, "e2e4")]);
        let after = history.plies.last().unwrap().position.clone();
        history.analysed(&after, &line(Score::Cp(-25), &["e7e5"]));
        let review = history.review(Color::White).unwrap();
        assert_eq!(review.class, Some(Class::Best));
        assert_eq!(review.summary, "That was the best move");
        assert_eq!(review.text, "1. e4");
        assert_eq!(review.best_line, None);
    }

    #[test]
    fn reasons_name_material_and_the_bishop_pair() {
        let hanging = position("4k3/8/8/3q4/8/8/3R4/4K3 w - - 0 1");
        let why = reason(
            &hanging,
            &["d2d5".to_string()],
            &["e1f1".to_string(), "d5d2".to_string()],
            Score::Cp(900),
            Score::Cp(-500),
        );
        assert_eq!(why.as_deref(), Some("winning the queen"));
        let mate = reason(&hanging, &[], &[], Score::Mate(2), Score::Cp(0));
        assert_eq!(mate.as_deref(), Some("with mate in 2"));
        let pair = position("4k3/1p6/2n5/8/4B3/8/8/2B1K3 w - - 0 1");
        let why = reason(
            &pair,
            &["e1e2".to_string()],
            &["e4c6".to_string(), "b7c6".to_string()],
            Score::Cp(100),
            Score::Cp(60),
        );
        assert_eq!(why.as_deref(), Some("keeping the bishop pair"));
    }

    #[test]
    fn finds_what_the_opponent_threatens() {
        let pos = position("r1bqkbnr/pppp1ppp/2n5/4p2Q/2B1P3/8/PPPP1PPP/RNB1K1NR b KQkq - 3 3");
        let passed = null_move(&pos).unwrap();
        assert_eq!(passed.turn(), Color::White);
        let mate = line(Score::Mate(1), &["h5f7"]);
        assert_eq!(threat(Score::Cp(0), &pos, &mate).as_deref(), Some("Qxf7#"));
        let quiet = line(Score::Cp(20), &["d2d3"]);
        assert_eq!(threat(Score::Cp(0), &pos, &quiet), None);
        let check = position("4k3/8/8/8/8/8/4q3/4K3 w - - 0 1");
        assert!(null_move(&check).is_none());
    }

    #[test]
    fn move_texts_and_lines() {
        let start = Chess::default();
        assert_eq!(move_text(&start, play(&start, "g1f3")), "1. Nf3");
        let mut pos = start.clone();
        pos.play_unchecked(play(&start, "e2e4"));
        assert_eq!(move_text(&pos, play(&pos, "e7e5")), "1... e5");
        let line = ["e2e4", "e7e5", "d1h5", "b8c6", "f1c4", "g8f6", "h5f7"].map(String::from);
        assert_eq!(san_line(&start, &line, 7), "e4 e5 Qh5 Nc6 Bc4 Nf6 Qxf7#");
        assert_eq!(flip(Score::Mate(3)), Score::Mate(-3));
        assert_eq!(
            for_color(Score::Cp(50), Color::Black, Color::White),
            Score::Cp(-50)
        );
    }
}
