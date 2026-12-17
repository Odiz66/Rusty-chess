# Rusty-chess

Shows the best chess move with corner brackets or an arrow on top of any chess board on your screen
(RoChess in Roblox, chess.com, lichess and others). Written in Rust for Linux, powered by
Stockfish 19 and made with Claude Code.
Only use it against bots or friends who know.

## 1. Install

Copy this into a terminal and press Enter. Type your password and answer the
questions when asked:

```fish
sudo pacman -S --needed git rustup slurp grim wl-clipboard
rustup default stable
yay -S stockfish
git clone https://github.com/Odiz66/Rusty-chess
cd Rusty-chess
cargo install --path .
fish_add_path ~/.cargo/bin
```

## 2. Set up (once)

1. Open your chess game so the board shows the starting position
   (in RoChess, stay in the lobby).
2. Run:

   ```fish
   chess-helper calibrate
   ```

3. Switch to the game within 5 seconds and wait until it says `Saved 64 templates`.

If the game window moves or changes size, it finds the board again by itself.
If the pieces look different at the new size, it learns them again the next time
the board shows the starting position (in RoChess, the lobby).
Do this again only when you switch to another game, site or board style.

## 3. Play

1. Run:

   ```fish
   chess-helper run
   ```

2. Start a game. On your turn, corner brackets mark the best move (the square to
   move from and the square to move to), and the number shows who is winning.
   When the board is out of sight, for example on another workspace, the hints
   hide until it is back.

## The panel

A small button stays in the top right corner, below your bar and above every
window. It shows the score; click it to open the panel. To move it, hold an
empty spot of the panel (or the small button) and drag it anywhere; it stays on
top and remembers where you leave it.

The open panel has three tabs at the top, like a browser:

**Rusty-chess** shows whose move it is, the best move, the opening and the
score, with an eval bar next to it (your colour fills it from the bottom and it
rises when you are winning, like the bar on chess.com), and Stockfish's top lines.
A thin line moves along the bottom of the card while Stockfish is thinking.

| Button | Does |
|---|---|
| Stop / Start | stop or start watching the board |
| Hints on / off | show or hide the hints on the board |
| Resync | read the board again |
| Flip side | switch white and black |
| Calibrate | find the board and learn the pieces (show the starting position first); if it cannot find the board, drag a box around it |
| Lines: 1 / 2 / 3 | how many top lines Stockfish shows (more lines think a little less deep) |
| Copy FEN | copy the position to the clipboard, to paste into lichess or chess.com analysis |
| Arrows | draw an arrow instead of the corner brackets |

**Analysis** shows the score, the opening and the move number, your chances to
win, draw or lose, a graph of the score over the whole game (light when you were
better, dark when they were), how deep and fast Stockfish searched, and the
moves of the game. **Copy PGN** copies the whole game, and **Open in lichess**
opens it on the lichess analysis board in your browser.

**Terminal** shows what Rusty-chess and Stockfish are saying, like a terminal:
the moves it saw and the best moves it found, and the commands it sends to
Stockfish with everything Stockfish answers. Useful when Rusty-chess starts by
itself at login and there is no terminal window to look at.

The gear opens the settings, with three tabs: **Engine** (strength from 600 to
3000 Elo or Max, think time, threads, memory), **Colours** (themes, and a
palette for the panel, buttons, accent, text and hints) and **Panel** (score
badge, start folded, save every game, open the saved games, put the panel back
in the top right, panel opacity, Quit, and which versions of Rusty-chess and
Stockfish you have).

Think time **No limit** keeps Stockfish thinking until the position changes, and
the best move, the lines and the depth keep improving while you look. It works at
Max strength; at other strengths it thinks for 2 seconds.

Every game is saved while you play, as a PGN file in `~/Documents/Rusty-chess games`
(or `~/Rusty-chess games` if you have no Documents folder), named after the date
and time it started (in UTC). Open them in lichess, chess.com or any chess program.

Settings are saved straight away. The arrow at the top folds the panel. Below
1320 Elo the strength is approximate: the lower it is, the more often
chess-helper suggests a worse move on purpose. Opening names come from the
lichess opening list.

To start chess-helper when you log in, add this to `~/.config/hypr/hyprland.lua`:

```lua
hl.on("hyprland.start", function ()
  hl.exec_cmd("~/.cargo/bin/chess-helper run")
end)
```

## If something goes wrong

| Problem | Fix |
|---|---|
| `Unknown command: chess-helper` | run `fish_add_path ~/.cargo/bin` |
| Red frame and `LOST SYNC` | something covers the board; clear it and it recovers by itself, or press Resync in the panel |
| Hints on the wrong squares | run `chess-helper calibrate` again |
| `square(s) are unreadable` after resizing the window | show the starting position (in RoChess, the lobby) and it learns the pieces again, or run `chess-helper calibrate` |
| `Could not find the board` | drag a box around the board when it asks, or run `chess-helper calibrate --manual` and click the 4 corners |
| Tilted 3D board | use `chess-helper calibrate --manual`; it may read less reliably |
| You do not want the panel | start it with `chess-helper run --no-panel` |
| `Could not copy: install wl-clipboard` | run `sudo pacman -S wl-clipboard` |
| `Could not open the browser` or the folder | run `sudo pacman -S xdg-utils` |

## Update

```fish
chess-helper update
```

It gets the newest version from GitHub, builds it and restarts Rusty-chess.
This works when you installed it with `git clone` as in step 1. If you installed
it from a zip, switch once:

```fish
git clone https://github.com/Odiz66/Rusty-chess ~/Rusty-chess
cd ~/Rusty-chess
cargo install --path . --force
```

## What each file does

All the code is in `src/`:

| File | What it does |
|---|---|
| `main.rs` | reads the command you typed and runs it |
| `commands.rs` | the commands: calibrate, detect and run (the loop that watches the board) |
| `config.rs` | all settings and the config file |
| `capture.rs` | takes screenshots of the board |
| `calibration.rs` | finds the board's corners on screen |
| `detection.rs` | straightens the board and recognises the pieces |
| `tracking.rs` | follows the game move by move, using only legal moves |
| `engine.rs` | talks to Stockfish |
| `history.rs` | remembers the game and Stockfish's score for every move, for the graph and the move list |
| `terminal.rs` | keeps the last lines from Rusty-chess and Stockfish for the Terminal tab |
| `games.rs` | saves every game as a PGN file, copies it and opens it on lichess |
| `openings.rs` | names the opening from the moves played |
| `openings.tsv` | the names of almost 3,900 openings, from the lichess opening list (public domain) |
| `overlay.rs` | draws the brackets or arrows and the score on screen, and shows the panel |
| `panel.rs` | the panel in the corner: its tabs, buttons, settings and status |
| `ipc.rs` | lets commands like `chess-helper quit` talk to the running program |

Tests are at the bottom of the file they test.
