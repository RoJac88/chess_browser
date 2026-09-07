use chess_browser_core::{PositionMatch, Result};

pub(crate) fn format_match_line(m: &PositionMatch) -> String {
    if m.ply == 0 {
        format!("Game {}, ply 0 (initial)", m.game_id.0)
    } else {
        let move_num = (m.ply - 1) / 2 + 1;
        let is_white = (m.ply - 1).is_multiple_of(2);
        if is_white {
            format!("Game {}, after {move_num}. (ply {})", m.game_id.0, m.ply)
        } else {
            format!(
                "Game {}, after {move_num}... (ply {})",
                m.game_id.0, m.ply
            )
        }
    }
}

pub(crate) fn display_matches(matches: &[PositionMatch]) -> Result<()> {
    if matches.is_empty() {
        println!("Found 0 occurrences");
        return Ok(());
    }

    let match_count = matches.len();
    println!("Found {match_count} occurrences:");

    for m in matches {
        println!("  {}", format_match_line(m));
    }

    Ok(())
}

pub(crate) fn format_bytes(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = 1024 * KB;
    const GB: u64 = 1024 * MB;
    if bytes < KB {
        format!("{bytes} B")
    } else if bytes < MB {
        format!("{:.1} KB", bytes as f64 / KB as f64)
    } else if bytes < GB {
        format!("{:.1} MB", bytes as f64 / MB as f64)
    } else {
        format!("{:.1} GB", bytes as f64 / GB as f64)
    }
}
