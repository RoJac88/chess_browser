// Backend-mirrored DTOs: every type here matches a Rust serde struct/enum

// exchanged over the Tauri IPC boundary. Keep field names snake_case and in

// sync with the `chess_browser_core` command payloads.

export type FsEntryType =
	| "directory"
	| "pgn_file"
	| "database"
	| "chessbase"
	| "executable";

export interface FsEntry {
	name: string;
	path: string;
	entry_type: FsEntryType;
	size_bytes?: number | null;
	modifiedMs?: number | null;
}

export interface EntryOperationFailure {
	path: string;
	message: string;
}

export interface EntryOperationReport {
	succeeded: string[];
	failed: EntryOperationFailure[];
}

export interface EntryMoveReport {
	moved: FsEntry[];
	failed: EntryOperationFailure[];
}

export type NotationStyle = "standard" | "figurine";

export type MoveInputMode = "cg" | "heumas";

export type LastMoveHighlight = "squares" | "arrow";

export interface GameViewerConfig {
	mouseWheel: "mainline" | "prompt" | "none";
	boardOrientation: "white" | "black" | "last_used";
	clockPane: "always" | "when_available" | "never";
	enginePane: "always" | "when_available" | "never";
	showNavigationButtons: boolean;
	autoplayIntervalMs: number;
	notationStyle: NotationStyle;
	moveInput: MoveInputMode;
}

export interface BoardBehaviorConfig {
	showDests: boolean;
	draggable: boolean;
	highlightLastMove: boolean;
	highlightCheck: boolean;
	showCoordinates: boolean;
	/** Draw dashed engine suggestion arrows (up to three, fading by rank). */
	showEngineArrows: boolean;
	/** Draw NAG badges (move annotations) on the board's current move. */
	showMoveAnnotations: boolean;
	/** How the move leading to the current position is highlighted. */
	lastMoveHighlight: LastMoveHighlight;
}

export type FavoriteStatus =
	| "available"
	| "missing"
	| "invalid"
	| "access_denied";

export interface FavoriteEntry extends FsEntry {
	status: FavoriteStatus;
	error: string | null;
}

export const GAME_RESULTS = ["1-0", "0-1", "1/2-1/2", "*"] as const;

export type GameResult = (typeof GAME_RESULTS)[number];

export interface GameRecord {
	id: number;
	white: string;
	black: string;
	white_elo: number | null;
	black_elo: number | null;
	event: string;
	site: string;
	date: string;
	date_year: number | null;
	date_month: number | null;
	date_day: number | null;
	round: string;
	result: GameResult;
	moves: number;
	deleted: boolean;
}

export interface GameFilter {
	player?: string;
	white?: string;
	black?: string;
	ignoreColors?: boolean;
	whiteMinElo?: number;
	whiteMaxElo?: number;
	blackMinElo?: number;
	blackMaxElo?: number;
	minRatingDiff?: number;
	maxRatingDiff?: number;
	event?: string;
	site?: string;
	round?: string;
	results?: string[];
	dateFrom?: string;
	dateTo?: string;
	minMoves?: number;
	maxMoves?: number;
	boardMode?: "exact" | "mask";
	boardFen?: string;
	boardPieces?: { piece: string; color: string; square: string }[];
}

export type DbKind = "chess_browser" | "pgn" | "chessbase";

export type ClipboardPaneKind = "system" | "app";

export interface ClipboardSource {
	status: "empty" | "no_games" | "ok" | "parse_error";
	games: GameRecord[];
	errors: PgnParseError[];
	error: string | null;
}

export interface ClipboardDb {
	system: ClipboardSource;
	app: ClipboardSource;
}

export interface ClipboardWriteBack {
	writeBackFailed: boolean;
}

export interface ClipboardMove {
	moved: number;
	writeBackFailed: boolean;
}

export interface OpenDatabase {
	path: string;
	name: string;
	kind: DbKind;
}

export interface PgnParseError {
	section: number;
	message: string;
}

export interface IndexInfo {
	name: string;
	sizeBytes: number;
	segmentCount: number;
	/** True when a dirty marker says this index must be rebuilt before its next query. */
	dirty: boolean;
}

export interface ImportedFileInfo {
	name: string;
	path: string;
	/** xxh3-64 of the file bytes at import time (registry key), hex-encoded. */
	fileHash: string;
	/**
	 * Null when the quick snapshot did not stat the path (interactive
	 * loads); false means the file is confirmed missing.
	 */
	exists: boolean | null;
	sizeBytes: number | null;
	/** Ledger-derived presence of the games this file contributed. */
	presence: SourcePresence | null;
}

/**
 * Per-file game presence computed from the attribution ledger inside
 * `metadata.db` — no source-file access involved.
 */
export interface SourcePresence {
	/**
	 * Ledger count of games this file contributed; null when the file is
	 * untracked (registered by an older build or never imported with
	 * attribution) — presence cannot be reported without it.
	 */
	expected: number | null;
	/** Contributed games that are still live (not soft-deleted). */
	live: number;
	/** Contributed games that are soft-deleted; reimport restores them. */
	restorable: number;
	/** Contributed games purged or edited away; reimport adds them back. */
	missing: number;
}

/**
 * The deferred O(database size) checks (exact compression stats, structural
 * integrity, source-file stats) that the instant properties snapshot leaves
 * out.
 */
export interface DeepChecks {
	compression: CompressionStats | null;
	integrityProblems: IntegrityProblem[];
	/** Stat of every registered source file (existence, size, modification). */
	sources: SourceStatInfo[];
}

/** Deferred stat of one registered source file (deep checks only). */
export interface SourceStatInfo {
	/** Registry key the row's `fileHash` matches on, hex-encoded. */
	fileHash: string;
	exists: boolean;
	/** Size of the source file on disk; null when it is missing. */
	sizeBytes: number | null;
	/** The file changed on disk after (or since) this import. */
	modifiedSinceImport: boolean;
}

export interface ComponentVersion {
	name: string;
	version: number;
}

export interface StorageEntry {
	name: string;
	sizeBytes: number;
}

export interface CompressionStats {
	records: number;
	compressedRecords: number;
	storedBytes: number;
	uncompressedBytes: number;
	/** Precomputed backend-side: uncompressedBytes - storedBytes. */
	savedBytes: number;
	/** Saved fraction as a whole percentage, 0-100. */
	ratioPercent: number;
}

export interface FilterCoverage {
	index: string;
	segmentsWithFilter: number;
	totalSegments: number;
}

export interface IntegrityProblem {
	file: string;
	problem: string;
}

export interface VerifyReport {
	files: { path: string; ok: boolean; problem: string | null }[];
	recordsChecked: number;
	idxEntriesChecked: number;
}

export interface IndexCompaction {
	name: string;
	segmentsBefore: number;
	segmentsAfter: number;
	bytesBefore: number;
	bytesAfter: number;
	merged: boolean;
}

export interface CompactionResult {
	indexes: IndexCompaction[];
	tombstonesCleared: boolean;
	filtersBackfilled: number;
}

export interface MigrationReport {
	filesScanned: number;
	gameRecordsRewritten: number;
	filesRewritten: number;
	bytesWritten: number;
}

export interface MigrationResult {
	migrated: boolean;
	fromVersion: number;
	report: MigrationReport | null;
}

export interface FileProperties {
	name: string;
	path: string;
	entryType: "pgn_file" | "database" | "chessbase";
	sizeBytes: number;
	createdAt: number | null;
	gameCount: number;
	/** CBDB format version; null for plain PGN files. */
	formatVersion: number | null;
	/** True when the format matches the running build. */
	formatCurrent: boolean;
	importedFiles: ImportedFileInfo[];
	indexes: IndexInfo[];
	/** Per-component payload versions (v4 databases only). */
	components: ComponentVersion[];
	deletedGames: number;
	storage: StorageEntry[];
	compression: CompressionStats | null;
	/** Games queued for incremental re-indexing. */
	pendingEdits: number;
	tombstones: number;
	/** Operation kind found unfinished in the journal, if any. */
	journalPendingOp: string | null;
	filters: FilterCoverage[];
	integrityProblems: IntegrityProblem[];
	/** `name.cbh` plus every `name.*` companion with a three-letter extension. */
	associatedFiles: FileSizeEntry[];
}

/** One companion file of a ChessBase database (name plus byte size). */
export interface FileSizeEntry {
	name: string;
	sizeBytes: number;
}

/** Shared (Rust-side) entity-cache state for one database path. */
export interface DbCacheInfo {
	playersCached: boolean;
	eventsCached: boolean;
	playerEntries: number;
	eventEntries: number;
	estimatedBytes: number;
}

export interface EntityEntry {
	name: string;
	games: number;
	yearFrom?: number | null;
	yearTo?: number | null;
}

export interface GameTreeNode {
	fen: string;
	turn_color: "white" | "black";
	is_check: boolean;
	is_checkmate: boolean;
	legal_moves: Record<string, string[]>;
	san: string;
	uci: string;
	nags: number[];
	comment: string | null;
	tags: CommentTag[];
	children: GameTreeNode[];
}

export interface CommentTag {
	key: string;
	value: string;
}

export interface GameViewData {
	game_id: number;
	initial_fen: string;
	initial_comment: string | null;
	initial_tags: CommentTag[];
	tree: GameTreeNode;
	tags: GameTagsView;
	clock_tag: "clk" | "clkc";
	has_eval_tags: boolean;
}

export interface GameTagsView {
	white: string;
	black: string;
	white_elo: number | null;
	black_elo: number | null;
	event: string;
	site: string;
	date: string;
	round: string;
	result: string;
	custom_tags?: [string, string][];
}

export interface MoveResultDto {
	fen: string;
	turn_color: "white" | "black";
	is_check: boolean;
	is_checkmate: boolean;
	legal_moves: Record<string, string[]>;
	san: string;
}

/** Static position description for a validated FEN (no move applied). */
export interface PositionInfoDto {
	fen: string;
	turn_color: "white" | "black";
	is_check: boolean;
	is_checkmate: boolean;
	legal_moves: Record<string, string[]>;
}

export interface AnnotatedMoveDto {
	san: string;
	uci: string;
	nags: number[];
	comment: string | null;
	tags: CommentTag[];
	variations: AnnotatedMoveDto[][];
}

export interface AnnotatedGameDto {
	initial_comment: string | null;
	initial_tags: CommentTag[];
	moves: AnnotatedMoveDto[];
}

export type PasteMode = "auto" | "mainline" | "variation";

export interface PasteConflict {
	kind: "conflict";
	ply: number;
	buffer_san: string;
	pasted_san: string;
	can_insert_variation: boolean;
}

export interface PasteApplied {
	kind: "applied";
	data: GameViewData;
}

export type PasteOutcome = PasteApplied | PasteConflict;

export interface CopyGameRequest {
	gameId: number;
	initialFen: string;
	initialComment: string | null;
	initialTags: CommentTag[];
	annotations: AnnotatedMoveDto[];
	tags: GameTagsView;
}

export interface MoveEntry {
	path: number[];
	ply: number;
	san: string;
	uci: string;
	is_check: boolean;
	is_checkmate: boolean;
	nags: number[];
	comment: string | null;
	has_drawings: boolean;
	is_variation: boolean;
	variation_depth: number;
	move_number: number;
	is_white: boolean;
	is_branch_start: boolean;
}

export interface ColumnConfig {
	key: string;
	visible: boolean;
	width: number;
}

export type ThemeMode = "light" | "dark" | "system";

/** Partial configuration update: present keys are applied, absent keys are
 * left untouched, and an explicit `null` clears tri-state fields. */
export type ConfigPatch = Partial<Config>;

export interface Config {
	favorites: string[];
	defaultDirectory: string | null;
	/** Absolute path of the cbdb directory powering the opening explorer. */
	referenceDatabase: string | null;
	maxHistory: number;
	fontSize: number;
	iconSize: string;
	columns: ColumnConfig[] | null;
	themeMode: ThemeMode | null;
	lightTheme: string | null;
	darkTheme: string | null;
	themes: Record<string, Record<string, string>> | null;
	pieceSet: string;
	boardStyle: string;
	pieceSets: Record<string, PieceSetConfig>;
	boards: Record<string, BoardStyleConfig>;
	engines: EngineConfig[] | null;
	maxDepth: number;
	writeEvalPolicy: string;
	explorerSort: ExplorerSortConfig;
	gameViewer: GameViewerConfig;
	boardBehavior: BoardBehaviorConfig;
	boardAnimationDuration: number;
	disableStockfishAutodetect?: boolean | null;
	keybindings: Record<string, string[]>;
}

export interface PieceSetConfig {
	builtin: string | null;
	wp: string | null;
	wn: string | null;
	wb: string | null;
	wr: string | null;
	wq: string | null;
	wk: string | null;
	bp: string | null;
	bn: string | null;
	bb: string | null;
	br: string | null;
	bq: string | null;
	bk: string | null;
}

export interface BoardStyleConfig {
	builtin: string | null;
	background: string | null;
	backgroundSize: string | null;
	light: string | null;
	dark: string | null;
	squares: Record<string, string>;
}

export interface StyleCatalog {
	pieceSets: string[];
	boardStyles: string[];
}

export interface ConfigDiagnostic {
	category: string;
	name: string | null;
	key: string | null;
	message: string;
}

export interface ConfigLoadStatus {
	kind: "found" | "created" | "updated" | "invalid" | "error";
	path: string;
	message: string | null;
}

export interface ConfigLoadResult {
	config: Config;
	status: ConfigLoadStatus;
	/** Computed from the already-loaded config at startup; no extra read. */
	diagnostics: ConfigDiagnostic[];
}

export interface UciOption {
	name: string;
	type: string;
	default: string | number | boolean | null;
	min: number | null;
	max: number | null;
	vars: string[] | null;
}

export interface EngineHandshake {
	name: string;
	author: string | null;
	options: UciOption[];
}

export interface EngineSettings {
	threads: number;
	hash: number;
	multiPv: number;
	moveOverhead: number;
	ponder: boolean;
	ownBook: boolean;
	limitStrength: boolean;
}

export type AdvancedOptionValue = string | number | boolean;

export interface EngineConfig {
	name: string;
	path: string;
	settings: EngineSettings;
	advanced: Record<string, AdvancedOptionValue>;
}

export interface EngineLine {
	pv: string[];
	uciPv: string[];
	scoreCp: number | null;
	scoreMate: number | null;
}

export type EngineStatus = "searching" | "paused" | "stopped";

export interface EngineInfo {
	fen: string;
	depth: number;
	maxDepthReached: boolean;
	nps: number;
	supportsMultiPv: boolean;
	lines: EngineLine[];
	status: EngineStatus;
}

// ---------------------------------------------------------------------------
// Types defined by the commands layer (query pages, selectors, tasks, book).
// ---------------------------------------------------------------------------
export interface GamesPage {
	total: number;
	offset: number;
	games: GameRecord[];
}

/**
 * Selects games either by explicit ids (user clicks, bounded) or as "all
 * games matching a filter" (resolved server-side; huge selections never
 * cross the IPC boundary).
 */
export type GameSelector =
	| { kind: "ids"; ids: number[] }
	| {
			kind: "allMatching";
			filter?: GameFilter | null;
			excludeIds?: number[];
	  };

export interface SelectionStats {
	total: number;
	deletable: number;
	restorable: number;
}

export interface BoardStateInfo {
	label: string;
	title: string;
	fen: string;
}

export interface IngestReport {
	file: string;
	gamesAdded: number;
	gamesRestored: number;
	gamesSkipped: number;
	errors: [number, string][];
	error?: string | null;
}

export interface CopyGamesPgnResult {
	bytes: number;
	count: number;
	destination: "system" | "app";
}

export interface PasteSourceCount {
	count: number;
}

export interface PasteSources {
	system: PasteSourceCount;
	app: PasteSourceCount;
}

export interface PasteResolveResult {
	status: "empty" | "pasted" | "conflict";
	report?: IngestReport | null;
	sources?: PasteSources | null;
}

export type BookIndexState = "ready" | "stale" | "dirty" | "missing";

export interface BookIndexStatus {
	state: BookIndexState;
	/** Edited games awaiting incremental re-indexing (stale state only). */
	pending: number;
	exactSegments: number;
	gameCount: number;
}

export interface BookMoveStats {
	uci: string;
	san: string;
	games: number;
	whiteWins: number;
	draws: number;
	blackWins: number;
	unknown: number;
	avgRating: number | null;
	performance: number | null;
}

export interface BookPositionStats {
	totalGames: number;
	whiteWins: number;
	draws: number;
	blackWins: number;
	unknown: number;
	avgRating: number | null;
	performance: number | null;
	moves: BookMoveStats[];
}

export interface GameTransferReport {
	file: string;
	gamesAdded: number;
	gamesRestored: number;
	gamesSkipped: number;
	errors: [number, string][];
	error?: string | null;
}

export interface TransferSourceCommand {
	sourceKind: "chess_browser" | "pgn" | "clipboard" | "chessbase";
	sourcePath: string;
	sourcePane: "system" | "app" | null;
	sourceIds: number[];
	allGames: boolean;
	/** Selector refinement for cbdb sources carrying an all-matching selection. */
	selector?: GameSelector | null;
	sourceName: string;
}

export interface TransferInspection {
	sourceIds: number[];
	count: number;
}

export type TaskStatus =
	| "awaiting-confirmation"
	| "queued"
	| "running"
	| "cancelling"
	| "completed"
	| "failed"
	| "cancelled";

export interface TaskProgress {
	current: number;
	total?: number | null;
	message: string;
}

export type TaskPayload =
	| { type: "importPgn"; files: string[] }
	| {
			type: "gameTransfer";
			sources: { name: string; count: number }[];
			destinationName: string;
			destinationKind: string;
	  };

export interface Task {
	id: number;
	kind:
		| "import-pgn"
		| "import-transfer"
		| "verify"
		| "verify-deep"
		| "migrate"
		| "compact"
		| "vacuum"
		| "reindex"
		| "build-indexes"
		| "build-positions"
		| "build-mask"
		| "purge"
		| "delete-games"
		| "restore-games"
		| (string & {});
	title: string;
	targetPath?: string | null;
	targetName: string;
	status: TaskStatus;
	cancellable: boolean;
	createdAt: number;
	startedAt?: number | null;
	endedAt?: number | null;
	autoConfirmDeadline?: number | null;
	payload?: TaskPayload | null;
	progress?: TaskProgress | null;
	result?: unknown | null;
	error?: string | null;
}

export type MaintenanceTaskKind =
	| "verify"
	| "verify-deep"
	| "migrate"
	| "compact"
	| "vacuum"
	| "reindex"
	| "build-indexes"
	| "build-positions"
	| "build-mask"
	| "purge"
	| "delete-games"
	| "restore-games";

export type ExplorerSortBy = "name" | "type" | "size" | "mtime";

export type ExplorerSortDirection = "asc" | "desc";

export interface ExplorerSortConfig {
	sortBy: ExplorerSortBy;
	direction: ExplorerSortDirection;
}
