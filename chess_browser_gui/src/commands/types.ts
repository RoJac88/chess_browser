import type {
	AnnotatedMove as AnnotatedMoveDto,
	CommandError,
	CommentTag,
	ComponentVersionDto as ComponentVersion,
	ConfigDiagnostic,
	ConfigLoadStatus,
	EngineLineDto as EngineLine,
	FavoriteStatus,
	StorageEntryDto as FileSizeEntry,
	FilterCoverageDto as FilterCoverage,
	FsEntry,
	GamesFileStatsDto as GamesFileStats,
	ImportedFileDto as ImportedFileInfo,
	IndexDto as IndexInfo,
	IntegrityProblemDto as IntegrityProblem,
	PasteOutcomeDto as PasteOutcome,
	StorageEntryDto as StorageEntry,
} from "../bindings";

// Re-export the canonical backend error shape. Every failure thrown by the
// command modules is normalized to this type via extractError.
export type { CommandError };

// --- Generated response DTOs, re-exported under their historic names ------
// These are verbatim backend shapes; the wire JSON is unchanged, so reads
// behave exactly as before.

// Engine game analysis (background task) shapes.
export type {
	AnnotatedMove as AnnotatedMoveDto,
	AppUpdateDto as AppUpdate,
	AssociationDto as TrackerAssociation,
	BoardStateInfo,
	BookIndexStateDto as BookIndexState,
	BookIndexStatusDto as BookIndexStatus,
	BookMoveStatsDto as BookMoveStats,
	BookPositionStatsDto as BookPositionStats,
	BroadcastRoundDto as BroadcastRound,
	BroadcastSummaryDto as BroadcastSummary,
	ClipboardDbDto as ClipboardDb,
	ClipboardMoveDto as ClipboardMove,
	ClipboardSourceDto as ClipboardSource,
	ClipboardWriteBackDto as ClipboardWriteBack,
	CommentTag,
	ComponentVersionDto as ComponentVersion,
	ConfigDiagnostic,
	ConfigLoadStatus,
	CopyGamesPgnDto as CopyGamesPgnResult,
	Crosstable,
	CrosstableGame,
	CrosstablePlayer,
	CrosstableTeam,
	CrosstableView,
	DatabasesChangedDto as DatabasesChangedPayload,
	DatabaseTrackerDto as DatabaseTracker,
	DbCacheClearedDto as DbCacheClearedPayload,
	DeepChecksDto as DeepChecks,
	Encounter,
	EngineHandshakeDto as EngineHandshake,
	EngineLineDto as EngineLine,
	EntityCacheInfo as DbCacheInfo,
	EntryMoveReport,
	EntryOperationFailure,
	EntryOperationReport,
	ExtraKindDto as TrackerExtraKind,
	ExtraOptionDto as TrackerExtraOption,
	FavoriteStatus,
	FilterCoverageDto as FilterCoverage,
	FsEntry,
	FsEntryType,
	GameAnalysis,
	GameAnalysisReadyDto as GameAnalysisReady,
	GameFiltersDto_Deserialize as TrackerFiltersInput,
	GameFiltersDto_Serialize as TrackerFilters,
	GameIdsPageDto,
	GameRecordDto as GameRecord,
	GamesFileStatsDto as GamesFileStats,
	GamesPageDto as GamesPage,
	GameTreeNode,
	GameViewData,
	GridSection,
	ImportedFileDto as ImportedFileInfo,
	IndexDto as IndexInfo,
	IngestReportDto as IngestReport,
	IntegrityProblemDto as IntegrityProblem,
	Knockout,
	KnockoutTie,
	MoveIntel,
	MoveJudgement,
	MoveResult as MoveResultDto,
	OpeningName,
	OpeningReport,
	PasteOutcomeDto as PasteOutcome,
	PasteResolveDto as PasteResolveResult,
	PasteSourceDto as PasteSourceCount,
	PasteSourcesDto as PasteSources,
	PgnErrorDto as PgnParseError,
	PlyAnalysis,
	PositionInfo as PositionInfoDto,
	ProviderDto as TrackerProvider,
	ReferenceGame,
	ReplyMoves,
	ResourceTypeDto as TrackerResourceType,
	SelectionStatsDto as SelectionStats,
	SideSummary,
	SourcePresenceDto as SourcePresence,
	StorageEntryDto as StorageEntry,
	StorageEntryDto as FileSizeEntry,
	StyleCatalog,
	TaskDto as Task,
	TaskPayloadDto as TaskPayload,
	TaskProgressDto as TaskProgress,
	TaskStatusDto as TaskStatus,
	TeamMatch,
	TeamTable,
	TimeControlDto as TrackerTimeControl,
	TopBroadcastsDto as TopBroadcasts,
	TournamentFormat,
	TrackerCapabilitiesDto as TrackerCapabilities,
	TrackerDto_Serialize as Tracker,
	TrackerInputDto_Deserialize as TrackerInput,
	TrackerSpecDto_Deserialize as TrackerSpecInput,
	TrackerSpecDto_Serialize as TrackerSpec,
	TransferInspectionDto as TransferInspection,
	UciOptionDto as UciOption,
	UpdateProgressDto as UpdateProgress,
	VariantDto as TrackerVariant,
} from "../bindings";

export type PasteConflict = Extract<PasteOutcome, { kind: "conflict" }>;
export type PasteApplied = Extract<PasteOutcome, { kind: "applied" }>;
export type ClipboardPaneKind = "system" | "app";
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
	| "build-book-cache"
	| "classify-openings"
	| "purge";

// --- Frontend-owned types (kept) -------------------------------------------
// UI model shapes with no exact backend counterpart, or deliberately
// narrower than the wire shape. The IPC boundary casts/maps to these where
// the runtime JSON provably satisfies them.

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

export interface FavoriteEntry extends FsEntry {
	status: FavoriteStatus;
	error: string | null;
}

/** A pinned folder row: always a directory, with availability reporting so
 * missing or inaccessible pins render as dimmed error rows instead of vanishing. */
export interface PinnedFolderEntry extends FsEntry {
	status: FavoriteStatus;
	error: string | null;
}

export const GAME_RESULTS = ["1-0", "0-1", "1/2-1/2", "*"] as const;

export type GameResult = (typeof GAME_RESULTS)[number];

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
	/** First and last ECO code of a range, e.g. `B90` and `B99`. */
	ecoFrom?: string;
	ecoTo?: string;
	/** Text the opening's name must contain, ignoring case. */
	opening?: string;
	boardMode?: "exact" | "mask";
	boardFen?: string;
	boardPieces?: { piece: string; color: string; square: string }[];
}

export type DbKind = "chess_browser" | "pgn" | "chessbase";

export interface OpenDatabase {
	path: string;
	name: string;
	kind: DbKind;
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

export interface CopyGameRequest {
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
	pinnedFolders: string[];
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
	/** Look for a new release at startup; anything but `false` is on. */
	checkForUpdates?: boolean | null;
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

export interface ConfigLoadResult {
	config: Config;
	status: ConfigLoadStatus;
	/** Computed from the already-loaded config at startup; no extra read. */
	diagnostics: ConfigDiagnostic[];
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

export interface EntityEntry {
	name: string;
	games: number;
	yearFrom?: number | null;
	yearTo?: number | null;
}

export type PasteMode = "auto" | "mainline" | "variation";

export interface AnnotatedGameDto {
	initial_comment: string | null;
	initial_tags: CommentTag[];
	moves: AnnotatedMoveDto[];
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

export type ExplorerSortBy = "name" | "type" | "size" | "mtime";

export type ExplorerSortDirection = "asc" | "desc";

export interface ExplorerSortConfig {
	sortBy: ExplorerSortBy;
	direction: ExplorerSortDirection;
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
	/** What `games.dat` holds; filled by the deep checks only. */
	gamesFile: GamesFileStats | null;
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

// --- Task result payloads (kept) --------------------------------------------
// These report shapes travel inside TaskDto.result (typed `unknown`), so
// specta never exports them; they are mirrored here by hand.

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

export interface TrackerRanOutcome {
	fetched: number;
	added: number;
	restored: number;
	skipped: number;
	pages: number;
	complete: boolean;
}

export type TrackerRunOutcome =
	| "fresh"
	| "alreadyRunning"
	| { ran: TrackerRanOutcome };

export interface TrackerRunReport {
	trackerId: number;
	trackerName: string;
	databasePath: string;
	outcome: TrackerRunOutcome;
}
