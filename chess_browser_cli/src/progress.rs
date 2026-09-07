use std::io::{IsTerminal, Write};

use chess_browser_core::{Database, Result};

pub(crate) fn attach_rebuild_progress(db: &mut Database) {
    db.set_rebuild_observer(Some(Box::new(|progress| {
        eprint!(
            "\r  rebuilding… {}/{} games, {} segment(s) flushed   ",
            progress.games_done, progress.games_total, progress.segments_flushed
        );
        std::io::stderr().flush()?;
        Ok(())
    })));
}

pub(crate) fn finish_rebuild_progress() {
    eprintln!();
}

pub(crate) fn confirm_or_yes(yes: bool, prompt: &str) -> Result<()> {
    if yes {
        return Ok(());
    }
    if !std::io::stdin().is_terminal() {
        return Err(chess_browser_core::ChessBrowserError::Other(
            "refusing to proceed without --yes when stdin is not a terminal".into(),
        ));
    }
    print!("{prompt} [y/N] ");
    std::io::stdout().flush()?;
    let mut answer = String::new();
    std::io::stdin().read_line(&mut answer)?;
    if answer.trim().eq_ignore_ascii_case("y") || answer.trim().eq_ignore_ascii_case("yes") {
        Ok(())
    } else {
        Err(chess_browser_core::ChessBrowserError::Other(
            "aborted by user".into(),
        ))
    }
}
