//! Putting a knockout's games into ties and stages.
//!
//! The sides are players or, in a knockout between teams, whole teams. An
//! unbroken series of games between two sides is one tie. Its stage comes
//! from the round tags, which count stages in nearly every knockout, and
//! otherwise from the order in which the sides met.

use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap, HashSet};

use super::detect::Meeting;

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Tie {
    /// The winner first, if there is one.
    pub sides: [usize; 2],
    pub points: [f64; 2],
    /// Indexes into the meetings, in playing order.
    pub meetings: Vec<usize>,
    /// Index into [`Bracket::stages`].
    pub stage: usize,
    /// Whether the first side went through. Unknown where the score is even
    /// and nothing that followed tells.
    pub decided: bool,
    /// Between two sides that had both lost before, like the match for
    /// third place.
    pub secondary: bool,
    pub third_place: bool,
    /// The tie the winner went on to, as an index into [`Bracket::ties`].
    pub next: Option<usize>,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Bracket {
    /// The titles of the stages, first to last.
    pub stages: Vec<String>,
    /// By stage.
    pub ties: Vec<Tie>,
}

/// Stages a field may take beyond those that halve it down to a winner:
/// preliminaries, or the losers' side of a double elimination.
const SPARE_STAGES: usize = 4;

type Time = (i64, u32);

/// Builds the bracket, or returns `None` when the games don't fit one.
pub(super) fn bracket(sides: usize, meetings: &[Meeting]) -> Option<Bracket> {
    let most_stages = sides.max(2).next_power_of_two().ilog2() as usize + SPARE_STAGES;
    let rounds: Option<BTreeSet<u32>> = meetings.iter().map(|meeting| meeting.round).collect();
    let rounds = rounds.filter(|rounds| rounds.len() <= most_stages);
    let times: Vec<Time> = meetings
        .iter()
        .map(|meeting| match (&rounds, meeting.round) {
            (Some(_), Some(round)) => (i64::from(round), 0),
            _ => meeting.order,
        })
        .collect();

    let mut ties = ties_of(meetings, &times);
    let start = |tie: &Tie| times[tie.meetings[0]];
    let path = paths(sides, &ties, start);
    let titles: Vec<u32> = if rounds.is_some() {
        // A side with two opponents in one round isn't playing a knockout.
        let clashes = path
            .iter()
            .filter(|path| {
                path.windows(2)
                    .any(|pair| start(&ties[pair[0]]) == start(&ties[pair[1]]))
            })
            .count();
        if clashes * 20 > sides {
            return None;
        }
        let used: BTreeSet<Time> = ties.iter().map(start).collect();
        let used: Vec<Time> = used.into_iter().collect();
        for tie in &mut ties {
            tie.stage = used
                .binary_search(&times[tie.meetings[0]])
                .expect("every tie's start is listed");
        }
        used.iter().map(|&(round, _)| round as u32).collect()
    } else {
        let stages = stages_from_paths(sides, ties.len(), &path, most_stages)?;
        for (tie, stage) in ties.iter_mut().zip(stages) {
            tie.stage = stage;
        }
        (1..=most_stages as u32 + 1).collect()
    };
    settle(&mut ties, &path);
    let irregular = place_losers(&mut ties, &path);
    Some(arrange(
        ties,
        &titles,
        &rounds.unwrap_or_default(),
        irregular,
    ))
}

/// Collects the meetings of each pair, starting a new tie where either side
/// played someone else in between, as with a rematch in a later stage.
fn ties_of(meetings: &[Meeting], times: &[Time]) -> Vec<Tie> {
    let mut in_order: Vec<usize> = (0..meetings.len()).collect();
    in_order.sort_by_key(|&index| times[index]);
    let mut others: HashMap<usize, Vec<(Time, usize)>> = HashMap::new();
    for &index in &in_order {
        let [a, b] = meetings[index].sides;
        others.entry(a).or_default().push((times[index], b));
        others.entry(b).or_default().push((times[index], a));
    }
    let interrupted = |[a, b]: [usize; 2], from: Time, to: Time| {
        [(a, b), (b, a)].iter().any(|(side, opponent)| {
            others[side]
                .iter()
                .any(|&(time, other)| other != *opponent && from < time && time < to)
        })
    };
    let mut latest: HashMap<[usize; 2], usize> = HashMap::new();
    let mut ties: Vec<Tie> = Vec::new();
    for index in in_order {
        let Meeting { sides, points, .. } = meetings[index];
        let key = [sides[0].min(sides[1]), sides[0].max(sides[1])];
        let running = latest.get(&key).copied().filter(|&tie| {
            let last = *ties[tie].meetings.last().expect("ties have meetings");
            !interrupted(key, times[last], times[index])
        });
        let tie = running.unwrap_or_else(|| {
            ties.push(Tie {
                sides,
                points: [0.0; 2],
                meetings: Vec::new(),
                stage: 0,
                decided: false,
                secondary: false,
                third_place: false,
                next: None,
            });
            latest.insert(key, ties.len() - 1);
            ties.len() - 1
        });
        let tie = &mut ties[tie];
        tie.meetings.push(index);
        let own = usize::from(tie.sides[0] != sides[0]);
        tie.points[0] += points[own];
        tie.points[1] += points[1 - own];
    }
    ties
}

/// Each side's ties in the order it played them.
fn paths(sides: usize, ties: &[Tie], start: impl Fn(&Tie) -> Time) -> Vec<Vec<usize>> {
    let mut path: Vec<Vec<usize>> = vec![Vec::new(); sides];
    for (index, tie) in ties.iter().enumerate() {
        for side in tie.sides {
            path[side].push(index);
        }
    }
    let lengths: Vec<usize> = path.iter().map(Vec::len).collect();
    for (side, path) in path.iter_mut().enumerate() {
        path.sort_by_key(|&index| {
            let tie = &ties[index];
            let own = usize::from(tie.sides[1] == side);
            // Without dates, a lost tie comes last, and opponents who got
            // further were met later.
            (
                start(tie),
                tie.points[own] < tie.points[1 - own],
                lengths[tie.sides[1 - own]],
            )
        });
    }
    path
}

/// Stages for games without usable rounds, from what each side played
/// before and after a tie. `None` when the paths contradict each other.
fn stages_from_paths(
    sides: usize,
    ties: usize,
    path: &[Vec<usize>],
    most_stages: usize,
) -> Option<Vec<usize>> {
    // Counting back from the final puts byes right, but takes a bracket
    // that leads to one final.
    let backwards = ties + 1 >= sides;
    let mut level = vec![0; ties];
    for _ in 0..=most_stages {
        let mut changed = false;
        for pair in path.iter().flat_map(|path| path.windows(2)) {
            let (from, to) = if backwards {
                (pair[1], pair[0])
            } else {
                (pair[0], pair[1])
            };
            if level[to] <= level[from] {
                level[to] = level[from] + 1;
                changed = true;
            }
        }
        if !changed {
            let most = level.iter().copied().max()?;
            if backwards {
                level.iter_mut().for_each(|level| *level = most - *level);
            }
            return Some(level);
        }
    }
    None
}

/// Works out who won each tie and puts that side first.
fn settle(ties: &mut [Tie], path: &[Vec<usize>]) {
    /// Which side the score has ahead.
    fn leader(tie: &Tie) -> Option<usize> {
        match tie.points[0].total_cmp(&tie.points[1]) {
            Ordering::Greater => Some(0),
            Ordering::Equal => None,
            Ordering::Less => Some(1),
        }
    }
    // Whether the side's next opponent came there as a winner; nothing if it
    // played no more or that is open too.
    let went_through = |index: usize, side: usize| {
        let next = *path[side].iter().skip_while(|&&tie| tie != index).nth(1)?;
        let [a, b] = ties[next].sides;
        let opponent = if a == side { b } else { a };
        let before = path[opponent].iter().take_while(|&&tie| tie != next).last();
        // No tie before this one was a bye.
        before.map_or(Some(true), |&before| {
            leader(&ties[before]).map(|at| ties[before].sides[at] == opponent)
        })
    };
    let ahead: Vec<Option<usize>> = ties
        .iter()
        .enumerate()
        .map(|(index, tie)| {
            let through = tie.sides.map(|side| went_through(index, side));
            let plays_on = tie.sides.map(|side| path[side].last() != Some(&index));
            match leader(tie) {
                // Only the side behind played on, against another winner:
                // games are missing, or the winner withdrew.
                Some(at) if !plays_on[at] && through[1 - at] == Some(true) => Some(1 - at),
                Some(at) => Some(at),
                None => (0..2)
                    .find(|&at| through[at] == Some(true) && through[1 - at] != Some(true))
                    .or_else(|| {
                        (0..2).find(|&at| through[1 - at] == Some(false) && through[at].is_none())
                    })
                    .or_else(|| {
                        (0..2)
                            .find(|&at| plays_on[at] && !plays_on[1 - at] && through[at].is_none())
                    }),
            }
        })
        .collect();
    for (tie, ahead) in ties.iter_mut().zip(ahead) {
        tie.decided = ahead.is_some();
        if ahead == Some(1) {
            tie.sides.swap(0, 1);
            tie.points.swap(0, 1);
        }
    }
}

/// Tells the ties between losers from the bracket proper and links that
/// up. Returns whether a loser came back into the final, as in a double
/// elimination.
fn place_losers(ties: &mut [Tie], path: &[Vec<usize>]) -> bool {
    let mut in_order: Vec<usize> = (0..ties.len()).collect();
    in_order.sort_by_key(|&index| ties[index].stage);
    let mut beaten = HashSet::new();
    let mut came_back = false;
    for index in in_order {
        let tie = &mut ties[index];
        let lost = tie.sides.map(|side| beaten.contains(&side));
        tie.secondary = lost == [true; 2];
        if !tie.secondary {
            came_back = lost.contains(&true);
        }
        if tie.decided {
            beaten.insert(tie.sides[1]);
        }
    }
    for index in 0..ties.len() {
        if !ties[index].decided || ties[index].secondary {
            continue;
        }
        ties[index].next = path[ties[index].sides[0]]
            .iter()
            .copied()
            .skip_while(|&other| other != index)
            .skip(1)
            .find(|&other| !ties[other].secondary);
    }
    came_back
}

/// Names the stages and sorts the ties by them. `rounds` numbers the
/// stages, and `played` has all round tags if those are where they come from.
fn arrange(mut ties: Vec<Tie>, rounds: &[u32], played: &BTreeSet<u32>, came_back: bool) -> Bracket {
    let proper = |ties: &[Tie], stage: usize| {
        ties.iter()
            .filter(|tie| tie.stage == stage && !tie.secondary)
            .count()
    };
    let last = ties
        .iter()
        .filter(|tie| !tie.secondary)
        .map(|tie| tie.stage)
        .max()
        .unwrap_or(0);
    let mut secondary = ties.iter_mut().filter(|tie| tie.secondary);
    if let (Some(tie), None, false) = (secondary.next(), secondary.next(), came_back)
        && tie.stage + 1 >= last
    {
        // It may have a round of its own, before or after the final.
        tie.stage = last;
        tie.third_place = true;
    }

    let used: BTreeSet<usize> = ties.iter().map(|tie| tie.stage).collect();
    let used: Vec<usize> = used.into_iter().collect();
    let rounds: Vec<u32> = used.iter().map(|&stage| rounds[stage]).collect();
    for tie in &mut ties {
        tie.stage = used.binary_search(&tie.stage).expect("the stage is used");
    }
    let counts: Vec<usize> = (0..used.len()).map(|stage| proper(&ties, stage)).collect();
    let last = counts.iter().rposition(|&count| count > 0).unwrap_or(0);

    // An unfinished event ends before its final, so the last stage is the
    // latest one that has room for all ties played there and before.
    let named = ["Final", "Semi-finals", "Quarter-finals"];
    let to_go = |before_last: &[usize]| {
        (0..named.len()).find(|to_go| {
            let mut stages = counts.iter().zip(before_last);
            stages.all(|(&count, before)| count <= 1usize << (to_go + before).min(32))
        })
    };
    let stages_before: Vec<usize> = (0..=last).map(|stage| last - stage).collect();
    // The same with room for stages that have no games in the database.
    let rounds_before: Vec<usize> = (0..=last)
        .map(|stage| {
            if played.is_empty() || stage == last {
                return last - stage;
            }
            let between = rounds[stage] + 1..rounds[last];
            let missing = between.len() - played.range(between).count();
            last - stage + missing
        })
        .collect();
    let (to_go, before_last) = [stages_before, rounds_before]
        .into_iter()
        .filter_map(|before| Some((to_go(&before)?, before)))
        .min_by_key(|(to_go, _)| *to_go)
        .unzip();
    let stages = (0..used.len())
        .map(|stage| {
            let title = before_last
                .as_ref()
                .filter(|_| last > 0)
                .and_then(|before: &Vec<usize>| Some(to_go? + before.get(stage)?))
                .filter(|&to_go| !came_back || to_go == 0)
                .and_then(|to_go| named.get(to_go));
            title.map_or_else(|| format!("Round {}", rounds[stage]), |t| t.to_string())
        })
        .collect();

    let mut order: Vec<usize> = (0..ties.len()).collect();
    order.sort_by_key(|&index| (ties[index].stage, ties[index].secondary));
    let mut place = vec![0; ties.len()];
    for (at, &index) in order.iter().enumerate() {
        place[index] = at;
    }
    for tie in &mut ties {
        tie.next = tie.next.map(|next| place[next]);
    }
    let mut ties: Vec<(usize, Tie)> = ties.into_iter().enumerate().collect();
    ties.sort_by_key(|(index, _)| place[*index]);
    Bracket {
        stages,
        ties: ties.into_iter().map(|(_, tie)| tie).collect(),
    }
}
