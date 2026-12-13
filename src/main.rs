mod cli;
mod editor;
mod screen;

use clap::Parser;
use crossterm::{cursor, event, execute, terminal};
use std::{io, process::ExitCode};

fn main() -> ExitCode {
    let file = cli::Args::parse().file;
    match editor::Editor::open(&file).and_then(run) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("gitvim: {}: {error}", file.display());
            ExitCode::FAILURE
        }
    }
}

fn restore() -> io::Result<()> {
    let result = execute!(io::stderr(), cursor::Show, event::DisableBracketedPaste, terminal::LeaveAlternateScreen);
    terminal::disable_raw_mode()?;
    result
}

fn run(mut editor: editor::Editor) -> io::Result<ExitCode> {
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = restore();
        hook(info);
    }));
    terminal::enable_raw_mode()?;
    let result = (|| {
        execute!(io::stderr(), terminal::EnterAlternateScreen, event::EnableBracketedPaste)?;
        loop {
            screen::draw(&mut editor, terminal::size()?, &mut io::stderr().lock())?;
            if let Some(code) = editor.handle(event::read()?) {
                return Ok(code);
            }
        }
    })();
    restore()?;
    result
}
