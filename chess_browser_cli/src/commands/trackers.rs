//! `chess_browser_cli tracker ...`: manage external-API trackers (Lichess and
//! chess.com player games today), associate them with CBDB databases and run
//! them.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use chess_browser_core::{
    ChessBrowserError, Color, Database, GameFilters, JsonScalar, Provider, Result, RunLimits,
    SystemClock, TimeControl, TrackerId, TrackerSpec, TrackerStore, UreqTransport, Variant,
    is_database_dir, list_broadcasts, normalize_broadcast_id, provider_for,
    purge_tracker_from_databases, run_tracker, validate_filters,
};

use crate::cli::{ColorArg, FilterArgs, ProviderArg, SpeedArg, VariantArg};

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn provider_arg(arg: ProviderArg) -> Provider {
    match arg {
        ProviderArg::Lichess => Provider::Lichess,
        ProviderArg::ChessCom => Provider::ChessCom,
    }
}

fn speed_arg(arg: SpeedArg) -> TimeControl {
    match arg {
        SpeedArg::UltraBullet => TimeControl::UltraBullet,
        SpeedArg::Bullet => TimeControl::Bullet,
        SpeedArg::Blitz => TimeControl::Blitz,
        SpeedArg::Rapid => TimeControl::Rapid,
        SpeedArg::Classical => TimeControl::Classical,
        SpeedArg::Correspondence => TimeControl::Correspondence,
    }
}

fn variant_arg(arg: VariantArg) -> Variant {
    match arg {
        VariantArg::Standard => Variant::Standard,
        VariantArg::Chess960 => Variant::Chess960,
        VariantArg::Crazyhouse => Variant::Crazyhouse,
        VariantArg::Antichess => Variant::Antichess,
        VariantArg::Atomic => Variant::Atomic,
        VariantArg::Horde => Variant::Horde,
        VariantArg::KingOfTheHill => Variant::KingOfTheHill,
        VariantArg::RacingKings => Variant::RacingKings,
        VariantArg::ThreeCheck => Variant::ThreeCheck,
    }
}

fn color_arg(arg: ColorArg) -> Color {
    match arg {
        ColorArg::White => Color::White,
        ColorArg::Black => Color::Black,
    }
}

/// Overlays the fields actually provided on the command line onto `filters`.
/// An empty/absent field leaves the existing value untouched, so the same
/// routine serves `create` (starting from defaults) and `update`.
fn overlay_filters(mut filters: GameFilters, args: &FilterArgs) -> Result<GameFilters> {
    if !args.speed.is_empty() {
        filters.time_controls = args.speed.iter().copied().map(speed_arg).collect();
    }
    if !args.variant.is_empty() {
        filters.variants = args.variant.iter().copied().map(variant_arg).collect();
    }
    if args.rated || args.casual {
        filters.rated = Some(args.rated);
    }
    if let Some(color) = args.color {
        filters.color = Some(color_arg(color));
    }
    if let Some(opponent) = args.opponent.as_deref() {
        filters.opponent = Some(opponent.to_string());
    }
    if let Some(since) = args.since.as_deref() {
        filters.since = Some(parse_date_ms(since, false)?);
    }
    if let Some(until) = args.until.as_deref() {
        filters.until = Some(parse_date_ms(until, true)?);
    }
    if let Some(max) = args.max {
        filters.max = Some(max);
    }
    for raw in &args.provider_options {
        let (key, value) = parse_provider_option(raw)?;
        filters.extra.insert(key, value);
    }
    Ok(filters)
}

/// Parses `key=value`; `true`/`false` become flags, unsigned integers become
/// numbers, anything else text.
fn parse_provider_option(raw: &str) -> Result<(String, JsonScalar)> {
    let (key, value) = raw.split_once('=').ok_or_else(|| {
        ChessBrowserError::Tracker(format!(
            "invalid provider option '{raw}' (expected KEY=VALUE)"
        ))
    })?;
    let key = key.trim();
    if key.is_empty() {
        return Err(ChessBrowserError::Tracker(format!(
            "invalid provider option '{raw}': empty key"
        )));
    }
    let value = value.trim();
    let scalar = match value {
        "true" => JsonScalar::Flag(true),
        "false" => JsonScalar::Flag(false),
        _ => match value.parse::<u32>() {
            Ok(number) => JsonScalar::Num(number),
            Err(_) => JsonScalar::Text(value.to_string()),
        },
    };
    Ok((key.to_string(), scalar))
}

/// Rejects filters/options the chosen provider cannot represent, so users get
/// immediate feedback instead of silently ignored filters.
fn validate_spec(provider: Provider, spec: &TrackerSpec) -> Result<()> {
    let capabilities = provider_for(provider).capabilities(spec);
    validate_filters(spec, &capabilities)
}

/// Parses `YYYY-MM-DD` to epoch milliseconds (start of day, or end of day
/// for an inclusive upper bound) using the civil-date algorithm, avoiding a
/// date-time dependency for one conversion.
fn parse_date_ms(value: &str, end_of_day: bool) -> Result<i64> {
    let error = || {
        ChessBrowserError::Tracker(format!(
            "invalid date '{value}' (expected YYYY-MM-DD)"
        ))
    };
    let mut parts = value.split('-');
    let (Some(year), Some(month), Some(day), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(error());
    };
    let year: i64 = year.parse().map_err(|_| error())?;
    let month: i64 = month.parse().map_err(|_| error())?;
    let day: i64 = day.parse().map_err(|_| error())?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return Err(error());
    }
    let mut secs = days_from_civil(year, month, day) * 86_400;
    if end_of_day {
        secs += 86_399;
    }
    Ok(secs * 1000)
}

/// Days since 1970-01-01 for a proleptic Gregorian date (Howard Hinnant's
/// `days_from_civil`).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let month_prime = (month + 9) % 12;
    let day_of_year = (153 * month_prime + 2) / 5 + day - 1;
    let day_of_era =
        year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// Parses a freshness window like `30s`, `15m`, `6h`, `7d`; a bare integer is
/// seconds.
fn parse_duration_secs(value: &str) -> Result<i64> {
    let value = value.trim();
    let split = value
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(value.len());
    let (digits, unit) = value.split_at(split);
    let amount: i64 = digits
        .parse()
        .map_err(|_| ChessBrowserError::Tracker(format!("invalid duration '{value}'")))?;
    let multiplier = match unit.trim() {
        "" | "s" => 1,
        "m" => 60,
        "h" => 3_600,
        "d" => 86_400,
        other => {
            return Err(ChessBrowserError::Tracker(format!(
                "invalid duration unit '{other}' (use s, m, h or d)"
            )));
        }
    };
    let secs = amount.saturating_mul(multiplier);
    if secs <= 0 {
        return Err(ChessBrowserError::Tracker(format!(
            "duration '{value}' must be positive"
        )));
    }
    Ok(secs)
}

fn open_store() -> Result<TrackerStore> {
    TrackerStore::open_default()
}

fn require_tracker(store: &TrackerStore, id: i64) -> Result<chess_browser_core::Tracker> {
    store
        .get_tracker(TrackerId(id))?
        .ok_or_else(|| ChessBrowserError::Tracker(format!("tracker {id} not found")))
}

pub(crate) fn run_create(
    name: &str,
    provider: ProviderArg,
    player: Option<&str>,
    broadcast: Option<&str>,
    filters: &FilterArgs,
    stale_after: &str,
) -> Result<()> {
    let provider = provider_arg(provider);
    let filters = overlay_filters(GameFilters::default(), filters)?;
    let spec = match (player, broadcast) {
        (Some(player), None) => {
            if player.trim().is_empty() {
                return Err(ChessBrowserError::Tracker(
                    "player username must not be empty".into(),
                ));
            }
            TrackerSpec::player_games(player, filters)
        }
        (None, Some(broadcast)) => {
            if provider != Provider::Lichess {
                return Err(ChessBrowserError::Tracker(
                    "broadcast trackers are only supported by provider lichess".into(),
                ));
            }
            let id = normalize_broadcast_id(broadcast).ok_or_else(|| {
                ChessBrowserError::Tracker(format!(
                    "invalid broadcast '{broadcast}' (expected an id or lichess.org/broadcast URL)"
                ))
            })?;
            TrackerSpec::broadcast_games(id, filters)
        }
        _ => {
            return Err(ChessBrowserError::Tracker(
                "provide exactly one of --player or --broadcast".into(),
            ));
        }
    };
    validate_spec(provider, &spec)?;
    let stale = parse_duration_secs(stale_after)?;
    let store = open_store()?;
    let tracker = store.create_tracker(name, provider, &spec, stale, now_secs())?;
    println!(
        "Created tracker {} '{}' ({} / {}, fresh for {}s)",
        tracker.id,
        tracker.name,
        tracker.provider,
        tracker.resource_type().as_str(),
        tracker.stale_after_secs
    );
    print_spec(&tracker.spec);
    Ok(())
}

pub(crate) fn run_list(db: Option<&Path>) -> Result<()> {
    let store = open_store()?;
    let trackers = store.list_trackers_with_associations()?;
    let filter = db.map(canonical);
    let mut shown = 0usize;
    for entry in &trackers {
        let associations: Vec<_> = entry
            .associations
            .iter()
            .filter(|a| {
                filter
                    .as_ref()
                    .is_none_or(|want| a.database_path == *want)
            })
            .collect();
        if filter.is_some() && associations.is_empty() {
            continue;
        }
        shown += 1;
        println!(
            "Tracker {} '{}' ({} / {}) fresh {}s",
            entry.tracker.id,
            entry.tracker.name,
            entry.tracker.provider,
            entry.tracker.resource_type().as_str(),
            entry.tracker.stale_after_secs
        );
        print_spec(&entry.tracker.spec);
        if associations.is_empty() {
            println!("  (no database associations)");
        } else {
            for association in associations {
                let mut suffix = association
                    .last_error
                    .as_deref()
                    .map(|e| format!(" | last error: {e}"))
                    .unwrap_or_default();
                if let Some(retry_at) = association.next_attempt_at {
                    suffix.push_str(&format!(" | retry at: {retry_at}"));
                }
                if association.consecutive_failures > 0 {
                    suffix.push_str(&format!(
                        " | failures: {}",
                        association.consecutive_failures
                    ));
                }
                println!(
                    "  -> {} | last run: {} | last success: {} | imported: {}{}",
                    association.database_path.display(),
                    association
                        .last_run_at
                        .map(|t| t.to_string())
                        .unwrap_or_else(|| "never".into()),
                    association
                        .last_success_at
                        .map(|t| t.to_string())
                        .unwrap_or_else(|| "never".into()),
                    association.games_imported_total,
                    suffix,
                );
            }
        }
    }
    if shown == 0 {
        println!("No trackers.");
    }
    Ok(())
}

pub(crate) fn run_show(id: i64) -> Result<()> {
    let store = open_store()?;
    let tracker = require_tracker(&store, id)?;
    println!(
        "Tracker {} '{}' ({} / {}) fresh {}s",
        tracker.id,
        tracker.name,
        tracker.provider,
        tracker.resource_type().as_str(),
        tracker.stale_after_secs
    );
    print_spec(&tracker.spec);
    for association in store.associations_for_tracker(TrackerId(id))? {
        println!(
            "  -> {} | cursor: {} | last run: {} | imported: {} | retry at: {} | failures: {}",
            association.database_path.display(),
            association.cursor_json.as_deref().unwrap_or("none"),
            association
                .last_run_at
                .map(|t| t.to_string())
                .unwrap_or_else(|| "never".into()),
            association.games_imported_total,
            association
                .next_attempt_at
                .map(|t| t.to_string())
                .unwrap_or_else(|| "none".into()),
            association.consecutive_failures,
        );
    }
    Ok(())
}

pub(crate) fn run_options(provider: ProviderArg) -> Result<()> {
    let provider = provider_arg(provider);
    // Capabilities are described per resource spec; extras are resource-scoped,
    // so describe them via an empty player-games spec.
    let spec = TrackerSpec::player_games("", GameFilters::default());
    let capabilities = provider_for(provider).capabilities(&spec);
    if capabilities.extra.is_empty() {
        println!("Provider {provider} accepts no --provider-option keys.");
        return Ok(());
    }
    println!("Provider {provider} accepts the following --provider-option keys:");
    for option in capabilities.extra {
        println!(
            "  {}={} - {}",
            option.key,
            option.kind.value_hint(),
            option.description
        );
    }
    Ok(())
}

pub(crate) fn run_list_broadcasts(
    query: Option<&str>,
    limit: Option<usize>,
    provider: ProviderArg,
) -> Result<()> {
    if provider_arg(provider) != Provider::Lichess {
        return Err(ChessBrowserError::Tracker(
            "broadcast discovery is only available for provider lichess".into(),
        ));
    }
    let transport = UreqTransport::new();
    let limit = limit.unwrap_or(20).clamp(1, 100);
    let entries = list_broadcasts(query, limit, &transport)?;
    if entries.is_empty() {
        println!("No broadcasts found.");
        return Ok(());
    }
    for entry in entries {
        let mut line = format!(
            "{} | {} | {}",
            entry.id,
            if entry.active { "active" } else { "past" },
            entry.name
        );
        if let Some(total) = entry.rounds {
            line.push_str(&format!(
                " | rounds {}/{}",
                entry.finished_rounds, total
            ));
        }
        line.push_str(&format!(" | {}", entry.url));
        println!("{line}");
    }
    Ok(())
}

pub(crate) fn run_update(
    id: i64,
    name: Option<&str>,
    player: Option<&str>,
    broadcast: Option<&str>,
    filters: &FilterArgs,
    stale_after: Option<&str>,
) -> Result<()> {
    let store = open_store()?;
    let existing = require_tracker(&store, id)?;
    let new_name = name.unwrap_or(&existing.name);
    let stale = match stale_after {
        Some(value) => parse_duration_secs(value)?,
        None => existing.stale_after_secs,
    };
    let new_spec = match existing.spec {
        TrackerSpec::PlayerGames {
            username,
            filters: current,
        } => {
            if broadcast.is_some() {
                return Err(ChessBrowserError::Tracker(
                    "cannot change a player tracker into a broadcast tracker".into(),
                ));
            }
            let username = player.unwrap_or(&username).to_string();
            let filters = overlay_filters(current, filters)?;
            TrackerSpec::player_games(username, filters)
        }
        TrackerSpec::BroadcastGames {
            broadcast: current,
            filters: current_filters,
        } => {
            if player.is_some() {
                return Err(ChessBrowserError::Tracker(
                    "cannot change a broadcast tracker into a player tracker".into(),
                ));
            }
            let broadcast = match broadcast {
                Some(value) => normalize_broadcast_id(value).ok_or_else(|| {
                    ChessBrowserError::Tracker(format!(
                        "invalid broadcast '{value}' (expected an id or lichess.org/broadcast URL)"
                    ))
                })?,
                None => current,
            };
            let filters = overlay_filters(current_filters, filters)?;
            TrackerSpec::broadcast_games(broadcast, filters)
        }
    };
    validate_spec(existing.provider, &new_spec)?;
    let tracker = store.update_tracker(TrackerId(id), new_name, &new_spec, stale, now_secs())?;
    println!("Updated tracker {}", tracker.id);
    print_spec(&tracker.spec);
    Ok(())
}

pub(crate) fn run_delete(id: i64) -> Result<()> {
    let store = open_store()?;
    require_tracker(&store, id)?;
    purge_tracker_from_databases(&store, TrackerId(id))?;
    if store.delete_tracker(TrackerId(id))? {
        println!("Deleted tracker {id}");
    }
    Ok(())
}

pub(crate) fn run_associate(id: i64, db: &Path) -> Result<()> {
    let store = open_store()?;
    require_tracker(&store, id)?;
    ensure_cbdb(db)?;
    store.associate(TrackerId(id), db)?;
    println!(
        "Associated tracker {id} with {}",
        canonical(db).display()
    );
    Ok(())
}

pub(crate) fn run_disassociate(id: i64, db: &Path) -> Result<()> {
    let store = open_store()?;
    require_tracker(&store, id)?;
    if store.disassociate(TrackerId(id), db)? {
        println!(
            "Disassociated tracker {id} from {}",
            canonical(db).display()
        );
    } else {
        println!("Tracker {id} was not associated with {}", db.display());
    }
    Ok(())
}

pub(crate) fn run_run(
    id: i64,
    db: Option<&Path>,
    force: bool,
    all: bool,
    max_games: Option<u64>,
    max_seconds: Option<u64>,
) -> Result<()> {
    let store = open_store()?;
    let tracker = require_tracker(&store, id)?;
    let associations = store.associations_for_tracker(TrackerId(id))?;

    // A plain run is bounded by a default cap so one invocation is
    // predictable; `--all` lifts it (an explicit flag still overrides the
    // matching default). A tracker's stored `--max` always applies.
    let limits = if all {
        RunLimits::unlimited()
    } else {
        let defaults = RunLimits::default();
        RunLimits {
            max_games: max_games.or(defaults.max_games),
            max_seconds: max_seconds.or(defaults.max_seconds),
        }
    };

    let targets: Vec<PathBuf> = match db {
        Some(path) => {
            let path = canonical(path);
            if !associations
                .iter()
                .any(|association| association.database_path == path)
            {
                return Err(ChessBrowserError::Tracker(format!(
                    "tracker {id} is not associated with {}",
                    path.display()
                )));
            }
            vec![path]
        }
        None => match associations.as_slice() {
            [] => {
                return Err(ChessBrowserError::Tracker(format!(
                    "tracker {id} has no database associations; use `tracker associate`"
                )));
            }
            [only] => vec![only.database_path.clone()],
            _ => {
                return Err(ChessBrowserError::Tracker(format!(
                    "tracker {id} has multiple associations; pass --db to choose one"
                )));
            }
        },
    };

    let provider = provider_for(tracker.provider);
    let transport = UreqTransport::new();
    let clock = SystemClock;
    let ctx = chess_browser_core::RunContext {
        store: &store,
        transport: &transport,
        clock: &clock,
    };
    for database_path in targets {
        let mut database = Database::open_writer(database_path.clone())?;
        let report = run_tracker(
            &ctx,
            TrackerId(id),
            &mut database,
            force,
            limits,
            provider,
            |progress| {
                println!(
                    "  page {}: fetched {} total, added {} total",
                    progress.pages_done, progress.fetched_total, progress.added_total
                );
                Ok(())
            },
        )?;
        match report.outcome {
            chess_browser_core::RunOutcome::Fresh => {
                println!(
                    "Tracker {} is not due for {}; skipping (use --force to run)",
                    report.tracker_id,
                    database_path.display()
                );
            }
            chess_browser_core::RunOutcome::AlreadyRunning => {
                println!(
                    "Tracker {} is already running; skipping {}",
                    report.tracker_id,
                    database_path.display()
                );
            }
            chess_browser_core::RunOutcome::Ran {
                fetched,
                added,
                restored,
                skipped,
                pages,
                complete,
            } => {
                let summary = format!(
                    "Tracker {} -> {}: fetched {fetched} in {pages} page(s), added {added}, restored {restored}, skipped {skipped}",
                    report.tracker_id,
                    database_path.display()
                );
                if complete {
                    println!("{summary}; complete");
                } else {
                    let retry_at = store
                        .get_association(TrackerId(id), &database_path)?
                        .and_then(|association| association.next_attempt_at);
                    match retry_at {
                        Some(retry_at) => println!(
                            "{summary}; partial (run cap reached), resumes at {retry_at} (or re-run with --force)"
                        ),
                        None => println!("{summary}; partial (run cap reached)"),
                    }
                }
            }
        }
    }
    Ok(())
}

fn print_spec(spec: &TrackerSpec) {
    match spec {
        TrackerSpec::PlayerGames { username, filters } => {
            println!("  player: {username}");
            print_filters(filters);
        }
        TrackerSpec::BroadcastGames { broadcast, filters } => {
            println!("  broadcast: {broadcast}");
            print_filters(filters);
        }
    }
}

fn print_filters(filters: &GameFilters) {
    let mut parts = Vec::new();
    if !filters.time_controls.is_empty() {
        parts.push(format!(
            "speed={}",
            filters
                .time_controls
                .iter()
                .map(|tc| tc.as_str())
                .collect::<Vec<_>>()
                .join(",")
        ));
    }
    if !filters.variants.is_empty() {
        parts.push(format!(
            "variant={}",
            filters
                .variants
                .iter()
                .map(|v| v.as_str())
                .collect::<Vec<_>>()
                .join(",")
        ));
    }
    if let Some(rated) = filters.rated {
        parts.push(format!("rated={rated}"));
    }
    if let Some(color) = filters.color {
        parts.push(format!("color={color:?}"));
    }
    if let Some(opponent) = &filters.opponent {
        parts.push(format!("opponent={opponent}"));
    }
    if let Some(since) = filters.since {
        parts.push(format!("since={since}"));
    }
    if let Some(until) = filters.until {
        parts.push(format!("until={until}"));
    }
    if let Some(max) = filters.max {
        parts.push(format!("max={max}"));
    }
    if !parts.is_empty() {
        println!("  filters: {}", parts.join(" "));
    }
    if !filters.extra.is_empty() {
        let options = filters
            .extra
            .iter()
            .map(|(key, value)| format!("{key}={}", render_scalar(value)))
            .collect::<Vec<_>>()
            .join(" ");
        println!("  provider options: {options}");
    }
}

fn render_scalar(value: &JsonScalar) -> String {
    match value {
        JsonScalar::Text(text) => text.clone(),
        JsonScalar::Num(number) => number.to_string(),
        JsonScalar::Flag(flag) => flag.to_string(),
    }
}

fn ensure_cbdb(db: &Path) -> Result<()> {
    if !is_database_dir(db) {
        return Err(ChessBrowserError::Tracker(format!(
            "{} is not a CBDB database directory (only CBDB databases support tracker association)",
            db.display()
        )));
    }
    Ok(())
}

fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}
