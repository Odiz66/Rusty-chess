# Rusty-chess

Shows the best chess move with corner brackets or an arrow on top of any chess board on your screen
(RoChess in Roblox, chess.com, lichess and others). Written in Rust for Linux, powered by
Stockfish 19 and made with Claude Code.
Only use it against bots or friends who know.

## 1. Install

Copy this into a terminal and press Enter. Type your password and answer the
questions when asked:

```fish
sudo pacman -S --needed git rustup slurp grim wl-clipboard playerctl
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
3. The widgets around the board show everything else (see below). If you only
   see a small button with the score, click it to open them.

## The widgets

While Rusty-chess runs, see-through widgets sit around the board, above every
window. They never go over the board itself, because that would get in the way
of reading it.

**Top bar** (above the board): whether it is in sync, the score, the best move,
how deep Stockfish looked and how many lines it shows (click it to switch
between 1, 2 and 3). The gear opens the settings. The arrow hides everything
except a small button with the score; click that button to bring the widgets
back.

**Controls** (below the board):

| Button | Does |
|---|---|
| Stop / Start | stop or start watching the board |
| Hints | show or hide the hints on the board |
| Resync | read the board again |
| Flip | switch white and black |
| Calibrate | find the board and learn the pieces (show the starting position first); if it cannot find the board, drag a box around it |
| Copy FEN | copy the position to the clipboard, to paste into lichess or chess.com analysis |
| Arrows | draw an arrow instead of the corner brackets |
| Settings | open the settings |
| Hide | hide the widgets (the same as the arrow in the top bar) |

**Position**: the score in big numbers, your colour and whose move it is, a bar
that fills with your colour when you are winning, the best move, the material
(how many pawns you are up or down), the opening with its ECO code, and your
chances to win, draw or lose.

**Engine lines**: Stockfish's top lines with move numbers and the score of each.

**Engine**: strength, think time, threads and memory, a bar that fills while
Stockfish thinks, and how deep it looked, how many positions it checked, how
fast and how full its memory is.

**Game**: a graph of the score over the whole game (light when you were better,
dark when they were) and the moves. **Copy PGN** copies the whole game, and
**Open in lichess** opens it on the lichess analysis board in your browser.

**Performance**: how many times per second the board is read (the FPS counter),
how long each read takes, how much CPU Rusty-chess and Stockfish use, the memory
they use, and the refresh rate of your display in Hz. Pick 2, 4, 8, 15 or 30
reads per second right there.

**Terminal**: the last lines from Rusty-chess (the moves it saw and the best
moves it found) and from Stockfish (what it was sent and what it answered).

**Music**: the song playing in any player (Spotify, a browser, mpv and others),
with previous, play or pause, and next. It needs `playerctl` from step 1.

Short notices (copied, calibrated and so on) show in a corner for a few seconds.

To move a widget, hold any empty spot of it and drag it. It stays where you
leave it; drop it on the board and it moves just off the board. Widgets you did
not move stay around the board and follow it when the game window moves.
**Settings, Widgets, Put everything back in its place** undoes all moves.

**One panel**: in **Settings, Widgets, Layout**, choose **One panel** to put
all the widgets together in one see-through panel next to the board, or
**Separate widgets** for the widgets around the board. The panel uses two or
more columns so it fits your screen; drag it by any empty spot.

### Settings

The gear opens the settings next to the board. Widgets under it hide until you
close it. Settings are saved straight away, in `~/.config/chess-helper/config.toml`.

| Section | What you can change |
|---|---|
| Engine | sliders for Strength (600 to 3000 Elo, or Max), Think time (0.1 seconds to 1 minute, or No limit), Stockfish threads (1 to 16, or Auto) and Stockfish memory (256 MB to 8 GB, or Auto), and how many lines to show. A value turns orange when it is more than your PC has |
| Board | board reads per second, Move check (Fast, Normal or Safe: how many reads in a row must agree before a move counts), the score badge, the hint as an arrow, Select the board by hand, Calibrate |
| Widgets | Separate widgets or One panel, which widgets to show, lock them in place, start minimized, put everything back |
| Look | 10 themes (Dark, Light, Midnight, Forest, Rose, Sunset, Purple, Mono, Rust, Glint), any part in 32 colours (panel, buttons, accent, text, hints), how see-through the cards are (100% to 60%) and how big they are (90% to 130%) |
| Games | save every game, open the saved games, copy this game, open it in lichess, Quit, and which versions of Rusty-chess and Stockfish you have |

Think time **No limit** keeps Stockfish thinking until the position changes, and
the best move, the lines and the depth keep improving while you look. It works at
Max strength; at other strengths it thinks for 2 seconds. Long think times show
the best move found so far while Stockfish keeps thinking.

Every game is saved while you play, as a PGN file in `~/Documents/Rusty-chess games`
(or `~/Rusty-chess games` if you have no Documents folder), named after the date
and time it started (in UTC). Open them in lichess, chess.com or any chess program.

Below 1320 Elo the strength is approximate: the lower it is, the more often
chess-helper suggests a worse move on purpose. Opening names come from the
lichess opening list.

To start chess-helper when you log in, add this to `~/.config/hypr/hyprland.lua`:

```lua
hl.on("hyprland.start", function ()
  hl.exec_cmd("~/.cargo/bin/chess-helper run")
end)
```

Optional: to blur what is behind the widgets, like frosted glass, add this to
`~/.config/hypr/hyprland.lua` too. Hyprland uses it when you save the file. If
Hyprland shows an error about it, remove these lines again.

```lua
hl.layer_rule({
  match = { namespace = "^chess-helper-panel$" },
  blur = true,
  ignore_alpha = 0.2,
})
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
| You do not want the widgets | start it with `chess-helper run --no-panel` |
| The widgets do not all fit | hide some in Settings, Widgets, pick a smaller Widget size in Settings, Look, or choose One panel |
| A widget is in the way | drag it somewhere else, or press Settings, Widgets, Put everything back in its place |
| Music says `No music control` | run `sudo pacman -S playerctl` |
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
| `terminal.rs` | keeps the last lines from Rusty-chess and Stockfish for the Terminal widget |
| `games.rs` | saves every game as a PGN file, copies it and opens it on lichess |
| `openings.rs` | names the opening from the moves played |
| `openings.tsv` | the names of almost 3,900 openings, from the lichess opening list (public domain) |
| `overlay.rs` | draws the brackets or arrows and the score on screen, and shows the widgets |
| `panel.rs` | the widgets around the board: where they go, what clicks do, the settings and the status |
| `widgets.rs` | draws each widget: top bar, controls, position, lines, engine, game, performance, terminal, music, notices and settings |
| `ui.rs` | the see-through cards, buttons, sliders, icons and text the widgets are made of |
| `perf.rs` | measures how fast the board is read and how much CPU and memory Rusty-chess and Stockfish use |
| `media.rs` | shows and controls the music that is playing, through playerctl |
| `ipc.rs` | lets commands like `chess-helper quit` talk to the running program |

Tests are at the bottom of the file they test.
