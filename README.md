# Rusty-chess

Shows the best chess move with corner brackets on top of any chess board on your screen
(RoChess in Roblox, chess.com, lichess and others). Written in Rust for Linux, powered by
Stockfish 19 and made with Claude Code.
Only use it against bots or friends who know.

## 1. Install

Copy this into a terminal and press Enter. Type your password and answer the
questions when asked:

```fish
sudo pacman -S --needed git rustup slurp grim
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
window. Click it to open the panel. To move it, hold an empty spot of the panel
(or the folded button) and drag it anywhere; it stays on top and remembers
where you leave it.

The panel shows whose move it is, the best move and the score, with an eval bar
next to it: your colour fills it from the bottom, and it rises when you are
winning, like the bar on chess.com.

| Button | Does |
|---|---|
| Stop / Start | stop or start watching the board |
| Hints on / off | show or hide the brackets |
| Resync | read the board again |
| Flip side | switch white and black |
| Calibrate | find the board and learn the pieces (show the starting position first) |
| Settings | three tabs: **Engine** (strength from 600 to 3000 Elo or Max, think time, threads, memory), **Colours** (themes, and a palette for the panel, buttons, accent, text and hints), **Panel** (score badge, start folded, put the panel back in the top right, Quit) |

Settings are saved straight away. The arrow at the top folds the panel back
into the small button. Below 1320 Elo the strength is approximate: the lower
it is, the more often chess-helper suggests a worse move on purpose.

To start chess-helper when you log in, add this to `~/.config/hypr/hyprland.lua`:

```lua
hl.on("hyprland.start", function ()
  hl.exec_cmd("~/.cargo/bin/chess-helper run")
end)
```

## 4. Hotkeys

Add this to the end of `~/.config/hypr/hyprland.lua`:

```lua
local chess = "~/.cargo/bin/chess-helper"
hl.bind("SUPER + 6", hl.dsp.exec_cmd(chess .. " run"))
hl.bind("SUPER + 7", hl.dsp.exec_cmd(chess .. " toggle"))
hl.bind("SUPER + 8", hl.dsp.exec_cmd(chess .. " resync"))
hl.bind("SUPER + 9", hl.dsp.exec_cmd(chess .. " flip"))
hl.bind("SUPER + 0", hl.dsp.exec_cmd(chess .. " quit"))
```

In the same file change `for i = 1, 10` to `for i = 1, 5`, because SUPER + 6 to 0
were workspace keys. Then run `hyprctl reload`.

| Keys | Does |
|---|---|
| SUPER + 6 | start |
| SUPER + 7 | show or hide the hints |
| SUPER + 8 | read the board again |
| SUPER + 9 | switch white and black |
| SUPER + 0 | stop |

## If something goes wrong

| Problem | Fix |
|---|---|
| `Unknown command: chess-helper` | run `fish_add_path ~/.cargo/bin` |
| Hotkeys do nothing | check the lines in `hyprland.lua`, then `hyprctl reload` |
| Red frame and `LOST SYNC` | something covers the board; clear it and it recovers by itself, or press SUPER + 8 |
| Hints on the wrong squares | run `chess-helper calibrate` again |
| `square(s) are unreadable` after resizing the window | show the starting position (in RoChess, the lobby) and it learns the pieces again, or run `chess-helper calibrate` |
| `could not find the chess board` | run `chess-helper calibrate --manual` and click the 4 corners |
| Tilted 3D board | use `chess-helper calibrate --manual`; it may read less reliably |
| You do not want the panel | start it with `chess-helper run --no-panel` |

## Update

```fish
cargo install --git https://github.com/Odiz66/Rusty-chess --force
```

## What each file does

All the code is in `src/`:

| File | What it does |
|---|---|
| `main.rs` | reads the command you typed and runs it |
| `commands.rs` | the commands: calibrate, detect, run (the loop that watches the board) and the hotkey commands |
| `config.rs` | all settings and the config file |
| `capture.rs` | takes screenshots of the board |
| `calibration.rs` | finds the board's corners on screen |
| `detection.rs` | straightens the board and recognises the pieces |
| `tracking.rs` | follows the game move by move, using only legal moves |
| `engine.rs` | talks to Stockfish |
| `overlay.rs` | draws the brackets and the score on screen, and shows the panel |
| `panel.rs` | the panel in the corner: its buttons, settings and status |
| `ipc.rs` | lets the hotkey commands talk to the running program |

Tests are at the bottom of the file they test.
