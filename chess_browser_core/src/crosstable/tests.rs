use super::sources::declared_format;
use super::*;
use crate::PgnDatabase;

fn date(text: &str) -> Option<GameDate> {
    text.parse().ok()
}

/// A game of the made-up tournament the helpers below build on.
fn game(id: u32, white: &str, black: &str, result: &str, round: &str, day: &str) -> TournamentGame {
    let side = |name: &str| TournamentSide {
        name: name.into(),
        ..Default::default()
    };
    TournamentGame {
        id,
        white: side(white),
        black: side(black),
        event: "Test Open".into(),
        site: "Lisbon POR".into(),
        date: date(day),
        round: (!round.is_empty()).then(|| round.into()),
        board: None,
        result: result.parse().unwrap(),
        moves: 60 + id,
        event_date: None,
        declared: None,
    }
}

/// Distinct surnames, so that no two count as spellings of one player.
fn player(index: usize) -> String {
    let letter = |n: usize| char::from(b'a' + (n % 26) as u8);
    format!("X{}{}son, Pat", letter(index / 26), letter(index))
}

/// Round-robin pairings by the circle method: `(round, a, b)`.
fn circle(players: usize) -> Vec<(usize, usize, usize)> {
    assert!(players.is_multiple_of(2));
    let mut pairings = Vec::new();
    for round in 0..players - 1 {
        let seat = |i: usize| {
            if i == 0 {
                0
            } else {
                (i - 1 + round) % (players - 1) + 1
            }
        };
        for board in 0..players / 2 {
            pairings.push((round + 1, seat(board), seat(players - 1 - board)));
        }
    }
    pairings
}

/// Games from `(round, white, black)`; the lower number wins.
fn games(pairings: &[(usize, usize, usize)]) -> Vec<TournamentGame> {
    pairings
        .iter()
        .enumerate()
        .map(|(id, &(round, white, black))| {
            let result = if white < black { "1-0" } else { "0-1" };
            let day = format!("2024.05.{round:02}");
            game(
                id as u32,
                &player(white),
                &player(black),
                result,
                &round.to_string(),
                &day,
            )
        })
        .collect()
}

fn table_of(games: Vec<TournamentGame>) -> Crosstable {
    let seed = games[0].clone();
    table::build(&seed, grouping::tournament_of(&seed, games))
}

#[test]
fn round_robin_is_a_grid() {
    let table = table_of(games(&circle(8)));
    assert_eq!(table.format, TournamentFormat::RoundRobin);
    assert_eq!(table.default_view, CrosstableView::Grid);
    assert_eq!(table.games.len(), 28);
    assert_eq!(table.rounds, (1..=7).collect::<Vec<_>>());
    let winner = &table.players[0];
    assert_eq!(
        (winner.name.as_str(), winner.score, winner.games),
        ("Xaason, Pat", 7.0, 7)
    );
    // Beating everyone scores the sum of their points: 28 in all, less 7.
    assert_eq!((winner.sonneborn_berger, winner.buchholz), (21.0, 21.0));
    let last = table.players.last().unwrap();
    assert_eq!(
        (last.score, last.sonneborn_berger, last.buchholz),
        (0.0, 0.0, 28.0)
    );
}

#[test]
fn double_and_unfinished_round_robins_stay_round_robins() {
    let mut double = circle(6);
    double.extend(circle(6).iter().map(|&(round, a, b)| (round + 5, b, a)));
    assert_eq!(
        table_of(games(&double)).format,
        TournamentFormat::RoundRobin
    );

    // Ten players after eight of nine rounds, then after six.
    let after = |rounds: usize| -> Vec<_> {
        circle(10)
            .into_iter()
            .filter(|&(round, ..)| round <= rounds)
            .collect()
    };
    assert_eq!(
        table_of(games(&after(8))).format,
        TournamentFormat::RoundRobin
    );
    // Six rounds could as well be a small Swiss, unless the source says so.
    let mut early = games(&after(6));
    assert_eq!(table_of(early.clone()).format, TournamentFormat::Swiss);
    early[0].declared = Some(TournamentFormat::RoundRobin);
    assert_eq!(table_of(early).format, TournamentFormat::RoundRobin);
}

#[test]
fn separate_round_robins_are_groups() {
    let mut pairings = circle(6);
    pairings.extend(circle(6).iter().map(|&(round, a, b)| (round, a + 6, b + 6)));
    let table = table_of(games(&pairings));
    assert_eq!(table.format, TournamentFormat::Groups);
    assert_eq!(table.sections.len(), 2);
    for section in &table.sections {
        assert_eq!(section.rows.len(), 6);
        assert_eq!(section.rows, section.columns);
    }
}

#[test]
fn scheveningen_has_two_sides() {
    let pairings: Vec<_> = (0..5)
        .flat_map(|round| (0..5).map(move |a| (round + 1, a, 5 + (a + round) % 5)))
        .collect();
    let table = table_of(games(&pairings));
    assert_eq!(table.format, TournamentFormat::Scheveningen);
    assert_eq!(table.default_view, CrosstableView::Grid);
    let [first, second] = &table.sections[..] else {
        panic!("two sections, not {}", table.sections.len());
    };
    assert_eq!(
        (&first.rows, &first.columns),
        (&second.columns, &second.rows)
    );
    assert_eq!(first.rows.len(), 5);
}

/// Seven rounds among 40 players without a rematch.
fn swiss() -> Vec<(usize, usize, usize)> {
    circle(40)
        .into_iter()
        .filter(|&(round, ..)| round <= 7)
        .collect()
}

#[test]
fn swiss_lists_rounds() {
    let table = table_of(games(&swiss()));
    assert_eq!(table.format, TournamentFormat::Swiss);
    assert_eq!(table.default_view, CrosstableView::Swiss);
    assert_eq!(table.rounds.len(), 7);
}

#[test]
fn swiss_without_rounds_falls_back_to_scores() {
    let mut games = games(&swiss());
    for game in &mut games {
        game.round = None;
    }
    let table = table_of(games);
    assert_eq!(table.format, TournamentFormat::Unknown);
    assert_eq!(table.default_view, CrosstableView::Scores);
    assert!(!table.views.contains(&CrosstableView::Swiss));
    assert_eq!(table.players.len(), 40);
}

/// Two-game mini-matches among `field`; the lower number goes through.
fn knockout(mut field: Vec<usize>, third_place: bool) -> Vec<(usize, usize, usize)> {
    let mut pairings = Vec::new();
    let mut round = 1;
    while field.len() > 1 {
        let half = field.len() / 2;
        for i in 0..half {
            let (a, b) = (field[i], field[field.len() - 1 - i]);
            pairings.extend([(round, a, b), (round, b, a)]);
        }
        if third_place && field.len() == 2 {
            pairings.extend([(round, 2, 3), (round, 3, 2)]);
        }
        field.truncate(half);
        round += 1;
    }
    pairings
}

#[test]
fn knockouts_are_recognized() {
    for (players, third_place) in [(4, false), (4, true), (16, false), (64, true)] {
        let table = table_of(games(&knockout((0..players).collect(), third_place)));
        assert_eq!(
            table.format,
            TournamentFormat::Knockout,
            "{players} {third_place}"
        );
        assert_eq!(table.default_view, CrosstableView::Knockout);
        // The lower number always wins, so they come in this order; those
        // beaten in the semi-finals only if they played on.
        let best = if third_place { 4 } else { 2 };
        for (at, found) in table.players.iter().take(best).enumerate() {
            assert_eq!(found.name, player(at));
        }
    }
}

/// `Quarter-finals: 4`, with the ties between losers after a plus.
fn stages(table: &Crosstable) -> Vec<String> {
    let knockout = table.knockout.as_ref().expect("a bracket");
    let count = |stage: usize, secondary: bool| {
        let ties = knockout.ties.iter();
        ties.filter(|tie| tie.stage as usize == stage && tie.secondary == secondary)
            .count()
    };
    knockout
        .stages
        .iter()
        .enumerate()
        .map(|(at, title)| match (count(at, false), count(at, true)) {
            (ties, 0) => format!("{title}: {ties}"),
            (ties, others) => format!("{title}: {ties}+{others}"),
        })
        .collect()
}

#[test]
fn brackets_have_stages() {
    let full = knockout((0..16).collect(), true);
    let expected = [
        "Round 1: 8",
        "Quarter-finals: 4",
        "Semi-finals: 2",
        "Final: 1+1",
    ];
    let table = table_of(games(&full));
    assert_eq!(stages(&table), expected);
    let ties = &table.knockout.as_ref().unwrap().ties;
    // Every winner goes on to a tie one stage later that has it as a side.
    for tie in ties.iter().filter(|tie| tie.stage < 3) {
        let next = &ties[tie.next.unwrap() as usize];
        assert_eq!(next.stage, tie.stage + 1);
        assert!(next.encounter.sides.contains(&tie.encounter.sides[0]));
        assert_eq!(tie.encounter.points, [2.0, 0.0]);
        assert_eq!(tie.encounter.games.len(), 2);
    }
    let last = &ties[ties.len() - 1];
    assert!(last.third_place && last.next.is_none());
    assert_eq!(last.encounter.sides, [2, 3]);

    // The match for third place in a round of its own, before the final.
    let shifted: Vec<_> = full
        .iter()
        .map(|&(round, a, b)| (round + usize::from(round == 4 && a + b == 1), a, b))
        .collect();
    assert_eq!(stages(&table_of(games(&shifted))), expected);

    // Without rounds the days tell the stages, and without either who beat
    // whom does.
    let mut undated = games(&knockout((0..16).collect(), false));
    for game in &mut undated {
        game.round = None;
    }
    assert_eq!(stages(&table_of(undated.clone()))[..3], expected[..3]);
    for game in &mut undated {
        game.date = date("1974.??.??");
        game.declared = Some(TournamentFormat::Knockout);
    }
    assert_eq!(stages(&table_of(undated))[..3], expected[..3]);
}

#[test]
fn unfinished_brackets_and_byes() {
    // Sixteen players after two stages: the four winners are still in.
    let mut running = knockout((0..16).collect(), false);
    running.retain(|&(round, ..)| round <= 2);
    assert_eq!(
        stages(&table_of(games(&running))),
        ["Round 1: 8", "Quarter-finals: 4"]
    );

    // No semi-finals in the database, as the round numbers show.
    let mut gap = knockout((0..32).collect(), false);
    gap.retain(|&(round, ..)| round != 4);
    let mut gap = games(&gap);
    gap[0].declared = Some(TournamentFormat::Knockout);
    assert_eq!(
        stages(&table_of(gap)),
        ["Round 1: 16", "Round 2: 8", "Quarter-finals: 4", "Final: 1"]
    );

    // The first four enter in the second round.
    let mut byes = vec![
        (1, 4, 11),
        (1, 11, 4),
        (1, 5, 10),
        (1, 10, 5),
        (1, 6, 9),
        (1, 9, 6),
        (1, 7, 8),
        (1, 8, 7),
    ];
    byes.extend(
        knockout((0..8).collect(), false)
            .iter()
            .map(|&(round, a, b)| (round + 1, a, b)),
    );
    assert_eq!(
        stages(&table_of(games(&byes))),
        [
            "Round 1: 4",
            "Quarter-finals: 4",
            "Semi-finals: 2",
            "Final: 1"
        ]
    );
}

#[test]
fn drawn_ties_are_settled_by_what_followed() {
    let mut drawn = games(&knockout((0..8).collect(), true));
    for game in &mut drawn {
        let semi_final = [player(0), player(3)];
        let first = [player(0), player(7)];
        for pair in [semi_final, first] {
            if pair.contains(&game.white.name) && pair.contains(&game.black.name) {
                game.result = GameResult::Draw;
            }
        }
    }
    let table = table_of(drawn);
    assert!(
        table
            .knockout
            .as_ref()
            .unwrap()
            .ties
            .iter()
            .all(|t| t.decided)
    );
    assert_eq!(table.players[0].name, player(0));
    assert_eq!(
        stages(&table),
        ["Quarter-finals: 4", "Semi-finals: 2", "Final: 1+1"]
    );
}

#[test]
fn losers_may_come_back() {
    // Four players, double elimination: the loser of the winners' final
    // returns to the grand final.
    let pairings = [
        (1, 0, 3),
        (1, 1, 2),
        (2, 0, 1),
        (2, 2, 3),
        (3, 1, 2),
        (4, 0, 1),
    ];
    let twice: Vec<_> = pairings
        .iter()
        .flat_map(|&(round, a, b)| [(round, a, b), (round, b, a)])
        .collect();
    let mut games = games(&twice);
    games[0].declared = Some(TournamentFormat::Knockout);
    let meetings: Vec<_> = twice
        .iter()
        .map(|&(round, a, b)| detect::Meeting {
            sides: [a, b],
            points: if a < b { [1.0, 0.0] } else { [0.0, 1.0] },
            round: Some(round as u32),
            order: (0, round as u32),
        })
        .collect();
    let bracket = bracket::bracket(4, &meetings).unwrap();
    assert_eq!(bracket.stages, ["Round 1", "Round 2", "Round 3", "Final"]);
    let secondary: Vec<_> = bracket.ties.iter().map(|tie| tie.secondary).collect();
    assert_eq!(secondary, [false, false, false, true, true, false]);

    // Two opponents in one round is no knockout.
    let clash: Vec<_> = meetings
        .iter()
        .map(|&meeting| detect::Meeting {
            round: Some(1),
            ..meeting
        })
        .collect();
    assert_eq!(bracket::bracket(4, &clash), None);
}

#[test]
fn simultaneous_displays_are_not_knockouts() {
    let display: Vec<_> = (1..24).map(|board| (1, 0, board)).collect();
    let mut games = games(&display);
    for game in &mut games {
        game.round = None;
    }
    assert_eq!(table_of(games).format, TournamentFormat::Unknown);
}

#[test]
fn matches_have_their_own_view() {
    let pairings: Vec<_> = (1..=12)
        .map(|round| {
            if round % 2 == 0 {
                (round, 0, 1)
            } else {
                (round, 1, 0)
            }
        })
        .collect();
    let table = table_of(games(&pairings));
    assert_eq!(table.format, TournamentFormat::Match);
    assert_eq!(table.views, [CrosstableView::Match, CrosstableView::Scores]);
}

#[test]
fn fragments_claim_no_format() {
    let single = || games(&[(4, 0, 1)]);
    let table = table_of(single());
    assert_eq!(table.format, TournamentFormat::Unknown);
    assert_eq!(table.default_view, CrosstableView::Match);
    let mut declared = single();
    declared[0].declared = Some(TournamentFormat::Swiss);
    assert_eq!(table_of(declared).format, TournamentFormat::Swiss);

    // Three games in a chain, and eight scattered over an open.
    let chain = games(&[(1, 0, 1), (1, 2, 3), (2, 1, 2)]);
    assert_ne!(table_of(chain).format, TournamentFormat::Scheveningen);
    let scattered = [
        (1, 0, 1),
        (1, 2, 3),
        (2, 1, 4),
        (2, 3, 5),
        (3, 0, 6),
        (3, 2, 7),
        (4, 6, 8),
        (4, 7, 9),
    ];
    assert_eq!(
        table_of(games(&scattered)).format,
        TournamentFormat::Unknown
    );
}

/// Matches between teams of four in which the lower number wins by 3–1.
/// `(round, a, b)`; everyone always plays the same board.
fn team_games(matches: &[(usize, usize, usize)]) -> Vec<TournamentGame> {
    let mut games = Vec::new();
    for &(round, a, b) in matches {
        for board in 0..4 {
            let (mut white, mut black) = (a, b);
            if board % 2 == 1 {
                std::mem::swap(&mut white, &mut black);
            }
            let result = match (board, white < black) {
                (0 | 1, _) => "1/2-1/2",
                (_, true) => "1-0",
                (_, false) => "0-1",
            };
            let mut game = game(
                games.len() as u32,
                &player(white * 4 + board),
                &player(black * 4 + board),
                result,
                &round.to_string(),
                &format!("2024.05.{round:02}"),
            );
            game.board = Some(board as u32 + 1);
            game.white.team = Some(format!("Team {white}"));
            game.black.team = Some(format!("Team {black}"));
            games.push(game);
        }
    }
    games
}

fn team_table(table: &Crosstable) -> &TeamTable {
    table.team_table.as_ref().expect("a team table")
}

#[test]
fn team_events_need_team_tags() {
    let mut games = team_games(&circle(6));
    let table = table_of(games.clone());
    assert_eq!(table.format, TournamentFormat::Team);
    assert_eq!(table.default_view, CrosstableView::TeamGrid);
    assert!(!table.teams_missing);
    assert!(table.players.iter().all(|player| player.team.is_some()));

    for game in &mut games {
        game.event = "FRA-chT".into();
        game.white.team = None;
        game.black.team = None;
    }
    let table = table_of(games);
    assert_ne!(table.format, TournamentFormat::Team);
    assert!(table.team_table.is_none() && table.teams_missing);
}

#[test]
fn team_matches_are_put_together() {
    let mut games = team_games(&circle(6));
    // Any order in the database will do.
    games.reverse();
    let table = table_of(games);
    let teams = team_table(&table);
    assert_eq!(teams.format, TournamentFormat::RoundRobin);
    assert_eq!((teams.matches.len(), teams.rounds.len()), (15, 5));
    assert_eq!(teams.sections.len(), 1);
    let first = &teams.teams[0];
    assert_eq!(
        (first.name.as_str(), first.wins, first.match_points),
        ("Team 0", 5, 10)
    );
    assert_eq!(first.board_points, 15.0);
    let lineup: Vec<_> = first
        .players
        .iter()
        .map(|&at| table.players[at as usize].name.clone())
        .collect();
    assert_eq!(lineup, [0, 1, 2, 3].map(player));
    for m in &teams.matches {
        let own = |name: &str| teams.teams.iter().position(|team| team.name == name);
        for (board, &game) in m.encounter.games.iter().enumerate() {
            let game = &table.games[game as usize];
            let white = &table.players[game.white as usize];
            assert_eq!(game.round, Some(m.round));
            // White on the first board, Black on the second, and so on.
            let team = own(white.team.as_deref().unwrap()).unwrap() as u32;
            assert!(m.encounter.sides.contains(&team));
            assert!((0..6).any(|team| white.name == player(team * 4 + board)));
        }
    }
}

#[test]
fn teams_play_every_format() {
    let swiss: Vec<_> = circle(40)
        .into_iter()
        .filter(|&(round, ..)| round <= 7)
        .collect();
    let table = table_of(team_games(&swiss));
    assert_eq!(team_table(&table).format, TournamentFormat::Swiss);
    assert_eq!(table.default_view, CrosstableView::TeamRounds);

    let single: Vec<_> = knockout((0..8).collect(), true)
        .into_iter()
        .step_by(2)
        .collect();
    let table = table_of(team_games(&single));
    assert_eq!(table.format, TournamentFormat::Team);
    assert_eq!(table.default_view, CrosstableView::Knockout);
    assert_eq!(
        stages(&table),
        ["Quarter-finals: 4", "Semi-finals: 2", "Final: 1+1"]
    );
    // The same with a drawn semi-final.
    let mut drawn = team_games(&single);
    for game in &mut drawn[16..20] {
        game.result = GameResult::Draw;
    }
    assert_eq!(
        stages(&table_of(drawn))[1..],
        ["Semi-finals: 2", "Final: 1+1"]
    );
    let tie = &table.knockout.as_ref().unwrap().ties[0];
    assert_eq!(tie.encounter.points, [3.0, 1.0]);
    assert_eq!(tie.encounter.games.len(), 4);
    assert_eq!(team_table(&table).teams[2].name, "Team 2");

    // Two teams face each other player by player.
    let table = table_of(team_games(&[(1, 0, 1), (2, 1, 0)]));
    assert_eq!(table.default_view, CrosstableView::Grid);
    assert_eq!(table.sections[0].title.as_deref(), Some("Team 0"));
    assert_eq!(table.sections[0].rows, table.sections[1].columns);
}

#[test]
fn rounds_within_team_matches_do_not_split_them() {
    // Every match on a day of its own, each board numbered as a round.
    let mut games = team_games(&circle(6));
    for (index, game) in games.iter_mut().enumerate() {
        game.round = Some((index % 4 + 1).to_string());
    }
    let table = table_of(games);
    let teams = team_table(&table);
    assert_eq!(teams.matches.len(), 15);
    assert!(teams.matches.iter().all(|m| m.encounter.games.len() == 4));
    assert_eq!(teams.rounds, [1, 2, 3, 4, 5]);
}

#[test]
fn mistakes_in_team_tags_are_repaired() {
    let clean = table_of(team_games(&circle(8)));
    let points = |table: &Crosstable| -> Vec<_> {
        let teams = team_table(table).teams.iter();
        teams
            .map(|team| (team.match_points, team.board_points))
            .collect()
    };
    let retag = |change: &dyn Fn(&str, &mut Option<String>, usize)| {
        let mut games = team_games(&circle(8));
        for game in &mut games {
            let round = game.round.as_deref().unwrap().parse().unwrap();
            for side in [&mut game.white, &mut game.black] {
                change(&side.name, &mut side.team, round);
            }
        }
        table_of(games)
    };
    let renamed = |from: &'static str, to: &'static str| {
        move |team: &mut Option<String>| {
            if team.as_deref() == Some(from) {
                *team = Some(to.into());
            }
        }
    };

    // A new name from the fifth round on, one player's private spelling,
    // and a player listed for another club all season.
    let sponsor = retag(&|_, team, round| {
        if round > 4 {
            renamed("Team 2", "Sponsored 2")(team);
        }
    });
    let spelling = retag(&|name, team, _| {
        if name == player(9) {
            renamed("Team 2", "Team2x")(team);
        }
    });
    let wrong_club = retag(&|name, team, _| {
        if name == player(9) {
            renamed("Team 2", "Team 6")(team);
        }
    });
    for (what, table) in [
        ("sponsor", &sponsor),
        ("spelling", &spelling),
        ("club", &wrong_club),
    ] {
        assert_eq!(team_table(table).matches.len(), 28, "{what}");
        let at = table.players.iter().find(|p| p.name == player(9)).unwrap();
        assert_eq!(at.team.as_deref(), Some("Team 2"), "{what}");
    }
    assert_eq!(points(&sponsor), points(&clean));
    assert_eq!(points(&spelling), points(&clean));
    // Only the player's game against the wrong club itself is lost.
    let boards = |table: &Crosstable| -> usize {
        let matches = team_table(table).matches.iter();
        matches.map(|m| m.encounter.games.len()).sum()
    };
    assert_eq!(boards(&wrong_club), boards(&clean) - 1);

    // Games of another division, which name no teams.
    let mut games = team_games(&circle(8));
    // None of these teams meet in the first round.
    for (id, (white, black)) in [(0, 4), (8, 12), (5, 10)].into_iter().enumerate() {
        let (white, black) = (player(white), player(black));
        games.push(game(
            900 + id as u32,
            &white,
            &black,
            "1-0",
            "1",
            "2024.05.01",
        ));
    }
    let table = table_of(games);
    assert_eq!(team_table(&table).matches.len(), 28);
    assert_eq!(points(&table), points(&clean));
}

#[test]
fn olympiads_have_their_own_ranking() {
    let table = |event: &str, year: u16| {
        // Team 0 wins twice by a point, team 1 once by four; the rest are
        // drawn matches.
        let matches = [
            (1, 0, 2),
            (1, 1, 3),
            (2, 0, 3),
            (2, 1, 2),
            (3, 0, 1),
            (3, 2, 3),
        ];
        let mut games = team_games(&matches);
        for (index, game) in games.iter_mut().enumerate() {
            game.event = event.into();
            game.date = date(&format!("{year}.05.0{}", index / 8 + 1));
            let ours = |side: &TournamentSide| matches!(side.team.as_deref(), Some("Team 1"));
            game.result = match (index / 4, index % 4) {
                (0 | 2, 3) => game.result,
                (0 | 2, _) => GameResult::Draw,
                (1, _) if ours(&game.white) => GameResult::WhiteWins,
                (1, _) => GameResult::BlackWins,
                _ => GameResult::Draw,
            };
        }
        table_of(games)
    };
    let first = |table: &Crosstable| team_table(table).teams[0].name.clone();
    assert_eq!(first(&table("Manila ol (Men)", 1992)), "Team 1");
    assert_eq!(first(&table("42nd Olympiad 2016", 2016)), "Team 0");
    assert_eq!(first(&table("TCh-EUR", 1992)), "Team 0");
}

#[test]
fn stage_names_in_team_tags_are_not_teams() {
    let mut games = games(&knockout((0..8).collect(), false));
    for game in &mut games {
        game.white.team = Some("Finals".into());
        game.black.team = Some("Finals".into());
    }
    assert_eq!(table_of(games).format, TournamentFormat::Knockout);
}

#[test]
fn team_event_names() {
    for name in [
        "Bundesliga 0607",
        "FRA-chT",
        "POL-chT2",
        "TCh-HUN 2024",
        "Thessaloniki ol (Men)",
        "44th Olympiad 2022",
        "FIDE World Rapid Team",
        "4NCL 2022-23",
        "Niedersachsen-Hessen tt",
    ] {
        assert!(table::suggests_teams(name), "{name}");
    }
    for name in [
        "Wch U20",
        "Dortmund op-A",
        "Tata Steel Masters",
        "Oleg Memorial",
        "BCF-ch",
        "Hotel Ollie Open",
        "Chtchelkovo Open",
    ] {
        assert!(!table::suggests_teams(name), "{name}");
    }
}

#[test]
fn editions_of_one_event_stay_apart() {
    let mut all = games(&circle(6));
    let first = all.len();
    for mut game in games(&circle(6)) {
        game.id += 100;
        game.date = date(&format!("2025.05.{:02}", game.date.unwrap().day.unwrap()));
        all.push(game);
    }
    let table = table_of(all);
    assert_eq!(table.games.len(), first);
    assert_eq!(table.date_to.as_deref(), Some("2024.05.05"));
}

#[test]
fn different_events_with_one_name_stay_apart() {
    let mut all = games(&circle(6));
    let here = all.len();
    let elsewhere: Vec<_> = circle(6)
        .iter()
        .map(|&(round, a, b)| (round, a + 20, b + 20))
        .collect();
    for mut game in games(&elsewhere) {
        game.id += 100;
        game.site = "Oslo NOR".into();
        all.push(game);
    }
    assert_eq!(table_of(all).games.len(), here);
}

#[test]
fn a_season_over_several_towns_is_one_tournament() {
    let mut all = games(&circle(8));
    for game in &mut all {
        let round: u32 = game.round.as_deref().unwrap().parse().unwrap();
        // One round a month from October on, each somewhere else.
        let month = 9 + round;
        game.date = date(&format!(
            "{}.{:02}.10",
            2024 + (month - 1) / 12,
            (month - 1) % 12 + 1
        ));
        game.site = format!("Town {}", char::from(b'A' + round as u8));
    }
    let table = table_of(all);
    assert_eq!(table.games.len(), 28);
    assert_eq!(table.date_from.as_deref(), Some("2024.10.10"));
    assert_eq!(table.date_to.as_deref(), Some("2025.04.10"));
}

#[test]
fn links_as_sites_do_not_split_a_tournament() {
    let mut all = games(&circle(6));
    for game in &mut all {
        if game.id % 2 == 0 {
            game.site = format!("https://lichess.org/{}", game.id);
        }
    }
    let table = table_of(all);
    assert_eq!(table.games.len(), 15);
    assert_eq!(table.site, "Lisbon POR");
}

#[test]
fn start_dates_separate_and_join() {
    // A weekly event with the same players: only the start date tells.
    let mut weekly = Vec::new();
    for week in 0..3u32 {
        for mut game in games(&circle(6)) {
            game.id += week * 100;
            game.date = date(&format!("2024.05.{:02}", 1 + week * 7));
            game.event_date = Some(format!("2024.05.{:02}", 1 + week * 7));
            weekly.push(game);
        }
    }
    assert_eq!(table_of(weekly).games.len(), 15);

    // One season interrupted for half a year.
    let mut paused = games(&circle(6));
    for game in &mut paused {
        game.event_date = Some("2020.02.01".into());
        let late = game.round.as_deref() > Some("3");
        game.date = date(if late { "2020.09.10" } else { "2020.02.10" });
    }
    assert_eq!(table_of(paused).games.len(), 15);
}

#[test]
fn unnamed_events_follow_the_pairings() {
    let mut all = games(&circle(6));
    let here = all.len();
    // The same place and days, but nobody in common.
    let others: Vec<_> = circle(6)
        .iter()
        .map(|&(round, a, b)| (round, a + 20, b + 20))
        .collect();
    all.extend(games(&others).into_iter().map(|mut game| {
        game.id += 100;
        game
    }));
    // The same players a month later.
    all.extend(games(&circle(6)).into_iter().map(|mut game| {
        game.id += 200;
        game.date = date(&format!("2024.06.{:02}", game.date.unwrap().day.unwrap()));
        game
    }));
    for game in &mut all {
        game.event = "?".into();
    }
    let table = table_of(all);
    assert!(table.unnamed_event);
    assert_eq!(table.event, "");
    assert_eq!(table.games.len(), here);
    assert_eq!(table.default_view, CrosstableView::Scores);
    assert!(table.views.contains(&CrosstableView::Grid));
}

#[test]
fn event_names_without_letters_name_nothing() {
    for name in ["", "?", "-", "1422", "???"] {
        assert!(is_unnamed(name), "{name}");
    }
    for name in ["A", "Мемориал", "1. Bundesliga"] {
        assert!(!is_unnamed(name), "{name}");
    }
}

#[test]
fn spellings_of_one_player_are_joined() {
    let mut all = vec![
        game(
            0,
            "Carlsen, Magnus",
            "Müller, Jan",
            "1-0",
            "1",
            "2024.05.01",
        ),
        game(1, "Carlsen,M", "Polgar, Judit", "1-0", "2", "2024.05.02"),
        game(2, "Muller, J", "Polgar, Zsuzsa", "1-0", "2", "2024.05.02"),
        game(
            3,
            "Polgar, Judit",
            "Polgar, Zsuzsa",
            "1-0",
            "3",
            "2024.05.03",
        ),
        // Transliterations have only the id in common.
        game(
            4,
            "Nepomniachtchi, Ian",
            "Carlsen, Magnus",
            "0-1",
            "3",
            "2024.05.03",
        ),
        game(
            5,
            "Jan Nepomnjaschtschi",
            "Müller, Jan",
            "1-0",
            "4",
            "2024.05.04",
        ),
    ];
    all[4].white.fide_id = Some(4168119);
    all[5].white.fide_id = Some(4168119);
    let table = table_of(all);
    let mut names: Vec<_> = table
        .players
        .iter()
        .map(|player| player.name.as_str())
        .collect();
    names.sort_unstable();
    assert_eq!(
        names,
        [
            "Carlsen, Magnus",
            "Jan Nepomnjaschtschi",
            "Müller, Jan",
            "Polgar, Judit",
            "Polgar, Zsuzsa"
        ]
    );
}

#[test]
fn ambiguous_names_stay_apart() {
    let namesakes = |fide: [Option<u32>; 2]| {
        let mut all = vec![
            game(0, "Li, Wei", "Ding, Liren", "1-0", "1", "2024.05.01"),
            game(1, "Li, Wei", "Wang, Hao", "1-0", "1", "2024.05.01"),
        ];
        all[0].white.fide_id = fide[0];
        all[1].white.fide_id = fide[1];
        table_of(all).players.len()
    };
    assert_eq!(namesakes([Some(1), Some(2)]), 4);
    assert_eq!(namesakes([Some(1), None]), 3);

    // "Polgar, J" could be either sister named J, so it is neither.
    let table = table_of(vec![
        game(0, "Polgar, J", "Ding, Liren", "1-0", "1", "2024.05.01"),
        game(1, "Polgar, Judit", "Wang, Hao", "1-0", "2", "2024.05.02"),
        game(2, "Polgar, Jana", "Wang, Hao", "1-0", "3", "2024.05.03"),
    ]);
    assert_eq!(table.players.len(), 5);

    // Someone who played "Polgar, Judit" can't be her.
    let table = table_of(vec![game(
        0,
        "Polgar, J",
        "Polgar, Judit",
        "1-0",
        "1",
        "2024.05.01",
    )]);
    assert_eq!(table.players.len(), 2);
}

#[test]
fn copies_are_dropped_and_rematches_kept() {
    let mut all = games(&circle(6));
    for mut copy in games(&circle(6)) {
        copy.id += 100;
        copy.round = Some(format!("{}.3", copy.round.unwrap()));
        copy.white.elo = Some(2500);
        all.push(copy);
    }
    let table = table_of(all);
    assert_eq!((table.games.len(), table.duplicates), (15, 15));
    // The seed was the poorer copy; its id must still be in the table.
    assert!(table.games.iter().any(|game| game.id == table.seed_game));
    assert!(table.games.iter().filter(|game| game.id >= 100).count() == 14);

    // Two drawn games of equal length in different rounds are two games.
    let mut rematch = vec![
        game(0, "A, A", "B, B", "1/2-1/2", "1", "2024.05.01"),
        game(1, "A, A", "B, B", "1/2-1/2", "3", "2024.05.02"),
        game(2, "A, A", "B, B", "1/2-1/2", "3", "2024.05.09"),
    ];
    for game in &mut rematch {
        game.moves = 40;
    }
    assert_eq!(table_of(rematch).games.len(), 3);
}

#[test]
fn cut_short_copies_are_dropped() {
    let mut pair = vec![
        game(0, "A, A", "B, B", "1/2-1/2", "4.3", "2024.05.01"),
        game(1, "A, A", "B, B", "1/2-1/2", "4.3", "2024.05.01"),
    ];
    pair[0].moves = 35;
    pair[1].moves = 79;
    let table = table_of(pair.clone());
    assert_eq!((table.games.len(), table.duplicates), (1, 1));
    // Without the board it could be the second game of a blitz pairing.
    pair[1].round = Some("4".into());
    assert_eq!(table_of(pair).games.len(), 2);
}

#[test]
fn copies_reveal_a_second_name() {
    let mut all = games(&circle(6));
    let first: Vec<_> = all.iter().take(6).cloned().collect();
    for mut copy in first {
        copy.id += 100;
        for side in [&mut copy.white, &mut copy.black] {
            if side.name == player(3) {
                side.name = "Wrongly Expanded, Zed".into();
            }
        }
        all.push(copy);
    }
    let table = table_of(all.clone());
    assert_eq!((table.players.len(), table.games.len()), (6, 15));

    // Another game in one of the rounds makes it somebody else.
    let mut other = game(
        200,
        "Wrongly Expanded, Zed",
        "Newcomer, N",
        "1-0",
        "3",
        "2024.05.03",
    );
    other.moves = 21;
    all.push(other);
    assert_eq!(table_of(all).players.len(), 8);
}

#[test]
fn games_without_a_result_do_not_score() {
    let mut all = games(&circle(4));
    all[0].result = GameResult::Unknown;
    let table = table_of(all);
    assert_eq!(table.games.len(), 6);
    let played: u32 = table.players.iter().map(|player| player.games).sum();
    assert_eq!(played, 10);
    let points: f64 = table.players.iter().map(|player| player.score).sum();
    assert_eq!(points, 5.0);
}

#[test]
fn performance_uses_rated_opponents() {
    let mut all = vec![
        game(0, "A, A", "B, B", "1-0", "1", "2024.05.01"),
        game(1, "C, C", "A, A", "1-0", "2", "2024.05.02"),
        game(2, "A, A", "D, D", "1-0", "3", "2024.05.03"),
    ];
    all[0].black.elo = Some(2400);
    all[1].white.elo = Some(2600);
    let table = table_of(all);
    let a = table
        .players
        .iter()
        .find(|player| player.name == "A, A")
        .unwrap();
    assert_eq!((a.score, a.performance), (2.0, Some(2500)));
    let b = table
        .players
        .iter()
        .find(|player| player.name == "B, B")
        .unwrap();
    assert_eq!(b.performance, None);
}

#[test]
fn rounds_are_read_from_many_spellings() {
    let round = |text| {
        let round = parse_round(Some(text));
        (round.major, round.minor)
    };
    assert_eq!(round("7"), (Some(7), None));
    assert_eq!(round(" 7.12 "), (Some(7), Some(12)));
    assert_eq!(round("7.2.1"), (Some(7), Some(2)));
    assert_eq!(round("1,3"), (Some(1), Some(3)));
    assert_eq!(round("?.3"), (None, Some(3)));
    assert_eq!(round("-"), (None, None));
    assert_eq!(round("0"), (None, None));
}

#[test]
fn declared_formats() {
    use TournamentFormat::*;
    for (text, format) in [
        ("swiss (rapid)", Some(Swiss)),
        ("k.o.", Some(Knockout)),
        ("KO (blitz)", Some(Knockout)),
        ("tourn", Some(RoundRobin)),
        ("team-tourn", Some(Team)),
        ("schev", Some(Scheveningen)),
        ("Rapid", None),
    ] {
        assert_eq!(declared_format(text), format, "{text}");
    }
}

#[test]
fn day_numbers_count_days() {
    assert_eq!(day_number(date("1970.01.01")), Some(0));
    assert_eq!(day_number(date("2000.03.01")), Some(11_017));
    assert_eq!(
        day_number(date("2024.03.01")).unwrap() - day_number(date("2024.02.28")).unwrap(),
        2
    );
    assert_eq!(day_number(date("2024.03.??")), None);
}

// -- The three kinds of database -------------------------------------------

/// A four-player round robin as PGN, with one extra event in the file.
fn sample_pgn() -> String {
    let mut text = String::new();
    let mut add =
        |event: &str, round: usize, white: &str, black: &str, result: &str, tags: &str| {
            text.push_str(&format!(
                "[Event \"{event}\"]\n[Site \"Lisbon POR\"]\n[Date \"2024.05.{round:02}\"]\n\
             [Round \"{round}\"]\n[White \"{white}\"]\n[Black \"{black}\"]\n[Result \"{result}\"]\n\
             [WhiteElo \"2500\"]\n[BlackElo \"2400\"]\n{tags}\n{moves} {result}\n\n",
                // Databases drop a game that repeats players and moves.
                moves = if event == "Another" {
                    "1. d4 d5"
                } else {
                    "1. e4 e5 2. Nf3 Nc6"
                },
            ));
        };
    for (round, a, b) in circle(4) {
        let result = if a < b { "1-0" } else { "0-1" };
        add(
            "Test \\\"Cup\\\"",
            round,
            &player(a),
            &player(b),
            result,
            "[EventDate \"2024.05.01\"]\n[Board \"3\"]\n",
        );
    }
    add("Another", 1, &player(0), &player(1), "0-1", "");
    text
}

fn check_sample<S: TournamentSource>(db: &S) {
    let table = crosstable(db, 2).unwrap();
    assert_eq!(table.format, TournamentFormat::RoundRobin);
    assert_eq!((table.games.len(), table.players.len()), (6, 4));
    assert_eq!(table.seed_game, 2);
    assert_eq!(table.players[0].score, 3.0);
    assert_eq!(crosstable(db, 6).unwrap().games.len(), 1);
    assert!(crosstable(db, 99).is_err());
}

#[test]
fn pgn_files_have_crosstables() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sample.pgn");
    std::fs::write(&path, sample_pgn()).unwrap();
    let db = PgnDatabase::open(&path).unwrap();
    check_sample(&db);
    let row = db.tournament_game(0).unwrap().unwrap();
    assert_eq!(row.event_date.as_deref(), Some("2024.05.01"));
    assert_eq!(row.board, Some(3));
}

#[test]
fn cbdb_databases_have_crosstables() {
    let dir = tempfile::tempdir().unwrap();
    let pgn = dir.path().join("sample.pgn");
    std::fs::write(&pgn, sample_pgn()).unwrap();
    let mut db = crate::Database::create(crate::testutil::temp_db()).unwrap();
    db.ingest_pgn(&pgn).unwrap();
    check_sample(&db);
    let row = db.tournament_game(0).unwrap().unwrap();
    assert_eq!(row.event_date.as_deref(), Some("2024.05.01"));
    assert_eq!(row.board, Some(3));

    // Deleted games are neither shown nor openable.
    db.delete_game(crate::CbdbGameId(0)).unwrap();
    assert_eq!(crosstable(&db, 2).unwrap().games.len(), 5);
    assert!(crosstable(&db, 0).is_err());
}

#[test]
fn chessbase_databases_have_crosstables() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/cbh_annotation/TestBase.cbh");
    let db = crate::ChessbaseDb::open(&path).unwrap();
    let id = db.all_game_ids()[0];
    let table = crosstable(&db, id).unwrap();
    assert!(table.games.iter().any(|game| game.id == id));
}
