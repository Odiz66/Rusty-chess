use crate::engine::{PvLine, Score};
use shakmaty::san::SanPlus;
use shakmaty::uci::UciMove;
use shakmaty::{Chess, Color, Move, Position};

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

#[derive(Clone, Debug)]
pub struct Ply {
    pub position: Chess,
    pub eval: Option<Score>,
}

impl Ply {
    pub fn new(position: Chess) -> Ply {
        Ply {
            position,
            eval: None,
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
            position.play_unchecked(*m);
            self.plies.push(Ply::new(position.clone()));
        }
        self.trim();
    }

    pub fn jumped(&mut self, position: &Chess) {
        if let Some(earlier) = self.plies.iter().rposition(|p| same(&p.position, position)) {
            self.plies.truncate(earlier + 1);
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
}
