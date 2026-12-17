use crate::calibration::cell_square;
use crate::config::Side;
use crate::detection::{Cell, Detection, setup_from_board};
use anyhow::{Result, anyhow, bail};
use shakmaty::fen::Fen;
use shakmaty::uci::UciMove;
use shakmaty::{
    Board, CastlingMode, Chess, EnPassantMode, FromSetup, Move, Position, PositionError, Square,
};
use std::time::{Duration, Instant};

pub type Observation = [Cell; 64];

pub fn observation(det: &Detection, side: Side) -> Observation {
    let mut obs = [Cell::Unknown; 64];
    for row in 0..8 {
        for col in 0..8 {
            obs[cell_square(col, row, side) as usize] = det.cell(col, row);
        }
    }
    obs
}

pub fn rotated(obs: &Observation) -> Observation {
    let mut out = [Cell::Unknown; 64];
    for (i, cell) in obs.iter().enumerate() {
        out[63 - i] = *cell;
    }
    out
}

fn expected(board: &Board, sq: Square) -> Cell {
    board.piece_at(sq).map_or(Cell::Empty, Cell::Piece)
}

pub fn agrees(board: &Board, obs: &Observation) -> bool {
    Square::ALL.iter().all(|&sq| {
        let seen = obs[sq as usize];
        seen == Cell::Unknown || seen == expected(board, sq)
    })
}

fn confirms(before: &Board, after: &Board, obs: &Observation) -> bool {
    Square::ALL.iter().all(|&sq| {
        let seen = obs[sq as usize];
        let want = expected(after, sq);
        if seen == Cell::Unknown {
            want == expected(before, sq)
        } else {
            seen == want
        }
    })
}

pub fn fully_known(obs: &Observation) -> bool {
    obs.iter().all(|c| *c != Cell::Unknown)
}

pub fn one_piece_lifted(board: &Board, obs: &Observation) -> bool {
    let changed: Vec<Cell> = Square::ALL
        .iter()
        .map(|&sq| obs[sq as usize])
        .zip(Square::ALL.iter().map(|&sq| expected(board, sq)))
        .filter(|(seen, want)| seen != want)
        .map(|(seen, _)| seen)
        .collect();
    changed == [Cell::Empty]
}

pub fn equals_board(board: &Board, obs: &Observation) -> bool {
    fully_known(obs) && agrees(board, obs)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Matched {
    Same,
    Moves(Vec<Move>),
    Ambiguous,
    NoMatch,
}

pub fn match_observation(pos: &Chess, obs: &Observation) -> Matched {
    let before = pos.board();
    if agrees(before, obs) {
        return Matched::Same;
    }
    let mut single = Vec::new();
    let mut children = Vec::new();
    for m in pos.legal_moves() {
        let mut next = pos.clone();
        next.play_unchecked(m);
        if confirms(before, next.board(), obs) {
            single.push(m);
        }
        children.push((m, next));
    }
    match single.len() {
        1 => return Matched::Moves(single),
        n if n > 1 => return Matched::Ambiguous,
        _ => {}
    }
    let mut double = Vec::new();
    for (m1, child) in &children {
        for m2 in child.legal_moves() {
            let mut next = child.clone();
            next.play_unchecked(m2);
            if confirms(before, next.board(), obs) {
                double.push(vec![*m1, m2]);
            }
        }
    }
    match double.len() {
        0 => Matched::NoMatch,
        1 => Matched::Moves(double.remove(0)),
        _ => Matched::Ambiguous,
    }
}

pub fn board_of(obs: &Observation) -> Board {
    let mut board = Board::empty();
    for sq in Square::ALL {
        if let Cell::Piece(p) = obs[sq as usize] {
            board.set_piece_at(sq, p);
        }
    }
    board
}

pub fn last_mover(before: &Board, after: &Board) -> Option<shakmaty::Color> {
    let mut left = [0u32; 2];
    for sq in Square::ALL {
        if let Some(piece) = before.piece_at(sq)
            && after.piece_at(sq).is_none()
        {
            left[piece.color as usize] += 1;
        }
    }
    match left[1].cmp(&left[0]) {
        std::cmp::Ordering::Greater => Some(shakmaty::Color::White),
        std::cmp::Ordering::Less => Some(shakmaty::Color::Black),
        std::cmp::Ordering::Equal => None,
    }
}

pub fn position_from_board(board: Board, turn: shakmaty::Color) -> Result<Chess> {
    let setup = setup_from_board(board, turn);
    Chess::from_setup(setup, CastlingMode::Standard)
        .or_else(PositionError::ignore_invalid_castling_rights)
        .or_else(PositionError::ignore_invalid_ep_square)
        .or_else(PositionError::ignore_impossible_check)
        .or_else(PositionError::ignore_too_much_material)
        .map_err(|e| anyhow!("the board is not a legal position: {e}"))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrackEvent {
    Nothing,
    Moved(Vec<Move>),
    NewGame,
    SideChanged(Side),
    LostSync,
    Recovered,
    Resynced,
}

pub struct Tracker {
    position: Chess,
    root: Chess,
    moves: Vec<Move>,
    side: Side,
    synced: bool,
    turn_uncertain: bool,
    resync_requested: bool,
    resync_error_shown: bool,
    has_history: bool,
    pending: Option<(Observation, u32)>,
    last_stable: Option<Observation>,
    mismatch_since: Option<Instant>,
    stable_frames: u32,
    resync_after: Duration,
}

impl Tracker {
    pub fn new(side: Side, stable_frames: u32, resync_after: Duration) -> Tracker {
        Tracker {
            position: Chess::default(),
            root: Chess::default(),
            moves: Vec::new(),
            side,
            synced: false,
            turn_uncertain: false,
            resync_requested: true,
            resync_error_shown: false,
            has_history: false,
            pending: None,
            last_stable: None,
            mismatch_since: None,
            stable_frames: stable_frames.max(1),
            resync_after,
        }
    }

    pub fn position(&self) -> &Chess {
        &self.position
    }

    pub fn set_stable_frames(&mut self, frames: u32) {
        self.stable_frames = frames.max(1);
    }

    pub fn side(&self) -> Side {
        self.side
    }

    pub fn is_synced(&self) -> bool {
        self.synced
    }

    pub fn is_my_turn(&self) -> bool {
        self.synced && self.position.turn() == self.side.color()
    }

    pub fn uci_position(&self) -> String {
        let fen = Fen::from_position(&self.root, EnPassantMode::Legal);
        let mut cmd = format!("position fen {fen}");
        if !self.moves.is_empty() {
            cmd.push_str(" moves");
            for m in &self.moves {
                cmd.push(' ');
                cmd.push_str(&UciMove::from_move(*m, CastlingMode::Standard).to_string());
            }
        }
        cmd
    }

    pub fn fen(&self) -> String {
        Fen::from_position(&self.position, EnPassantMode::Legal).to_string()
    }

    fn reset(&mut self, position: Chess) {
        self.root = position.clone();
        self.position = position;
        self.moves.clear();
        self.synced = true;
        self.turn_uncertain = false;
        self.mismatch_since = None;
        self.has_history = true;
    }

    pub fn flip(&mut self) {
        self.side = self.side.flipped();
        self.resync_requested = true;
        self.pending = None;
        self.last_stable = None;
    }

    pub fn request_resync(&mut self) {
        self.resync_requested = true;
        self.resync_error_shown = false;
        self.last_stable = None;
    }

    fn resync_from(&mut self, obs: &Observation) -> Result<()> {
        if !fully_known(obs) {
            let count = obs.iter().filter(|c| **c == Cell::Unknown).count();
            bail!("{count} square(s) are unreadable");
        }
        let board = board_of(obs);
        let turn = if self.has_history {
            last_mover(self.position.board(), &board)
                .map(|mover| mover.other())
                .unwrap_or(self.side.color())
        } else {
            self.side.color()
        };
        let position = position_from_board(board.clone(), turn)
            .or_else(|_| position_from_board(board, turn.other()))?;
        self.reset(position);
        self.turn_uncertain = true;
        Ok(())
    }

    pub fn update(&mut self, det: &Detection, now: Instant) -> Result<TrackEvent> {
        let obs = observation(det, self.side);
        match &mut self.pending {
            Some((seen, count)) if *seen == obs => *count += 1,
            _ => self.pending = Some((obs, 1)),
        }
        if self
            .pending
            .as_ref()
            .is_some_and(|(_, n)| *n < self.stable_frames)
        {
            return Ok(TrackEvent::Nothing);
        }
        if self.last_stable == Some(obs) && self.mismatch_since.is_none() && !self.resync_requested
        {
            return Ok(TrackEvent::Nothing);
        }
        self.last_stable = Some(obs);
        let start = Board::new();
        if equals_board(&start, &obs) {
            let fresh = std::mem::take(&mut self.resync_requested);
            if fresh || self.position.board() != &start || !self.synced || !self.moves.is_empty() {
                self.reset(Chess::default());
                return Ok(TrackEvent::NewGame);
            }
            self.mismatch_since = None;
            return Ok(TrackEvent::Nothing);
        }
        if equals_board(&start, &rotated(&obs)) {
            self.resync_requested = false;
            self.side = self.side.flipped();
            self.reset(Chess::default());
            self.pending = None;
            self.last_stable = None;
            return Ok(TrackEvent::SideChanged(self.side));
        }
        if self.resync_requested {
            return match self.resync_from(&obs) {
                Ok(()) => {
                    self.resync_requested = false;
                    self.resync_error_shown = false;
                    Ok(TrackEvent::Recovered)
                }
                Err(e) => {
                    self.synced = false;
                    if std::mem::replace(&mut self.resync_error_shown, true) {
                        Ok(TrackEvent::Nothing)
                    } else {
                        Err(e.context("could not sync with the board yet"))
                    }
                }
            };
        }
        let mut result = match_observation(&self.position, &obs);
        if result == Matched::NoMatch
            && self.turn_uncertain
            && let Ok(swapped) = self.position.clone().swap_turn()
        {
            let alternative = match_observation(&swapped, &obs);
            if let Matched::Moves(_) = alternative {
                self.reset(swapped);
                result = alternative;
            }
        }
        match result {
            Matched::Same => {
                self.mismatch_since = None;
                if self.synced {
                    Ok(TrackEvent::Nothing)
                } else {
                    self.synced = true;
                    Ok(TrackEvent::Recovered)
                }
            }
            Matched::Moves(moves) => {
                for m in &moves {
                    self.position.play_unchecked(*m);
                    self.moves.push(*m);
                }
                self.mismatch_since = None;
                self.synced = true;
                self.turn_uncertain = false;
                Ok(TrackEvent::Moved(moves))
            }
            Matched::Ambiguous => Ok(TrackEvent::Nothing),
            Matched::NoMatch => {
                if !fully_known(&obs) || one_piece_lifted(self.position.board(), &obs) {
                    return Ok(TrackEvent::Nothing);
                }
                let since = *self.mismatch_since.get_or_insert(now);
                if now.duration_since(since) < self.resync_after {
                    return Ok(TrackEvent::Nothing);
                }
                match self.resync_from(&obs) {
                    Ok(()) => Ok(TrackEvent::Resynced),
                    Err(_) if self.synced => {
                        self.synced = false;
                        Ok(TrackEvent::LostSync)
                    }
                    Err(_) => Ok(TrackEvent::Nothing),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calibration::cell_square;
    use crate::config::Side;
    use crate::detection::{Cell, Detection};
    use shakmaty::fen::Fen;
    use shakmaty::uci::UciMove;
    use shakmaty::{Board, CastlingMode, Chess, Position, Square};
    use std::time::{Duration, Instant};

    use shakmaty::{Color, Piece, Role};

    fn obs_of(board: &Board) -> Observation {
        let mut obs = [Cell::Empty; 64];
        for sq in Square::ALL {
            obs[sq as usize] = expected(board, sq);
        }
        obs
    }

    fn pos(fen: &str) -> Chess {
        fen.parse::<Fen>()
            .unwrap()
            .into_position(CastlingMode::Standard)
            .unwrap()
    }

    fn play(position: &Chess, uci: &[&str]) -> Chess {
        let mut p = position.clone();
        for u in uci {
            let m = u.parse::<UciMove>().unwrap().to_move(&p).unwrap();
            p.play_unchecked(m);
        }
        p
    }

    fn uci_of(position: &Chess, matched: Matched) -> Vec<String> {
        let mut p = position.clone();
        match matched {
            Matched::Moves(moves) => moves
                .into_iter()
                .map(|m| {
                    let s = UciMove::from_move(m, CastlingMode::Standard).to_string();
                    p.play_unchecked(m);
                    s
                })
                .collect(),
            other => panic!("expected moves, got {other:?}"),
        }
    }

    #[test]
    fn unchanged_board_is_same() {
        let start = Chess::default();
        assert_eq!(
            match_observation(&start, &obs_of(start.board())),
            Matched::Same
        );
    }

    #[test]
    fn simple_pawn_move() {
        let start = Chess::default();
        let after = play(&start, &["e2e4"]);
        let m = match_observation(&start, &obs_of(after.board()));
        assert_eq!(uci_of(&start, m), vec!["e2e4"]);
    }

    #[test]
    fn capture() {
        let before = play(&Chess::default(), &["e2e4", "d7d5"]);
        let after = play(&before, &["e4d5"]);
        let m = match_observation(&before, &obs_of(after.board()));
        assert_eq!(uci_of(&before, m), vec!["e4d5"]);
    }

    #[test]
    fn kingside_castling() {
        let before = pos("r3k2r/pppqbppp/2np1n2/4p3/2B1P3/2NP1N2/PPPBQPPP/R3K2R w KQkq - 0 1");
        let after = play(&before, &["e1g1"]);
        let m = match_observation(&before, &obs_of(after.board()));
        assert_eq!(uci_of(&before, m), vec!["e1g1"]);
    }

    #[test]
    fn queenside_castling_for_black() {
        let before = pos("r3k2r/pppqbppp/2np1n2/4p3/2B1P3/2NP1N2/PPPBQPPP/R3K2R b KQkq - 0 1");
        let after = play(&before, &["e8c8"]);
        let m = match_observation(&before, &obs_of(after.board()));
        assert_eq!(uci_of(&before, m), vec!["e8c8"]);
    }

    #[test]
    fn en_passant() {
        let before = play(&Chess::default(), &["e2e4", "a7a6", "e4e5", "d7d5"]);
        let after = play(&before, &["e5d6"]);
        assert_eq!(after.board().piece_at(Square::D5), None);
        let m = match_observation(&before, &obs_of(after.board()));
        assert_eq!(uci_of(&before, m), vec!["e5d6"]);
    }

    #[test]
    fn promotion_and_underpromotion() {
        let before = pos("8/1P3k2/8/8/8/8/5K2/8 w - - 0 1");
        let queen = play(&before, &["b7b8q"]);
        let knight = play(&before, &["b7b8n"]);
        let m = match_observation(&before, &obs_of(queen.board()));
        assert_eq!(uci_of(&before, m), vec!["b7b8q"]);
        let m = match_observation(&before, &obs_of(knight.board()));
        assert_eq!(uci_of(&before, m), vec!["b7b8n"]);
    }

    #[test]
    fn two_plies_between_frames() {
        let start = Chess::default();
        let after = play(&start, &["g1f3", "g8f6"]);
        let m = match_observation(&start, &obs_of(after.board()));
        assert_eq!(uci_of(&start, m), vec!["g1f3", "g8f6"]);
    }

    #[test]
    fn unknown_unchanged_square_is_a_wildcard() {
        let start = Chess::default();
        let after = play(&start, &["d2d4"]);
        let mut obs = obs_of(after.board());
        obs[Square::H8 as usize] = Cell::Unknown;
        obs[Square::A3 as usize] = Cell::Unknown;
        let m = match_observation(&start, &obs);
        assert_eq!(uci_of(&start, m), vec!["d2d4"]);
    }

    #[test]
    fn unknown_destination_is_not_accepted() {
        let start = Chess::default();
        let after = play(&start, &["d2d4"]);
        let mut obs = obs_of(after.board());
        obs[Square::D4 as usize] = Cell::Unknown;
        assert_eq!(match_observation(&start, &obs), Matched::NoMatch);
    }

    #[test]
    fn impossible_board_does_not_match() {
        let start = Chess::default();
        let mut board = start.board().clone();
        board.discard_piece_at(Square::D1);
        board.set_piece_at(
            Square::D5,
            Piece {
                color: Color::White,
                role: Role::Queen,
            },
        );
        assert_eq!(match_observation(&start, &obs_of(&board)), Matched::NoMatch);
    }

    fn detection_for(board: &Board, side: Side) -> Detection {
        let mut cells = [Cell::Empty; 64];
        for row in 0..8 {
            for col in 0..8 {
                cells[row * 8 + col] = expected(board, cell_square(col, row, side));
            }
        }
        Detection {
            cells,
            distances: [0.0; 64],
            runner_up: [0.0; 64],
        }
    }

    #[test]
    fn tracker_follows_a_game_and_needs_stable_frames() {
        let mut tracker = Tracker::new(Side::White, 2, Duration::from_secs(2));
        let t = Instant::now();
        let start = Chess::default();
        let det = detection_for(start.board(), Side::White);
        assert_eq!(tracker.update(&det, t).unwrap(), TrackEvent::Nothing);
        assert!(!tracker.is_my_turn());
        assert_eq!(tracker.update(&det, t).unwrap(), TrackEvent::NewGame);
        assert!(tracker.is_my_turn());
        assert_eq!(tracker.update(&det, t).unwrap(), TrackEvent::Nothing);
        let after = play(&start, &["e2e4"]);
        let det = detection_for(after.board(), Side::White);
        assert_eq!(tracker.update(&det, t).unwrap(), TrackEvent::Nothing);
        assert!(matches!(
            tracker.update(&det, t).unwrap(),
            TrackEvent::Moved(_)
        ));
        assert_eq!(tracker.position().turn(), Color::Black);
        assert!(!tracker.is_my_turn());
        assert!(tracker.uci_position().ends_with("moves e2e4"));
    }

    #[test]
    fn tracker_switches_side_on_flipped_start() {
        let mut tracker = Tracker::new(Side::White, 1, Duration::from_secs(2));
        let det = detection_for(&Board::new(), Side::Black);
        assert_eq!(
            tracker.update(&det, Instant::now()).unwrap(),
            TrackEvent::SideChanged(Side::Black)
        );
        assert_eq!(tracker.side(), Side::Black);
        assert!(!tracker.is_my_turn());
        assert_eq!(
            tracker.update(&det, Instant::now()).unwrap(),
            TrackEvent::Nothing
        );
    }

    #[test]
    fn tracker_reads_the_board_again_after_a_missed_move() {
        let mut tracker = Tracker::new(Side::White, 1, Duration::from_secs(1));
        let t = Instant::now();
        let det = detection_for(&Board::new(), Side::White);
        assert_eq!(tracker.update(&det, t).unwrap(), TrackEvent::NewGame);
        let weird = pos("4k3/8/8/8/8/8/8/R3K2R w KQ - 0 1");
        let det = detection_for(weird.board(), Side::White);
        assert_eq!(tracker.update(&det, t).unwrap(), TrackEvent::Nothing);
        assert_eq!(
            tracker.update(&det, t + Duration::from_secs(2)).unwrap(),
            TrackEvent::Resynced
        );
        assert!(tracker.is_synced());
        assert!(tracker.is_my_turn());
        assert_eq!(tracker.fen(), "4k3/8/8/8/8/8/8/R3K2R w KQ - 0 1");
    }

    #[test]
    fn missed_moves_are_recovered_with_the_right_turn() {
        let mut tracker = Tracker::new(Side::White, 1, Duration::from_secs(1));
        let t = Instant::now();
        let det = detection_for(&Board::new(), Side::White);
        assert_eq!(tracker.update(&det, t).unwrap(), TrackEvent::NewGame);
        let later = play(&Chess::default(), &["e2e4", "e7e5", "g1f3"]);
        let det = detection_for(later.board(), Side::White);
        assert_eq!(tracker.update(&det, t).unwrap(), TrackEvent::Nothing);
        assert_eq!(
            tracker
                .update(&det, t + Duration::from_millis(1100))
                .unwrap(),
            TrackEvent::Resynced
        );
        assert_eq!(tracker.position().turn(), Color::Black);
        assert!(!tracker.is_my_turn());
        assert_eq!(
            tracker.fen(),
            "rnbqkbnr/pppp1ppp/8/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R b KQkq - 0 1"
        );
        let next = play(&later, &["b8c6"]);
        let det = detection_for(next.board(), Side::White);
        assert!(matches!(
            tracker.update(&det, t).unwrap(),
            TrackEvent::Moved(_)
        ));
        assert!(tracker.is_my_turn());
    }

    #[test]
    fn an_impossible_board_still_shows_lost_sync() {
        let mut tracker = Tracker::new(Side::White, 1, Duration::from_secs(1));
        let t = Instant::now();
        let det = detection_for(&Board::new(), Side::White);
        assert_eq!(tracker.update(&det, t).unwrap(), TrackEvent::NewGame);
        let mut board = Board::new();
        board.discard_piece_at(Square::E1);
        board.discard_piece_at(Square::E8);
        let det = detection_for(&board, Side::White);
        assert_eq!(tracker.update(&det, t).unwrap(), TrackEvent::Nothing);
        assert_eq!(
            tracker.update(&det, t + Duration::from_secs(2)).unwrap(),
            TrackEvent::LostSync
        );
        assert!(!tracker.is_synced());
    }

    #[test]
    fn holding_a_piece_does_not_reread_the_board() {
        let mut tracker = Tracker::new(Side::White, 1, Duration::from_secs(1));
        let t = Instant::now();
        let start = Chess::default();
        let det = detection_for(start.board(), Side::White);
        assert_eq!(tracker.update(&det, t).unwrap(), TrackEvent::NewGame);
        for lifted in [Square::G1, Square::E1] {
            let mut board = start.board().clone();
            board.discard_piece_at(lifted);
            let det = detection_for(&board, Side::White);
            assert_eq!(tracker.update(&det, t).unwrap(), TrackEvent::Nothing);
            assert_eq!(
                tracker.update(&det, t + Duration::from_secs(3)).unwrap(),
                TrackEvent::Nothing
            );
            assert!(tracker.is_synced());
            assert!(tracker.is_my_turn());
            assert_eq!(tracker.position().board(), start.board());
        }
        let after = play(&start, &["g1f3"]);
        let det = detection_for(after.board(), Side::White);
        assert!(matches!(
            tracker.update(&det, t + Duration::from_secs(4)).unwrap(),
            TrackEvent::Moved(_)
        ));
        assert!(!tracker.is_my_turn());
    }

    #[test]
    fn last_mover_is_the_side_that_left_squares() {
        let start = Chess::default();
        let after = play(&start, &["e2e4"]);
        assert_eq!(last_mover(start.board(), after.board()), Some(Color::White));
        let after = play(&start, &["e2e4", "e7e5"]);
        assert_eq!(last_mover(start.board(), after.board()), None);
    }

    #[test]
    fn starting_mid_game_syncs_and_fixes_the_turn() {
        let mut tracker = Tracker::new(Side::White, 1, Duration::from_secs(2));
        let t = Instant::now();
        let middle = pos("r1bqkbnr/pppp1ppp/2n5/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R w KQkq - 2 3");
        let det = detection_for(middle.board(), Side::White);
        assert_eq!(tracker.update(&det, t).unwrap(), TrackEvent::Recovered);
        let black_to_move = middle.clone().swap_turn().unwrap();
        let after = play(&black_to_move, &["g8f6"]);
        let det = detection_for(after.board(), Side::White);
        assert!(matches!(
            tracker.update(&det, t).unwrap(),
            TrackEvent::Moved(_)
        ));
        assert!(tracker.is_my_turn());
    }

    #[test]
    fn unreadable_board_delays_the_first_sync() {
        let mut tracker = Tracker::new(Side::White, 1, Duration::from_secs(2));
        let t = Instant::now();
        let mut det = detection_for(&Board::new(), Side::White);
        det.cells[20] = Cell::Unknown;
        assert!(tracker.update(&det, t).is_err());
        assert_eq!(tracker.update(&det, t).unwrap(), TrackEvent::Nothing);
        let det = detection_for(&Board::new(), Side::White);
        assert_eq!(tracker.update(&det, t).unwrap(), TrackEvent::NewGame);
    }
}
