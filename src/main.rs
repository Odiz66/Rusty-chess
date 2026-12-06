mod calibration;
mod capture;
mod coach;
mod commands;
mod config;
mod detection;
mod engine;
mod ipc;
mod openings;
mod overlay;
mod panel;
mod tracking;

use std::io::IsTerminal;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};

use commands::*;
use config::Side;
use ipc::Command;

#[derive(Parser)]
#[command(
    name = "chess-helper",
    version,
    about = "Reads a chess board from the screen and draws Stockfish's best moves on top of it"
)]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    #[command(about = "Find the board on screen and learn the pieces from the starting position")]
    Calibrate {
        #[arg(
            long,
            help = "Click the four board corners yourself instead of finding the board automatically"
        )]
        manual: bool,
        #[arg(
            long,
            help = "Corners as \"x,y x,y x,y x,y\" (top-left, top-right, bottom-right, bottom-left)"
        )]
        corners: Option<String>,
        #[arg(
            long,
            value_enum,
            help = "Your side; normally read from the pieces at the bottom of the board"
        )]
        side: Option<Side>,
        #[arg(long, help = "Skip learning the piece templates")]
        no_learn: bool,
        #[arg(
            long,
            default_value_t = 5,
            help = "Seconds to wait before starting, so you can switch to the game"
        )]
        delay: u64,
        #[arg(
            long,
            help = "Read the screen from an image file instead of capturing it"
        )]
        image: Option<PathBuf>,
    },
    #[command(about = "Learn the piece templates from the starting position")]
    Learn {
        #[arg(
            long,
            default_value_t = 5,
            help = "Seconds to wait before capturing, so you can switch to the game"
        )]
        delay: u64,
        #[arg(
            long,
            help = "Read the screen from an image file instead of capturing it"
        )]
        image: Option<PathBuf>,
    },
    #[command(about = "Watch the board and draw the best moves on it when it is your turn")]
    Run {
        #[arg(
            long,
            help = "Only print the moves in the terminal, without the overlay"
        )]
        no_overlay: bool,
        #[arg(
            long,
            help = "Read the screen from an image file (re-read every frame) instead of capturing it"
        )]
        image: Option<PathBuf>,
        #[arg(long, help = "Do not show the panel with buttons in the corner")]
        no_panel: bool,
    },
    #[command(about = "Show or hide the move hints of the running instance")]
    Toggle,
    #[command(
        about = "Read the position from the board again; whose turn it is comes from the last move"
    )]
    Resync,
    #[command(about = "Switch the side you play and resync")]
    Flip,
    #[command(about = "Print the position the running instance is tracking")]
    Status,
    #[command(about = "Stop the running instance")]
    Quit,
    #[command(about = "Copy the position of the running instance (FEN) to the clipboard")]
    CopyFen,
    #[command(about = "Show or hide what the opponent threatens on the board")]
    Threat,
    #[command(about = "Get the newest version from GitHub, build it and restart")]
    Update,
    #[command(about = "Detect the current position once and print its FEN")]
    Detect {
        #[arg(
            long,
            help = "Save the flattened board and the foreground mask and print per-square details"
        )]
        debug: bool,
        #[arg(long, default_value = ".", help = "Directory for the debug images")]
        out: PathBuf,
        #[arg(
            long,
            help = "Read the screen from an image file instead of capturing it"
        )]
        image: Option<PathBuf>,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = match cli.command {
        Cmd::Calibrate {
            manual,
            corners,
            side,
            no_learn,
            delay,
            image,
        } => cmd_calibrate(manual, corners, side, no_learn, delay, image),
        Cmd::Learn { delay, image } => {
            let delay = if image.is_some() { 0 } else { delay };
            cmd_learn(image.as_deref(), delay)
        }
        Cmd::Run {
            no_overlay,
            image,
            no_panel,
        } => cmd_run(image, no_overlay, no_panel),
        Cmd::Toggle => cmd_client(Command::Toggle),
        Cmd::Resync => cmd_client(Command::Resync),
        Cmd::Flip => cmd_client(Command::Flip),
        Cmd::Status => cmd_client(Command::Status),
        Cmd::Quit => cmd_client(Command::Quit),
        Cmd::CopyFen => cmd_client(Command::CopyFen),
        Cmd::Threat => cmd_client(Command::Threat),
        Cmd::Update => cmd_update(),
        Cmd::Detect { debug, out, image } => cmd_detect(debug, &out, image.as_deref()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e:#}");
            if !std::io::stderr().is_terminal() {
                notify(&format!("{e:#}"), true);
            }
            ExitCode::FAILURE
        }
    }
}
