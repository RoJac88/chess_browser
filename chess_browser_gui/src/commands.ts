import { Channel } from "@tauri-apps/api/core";
import { readText, writeText } from "@tauri-apps/plugin-clipboard-manager";
import type {
	AnnotatedMove as AnnotatedMoveDto,
	BoardStateInfo,
	BookIndexStatusDto as BookIndexStatus,
	BookPositionStatsDto as BookPositionStats,
	ClipboardMoveDto as ClipboardMove,
	ClipboardSourceDto as ClipboardSource,
	ClipboardWriteBackDto as ClipboardWriteBack,
	CommandError,
	CommentTag,
	ComponentVersionDto as ComponentVersion,
	CompressionStatsDto as CompressionStats,
	ConfigDiagnostic,
	ConfigLoadStatus,
	ConfigPatch_Deserialize,
	CopyGamesPgnDto as CopyGamesPgnResult,
	EntityCacheInfo as DbCacheInfo,
	DeepChecksDto as DeepChecks,
	EngineHandshakeDto as EngineHandshake,
	EngineInfoDto,
	EngineLineDto as EngineLine,
	EntryMoveReport,
	EntryOperationReport,
	FavoriteStatus,
	StorageEntryDto as FileSizeEntry,
	FilterCoverageDto as FilterCoverage,
	FilterDto,
	FsEntry,
	GameRecordDto as GameRecord,
	GameSelectorDto,
	GamesPageDto as GamesPage,
	GamesQueryDto,
	GameViewData,
	ImportedFileDto as ImportedFileInfo,
	IndexDto as IndexInfo,
	IngestReportDto as IngestReport,
	IntegrityProblemDto as IntegrityProblem,
	MoveResult as MoveResultDto,
	PasteOutcomeDto as PasteOutcome,
	PasteResolveDto as PasteResolveResult,
	PgnErrorDto as PgnParseError,
	PositionInfo as PositionInfoDto,
	ReplyMoves,
	SaveGameTagsDto,
	SelectionStatsDto as SelectionStats,
	StorageEntryDto as StorageEntry,
	StyleCatalog,
	TaskDto as Task,
	TransferInspectionDto as TransferInspection,
	TransferSourceDto,
} from "./bindings";
import { commands as gen } from "./bindings";
import { annotatedGameFromTree } from "./lib/annotations";
import { showError } from "./notify";

// Re-export the canonical backend error shape. Every failure thrown below
// is normalized to this type via extractError.
export type { CommandError };

// --- Generated response DTOs, re-exported under their historic names ------
// These are verbatim backend shapes; the wire JSON is unchanged, so reads
// behave exactly as before.

export type {
	AnnotatedMove as AnnotatedMoveDto,
	BoardStateInfo,
	BookIndexStateDto as BookIndexState,
	BookIndexStatusDto as BookIndexStatus,
	BookMoveStatsDto as BookMoveStats,
	BookPositionStatsDto as BookPositionStats,
	ClipboardDbDto as ClipboardDb,
	ClipboardMoveDto as ClipboardMove,
	ClipboardSourceDto as ClipboardSource,
	ClipboardWriteBackDto as ClipboardWriteBack,
	CommentTag,
	ComponentVersionDto as ComponentVersion,
	CompressionStatsDto as CompressionStats,
	ConfigDiagnostic,
	ConfigLoadStatus,
	CopyGamesPgnDto as CopyGamesPgnResult,
	DatabasesChangedDto as DatabasesChangedPayload,
	DbCacheClearedDto as DbCacheClearedPayload,
	DeepChecksDto as DeepChecks,
	EngineHandshakeDto as EngineHandshake,
	EngineLineDto as EngineLine,
	EntityCacheInfo as DbCacheInfo,
	EntryMoveReport,
	EntryOperationFailure,
	EntryOperationReport,
	FavoriteStatus,
	FilterCoverageDto as FilterCoverage,
	FsEntry,
	FsEntryType,
	GameIdsPageDto,
	GameRecordDto as GameRecord,
	GamesPageDto as GamesPage,
	GameTreeNode,
	GameViewData,
	ImportedFileDto as ImportedFileInfo,
	IndexDto as IndexInfo,
	IngestReportDto as IngestReport,
	IntegrityProblemDto as IntegrityProblem,
	MoveIntel,
	MoveResult as MoveResultDto,
	PasteOutcomeDto as PasteOutcome,
	PasteResolveDto as PasteResolveResult,
	PasteSourceDto as PasteSourceCount,
	PasteSourcesDto as PasteSources,
	PgnErrorDto as PgnParseError,
	PositionInfo as PositionInfoDto,
	ReplyMoves,
	SelectionStatsDto as SelectionStats,
	SourcePresenceDto as SourcePresence,
	StorageEntryDto as StorageEntry,
	StorageEntryDto as FileSizeEntry,
	StyleCatalog,
	TaskDto as Task,
	TaskPayloadDto as TaskPayload,
	TaskProgressDto as TaskProgress,
	TaskStatusDto as TaskStatus,
	TransferInspectionDto as TransferInspection,
	UciOptionDto as UciOption,
} from "./bindings";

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

// --- Error handling ---------------------------------------------------------

export function extractError(e: unknown): CommandError {
	if (e != null && typeof e === "object") {
		const obj = e as Record<string, unknown>;
		if (typeof obj.message === "string") {
			return {
				code: typeof obj.code === "string" ? obj.code : "error",
				message: obj.message,
			};
		}
	}
	return {
		code: "error",
		message: typeof e === "string" ? e : String(e ?? "Unknown error"),
	};
}

interface RequestOptions {
	silent?: boolean;
}

type CommandResult<T> =
	| { status: "ok"; data: T }
	| { status: "error"; error: CommandError };

/** Unwraps a generated command's ok/error envelope; non-`silent` failures
 * toast before rethrowing the normalized CommandError. Transport-level
 * throws (thrown Error instances, which typedError rethrows) are normalized
 * the same way, preserving the old request() catch-all contract. */
async function fromResult<T>(
	result: Promise<CommandResult<T>>,
	opts?: RequestOptions,
): Promise<T> {
	let r: CommandResult<T>;
	try {
		r = await result;
	} catch (e) {
		const err = extractError(e);
		if (!opts?.silent) {
			showError("Error", err.message);
		}
		throw err;
	}
	if (r.status === "error") {
		const err = extractError(r.error);
		if (!opts?.silent) {
			showError("Error", err.message);
		}
		throw err;
	}
	return r.data;
}

/** Same toast-and-rethrow contract for infallible commands, whose generated
 * bindings return the raw invoke promise. */
async function fromRaw<T>(
	promise: Promise<T>,
	opts?: RequestOptions,
): Promise<T> {
	try {
		return await promise;
	} catch (e) {
		const err = extractError(e);
		if (!opts?.silent) {
			showError("Error", err.message);
		}
		throw err;
	}
}

// --- Frontend-to-wire mappings ------------------------------------------------
// The generated bindings take backend DTO shapes. These helpers convert the
// frontend-owned partial/select shapes; omitted keys and nulls are
// equivalent on the wire (backend #[serde(default)]).

function toFilterDto(filter: GameFilter): FilterDto {
	return {
		player: filter.player ?? null,
		white: filter.white ?? null,
		black: filter.black ?? null,
		ignoreColors: filter.ignoreColors,
		whiteMinElo: filter.whiteMinElo ?? null,
		whiteMaxElo: filter.whiteMaxElo ?? null,
		blackMinElo: filter.blackMinElo ?? null,
		blackMaxElo: filter.blackMaxElo ?? null,
		minRatingDiff: filter.minRatingDiff ?? null,
		maxRatingDiff: filter.maxRatingDiff ?? null,
		event: filter.event ?? null,
		site: filter.site ?? null,
		round: filter.round ?? null,
		results: filter.results ?? null,
		dateFrom: filter.dateFrom ?? null,
		dateTo: filter.dateTo ?? null,
		minMoves: filter.minMoves ?? null,
		maxMoves: filter.maxMoves ?? null,
		boardMode: filter.boardMode ?? null,
		boardFen: filter.boardFen ?? null,
		boardPieces: filter.boardPieces ?? null,
	};
}

function toSelectorDto(selector: GameSelector): GameSelectorDto {
	if (selector.kind === "ids") {
		return { kind: "ids", ids: selector.ids };
	}
	return {
		kind: "allMatching",
		filter: selector.filter ? toFilterDto(selector.filter) : null,
		excludeIds: selector.excludeIds,
	};
}

function toTransferSourceDto(source: TransferSourceCommand): TransferSourceDto {
	return {
		sourceKind: source.sourceKind,
		sourcePath: source.sourcePath,
		sourcePane: source.sourcePane,
		sourceIds: source.sourceIds,
		allGames: source.allGames,
		selector: source.selector ? toSelectorDto(source.selector) : null,
		sourceName: source.sourceName,
	};
}

function toGamesQuery(
	filter: GameFilter,
	offset: number,
	limit: number,
	sortColumn: keyof GameRecord,
	descending: boolean,
	includeTotal = true,
): GamesQueryDto {
	return {
		filter: toFilterDto(filter),
		offset,
		limit,
		sortColumn,
		descending,
		includeTotal,
	};
}

function toTagsDto(tags: GameTagsView): SaveGameTagsDto {
	return {
		white: tags.white,
		black: tags.black,
		white_elo: tags.white_elo,
		black_elo: tags.black_elo,
		event: tags.event,
		site: tags.site,
		date: tags.date,
		round: tags.round,
		result: tags.result,
		custom_tags: tags.custom_tags,
	};
}

export function listDirectory(path: string): Promise<FsEntry[]> {
	return fromResult(gen.listDirectory(path), { silent: true });
}

export function getDefaultDirectory(): Promise<string> {
	return fromResult(gen.getDefaultDirectory());
}

export function createDatabase(
	parentPath: string,
	name: string,
): Promise<FsEntry> {
	return fromResult(gen.createDatabase(parentPath, name), { silent: true });
}

export function createPgnDatabase(
	parentPath: string,
	name: string,
): Promise<FsEntry> {
	return fromResult(gen.createPgnDatabase(parentPath, name), { silent: true });
}

export function createFolder(
	parentPath: string,
	name: string,
): Promise<FsEntry> {
	return fromResult(gen.createFolder(parentPath, name), { silent: true });
}

export function renameEntry(path: string, newName: string): Promise<FsEntry> {
	return fromResult(gen.renameEntry(path, newName), { silent: true });
}

export function trashEntries(paths: string[]): Promise<EntryOperationReport> {
	return fromResult(gen.trashEntries(paths), { silent: true });
}

export function deleteEntries(paths: string[]): Promise<EntryOperationReport> {
	return fromResult(gen.deleteEntries(paths), { silent: true });
}

export function moveEntries(
	paths: string[],
	destinationDir: string,
): Promise<EntryMoveReport> {
	return fromResult(gen.moveEntries(paths, destinationDir), { silent: true });
}

export function openDatabase(path: string): Promise<void> {
	return fromResult(gen.openDatabase(path), { silent: true }).then(() => {});
}

export function queryGames(
	path: string,
	filter: GameFilter,
	offset: number,
	limit: number,
	sortColumn: keyof GameRecord,
	descending: boolean,
	includeTotal = true,
): Promise<GamesPage> {
	return fromResult(
		gen.queryGames(
			path,
			toGamesQuery(filter, offset, limit, sortColumn, descending, includeTotal),
		),
		{ silent: true },
	);
}

export function listPlayers(path: string): Promise<EntityEntry[]> {
	return fromResult(gen.listPlayers(path), { silent: true });
}

export function listEvents(path: string): Promise<EntityEntry[]> {
	return fromResult(gen.listEvents(path), { silent: true });
}

/** Shared entity-cache state for a database path (properties dialog). */
export function dbCacheInfo(path: string): Promise<DbCacheInfo> {
	return fromRaw(gen.dbCacheInfo(path), { silent: true });
}

/**
 * Drops the shared entity cache for `path` and broadcasts
 * `db-cache-cleared`, which makes every window forget its JS snapshot and
 * reload an open pane of that database from fresh queries.
 */
export function clearDbCache(path: string): Promise<void> {
	return fromResult(gen.clearDbCache(path), { silent: true }).then(() => {});
}

export function loadGame(
	dbPath: string,
	gameId: number,
): Promise<GameViewData> {
	return fromResult(gen.loadGame(dbPath, gameId), { silent: true });
}

/**
 * Serialises the current game tree into the DTO the backend save/copy/paste
 * commands accept. Pure passthrough of `lib/annotations` (kept here so
 * callers have one import for everything IPC-shaped).
 */
export function treeToAnnotations(
	initialComment: string | null,
	initialTags: GameViewData["initial_tags"],
	tree: GameViewData["tree"],
): AnnotatedGameDto {
	return annotatedGameFromTree(initialComment, initialTags, tree);
}

export function saveGame(
	dbPath: string,
	gameId: number,
	initialFen: string,
	initialComment: string | null,
	initialTags: GameViewData["initial_tags"],
	annotations: AnnotatedMoveDto[],
	tags: GameTagsView,
): Promise<void> {
	return fromResult(
		gen.saveGame(dbPath, {
			gameId,
			initialFen,
			initialComment,
			initialTags,
			annotations,
			tags: toTagsDto(tags),
		}),
		{ silent: true },
	).then(() => {});
}

export function newGameView(): Promise<GameViewData> {
	return fromResult(gen.newGameView(), { silent: true });
}

export function copyGamePgn(
	dbPath: string,
	format: "chess_browser" | "pgn",
	newGame: boolean,
	req: CopyGameRequest,
): Promise<string> {
	return fromResult(gen.copyGamePgn(dbPath, format, newGame, req));
}

export function applyPasteGame(req: {
	gameId: number;
	initialFen: string;
	initialComment: string | null;
	initialTags: GameViewData["initial_tags"];
	annotations: AnnotatedMoveDto[];
	tags: GameTagsView;
	pgn: string;
	mode?: PasteMode;
}): Promise<PasteOutcome> {
	return fromResult(
		gen.applyPasteGame({
			gameId: req.gameId,
			initialFen: req.initialFen,
			initialComment: req.initialComment,
			initialTags: req.initialTags,
			annotations: req.annotations,
			tags: toTagsDto(req.tags),
			pgn: req.pgn,
			mode: req.mode ?? null,
		}),
	);
}

export function readClipboardText(): Promise<string> {
	return readText();
}

export function writeClipboardText(text: string): Promise<void> {
	return writeText(text);
}

export function createGame(
	dbPath: string,
	initialFen: string,
	initialComment: string | null,
	initialTags: GameViewData["initial_tags"],
	annotations: AnnotatedMoveDto[],
	tags: GameTagsView,
): Promise<number> {
	return fromResult(
		gen.createGame(dbPath, {
			initialFen,
			initialComment,
			initialTags,
			annotations,
			tags: toTagsDto(tags),
		}),
		{ silent: true },
	);
}

export function selectionStats(
	dbPath: string,
	selector: GameSelector,
): Promise<SelectionStats> {
	return fromResult(gen.selectionStats(dbPath, toSelectorDto(selector)), {
		silent: true,
	});
}

export function cancelIndexRebuild(path: string): Promise<boolean> {
	return fromResult(gen.cancelIndexRebuild(path), { silent: true });
}

export function pgnDeleteGames(
	dbPath: string,
	indices: number[],
): Promise<number> {
	return fromResult(gen.pgnDeleteGames(dbPath, indices), { silent: true });
}

/**
 * Server-side sorted, filtered, paged listing for PGN files. Mirrors
 * `queryGames`; the backend evaluates filters over the in-memory catalog.
 */
export function pgnQueryGames(
	path: string,
	filter: GameFilter,
	offset: number,
	limit: number,
	sortColumn: keyof GameRecord,
	descending: boolean,
	includeTotal = true,
): Promise<GamesPage> {
	return fromResult(
		gen.pgnQueryGames(
			path,
			toGamesQuery(filter, offset, limit, sortColumn, descending, includeTotal),
		),
		{ silent: true },
	);
}

/** Sections of a PGN file that failed to parse (lazy status-banner data). */
export function pgnParseErrors(path: string): Promise<PgnParseError[]> {
	return fromResult(gen.pgnParseErrors(path), { silent: true });
}

/** Resolves an ids/all-matching selection into PGN file ordinals. */
export function pgnMatchingIds(
	path: string,
	selector: GameSelector,
): Promise<number[]> {
	return fromResult(gen.pgnMatchingIds(path, toSelectorDto(selector)), {
		silent: true,
	});
}

export function pgnLoadGame(
	dbPath: string,
	gameId: number,
): Promise<GameViewData> {
	return fromResult(gen.pgnLoadGame(dbPath, gameId), { silent: true });
}

export function pgnSaveGame(
	dbPath: string,
	gameId: number,
	initialFen: string,
	initialComment: string | null,
	initialTags: GameViewData["initial_tags"],
	annotations: AnnotatedMoveDto[],
	tags: GameTagsView,
): Promise<void> {
	return fromResult(
		gen.pgnSaveGame(dbPath, {
			gameId,
			initialFen,
			initialComment,
			initialTags,
			annotations,
			tags: toTagsDto(tags),
		}),
		{ silent: true },
	).then(() => {});
}

export function pgnCreateGame(
	dbPath: string,
	initialFen: string,
	initialComment: string | null,
	initialTags: GameViewData["initial_tags"],
	annotations: AnnotatedMoveDto[],
	tags: GameTagsView,
): Promise<number> {
	return fromResult(
		gen.pgnCreateGame(dbPath, {
			initialFen,
			initialComment,
			initialTags,
			annotations,
			tags: toTagsDto(tags),
		}),
		{ silent: true },
	);
}

export function validateMove(fen: string, uci: string): Promise<MoveResultDto> {
	return fromResult(gen.validateMove(fen, uci), { silent: true });
}

/** Validates a FEN (shakmaty rejects illegal positions) and returns the
 * static description needed to seed a game tree root. */
export function positionInfo(fen: string): Promise<PositionInfoDto> {
	return fromResult(gen.positionInfo(fen), { silent: true });
}

/** Per-root-move engine intel (check flag, post-move threat, opponent reply
 * map) for the Heumas suggester's strategic ranking. */
export function replyMoves(fen: string): Promise<ReplyMoves> {
	return fromResult(gen.replyMoves(fen), { silent: true });
}

export function setBoardState(
	label: string,
	title: string,
	fen: string,
): Promise<void> {
	return fromRaw(gen.setBoardState(label, title, fen));
}

export function removeBoardState(label: string): Promise<void> {
	return fromRaw(gen.removeBoardState(label));
}

export function listBoardStates(): Promise<BoardStateInfo[]> {
	return fromRaw(gen.listBoardStates(), { silent: true });
}

export function getConfigStartup(): Promise<ConfigLoadResult> {
	// The Serialize variant is the complete on-disk config; the cast only
	// reconciles the TS view (required backend keys vs the frontend model).
	return fromRaw(gen.getConfigStartup()).then((r) => r as ConfigLoadResult);
}

export function getConfigDirectory(): Promise<string> {
	return fromRaw(gen.getConfigDirectory());
}

export function resolveConfigAsset(path: string): Promise<string> {
	return fromResult(gen.resolveConfigAsset(path), { silent: true });
}

export function getStyleCatalog(): Promise<StyleCatalog> {
	return fromRaw(gen.getStyleCatalog());
}

export function saveConfig(patch: ConfigPatch): Promise<void> {
	return fromResult(gen.saveConfig(patch as ConfigPatch_Deserialize), {
		silent: true,
	}).then(() => {});
}

export function resolveFavorites(paths: string[]): Promise<FavoriteEntry[]> {
	// The backend never sends size fields for favorites; the cast only
	// reconciles the TS view with the FsEntry-based row contract the
	// explorer renders (missing keys read as undefined, as before).
	return fromResult(gen.resolveFavorites(paths)).then(
		(r) => r as unknown as FavoriteEntry[],
	);
}

export function resolvePinnedFolders(
	paths: string[],
): Promise<PinnedFolderEntry[]> {
	return fromResult(gen.resolvePinnedFolders(paths));
}

export function copyGamesPgn(
	path: string,
	format: string,
	selector: GameSelector,
): Promise<CopyGamesPgnResult> {
	return fromResult(gen.copyGamesPgn(path, format, toSelectorDto(selector)), {
		silent: true,
	});
}

export function pasteFromClipboard(
	path: string,
	format: string,
	osText: string,
): Promise<PasteResolveResult> {
	return fromResult(gen.pasteFromClipboard(path, format, osText), {
		silent: true,
	});
}

export function pasteGamesAppClipboard(
	path: string,
	format: string,
): Promise<IngestReport> {
	return fromResult(gen.pasteGamesAppClipboard(path, format), { silent: true });
}

export function pasteGamesBoth(
	path: string,
	format: string,
	osText: string,
): Promise<IngestReport> {
	return fromResult(gen.pasteGamesBoth(path, format, osText), { silent: true });
}

export function pasteGames(
	path: string,
	format: string,
	pgn: string,
): Promise<IngestReport> {
	return fromResult(gen.pasteGames(path, format, pgn), { silent: true });
}

export function getFileProperties(path: string): Promise<FileProperties> {
	return fromResult(gen.getFileProperties(path), { silent: true }).then(
		(r) => r as FileProperties,
	);
}

/**
 * The O(database size) checks (exact compression stats, structural
 * integrity, source-file stats) that `getFileProperties` skips so the dialog
 * opens instantly.
 */
export function getDbDeepProperties(path: string): Promise<DeepChecks> {
	return fromResult(gen.getDbDeepProperties(path), { silent: true });
}

/**
 * The zstd level imports into this database use by default; `null` when the
 * database has no stored default (the built-in default of 3 applies).
 */
export function getCompressionLevel(path: string): Promise<number | null> {
	return fromResult(gen.getCompressionLevel(path), { silent: true });
}

/**
 * Stores (`level`) or resets (`null`) the database's default compression
 * level for imports. Returns the effective default afterwards.
 */
export function setCompressionLevel(
	path: string,
	level: number | null,
): Promise<number | null> {
	return fromResult(gen.setCompressionLevel(path, level), { silent: true });
}

// --- Book tab (opening explorer) ---

/** How usable a cbdb's position index is for book queries right now. */
export function bookIndexStatus(path: string): Promise<BookIndexStatus> {
	return fromResult(gen.bookIndexStatus(path), { silent: true });
}

/**
 * Opening-book statistics for one position: per-move game counts, result
 * distribution and rating performance, streamed from the position index.
 * Never triggers an index rebuild; browse stale data when present.
 */
export function bookMoves(
	path: string,
	fen: string,
	limit?: number,
): Promise<BookPositionStats> {
	return fromResult(gen.bookMoves(path, fen, limit ?? null), { silent: true });
}

export function engineHandshake(path: string): Promise<EngineHandshake> {
	return fromResult(gen.engineHandshake(path), { silent: true });
}

export function autodetectStockfish(): Promise<EngineConfig | null> {
	// The backend always sends the complete config (no skipped keys); the
	// fallbacks below only satisfy the frontend model's required fields.
	return fromResult(gen.autodetectStockfish(), { silent: true }).then((cfg) =>
		cfg == null
			? null
			: {
					name: cfg.name ?? "",
					path: cfg.path ?? "",
					settings: {
						threads: cfg.settings?.threads ?? 4,
						hash: cfg.settings?.hash ?? 128,
						multiPv: cfg.settings?.multiPv ?? 1,
						moveOverhead: cfg.settings?.moveOverhead ?? 10,
						ponder: cfg.settings?.ponder ?? false,
						ownBook: cfg.settings?.ownBook ?? true,
						limitStrength: cfg.settings?.limitStrength ?? false,
					},
					advanced: cfg.advanced ?? {},
				},
	);
}

export function engineStart(
	label: string,
	config: EngineConfig,
	fen: string,
	maxDepth: number,
	stopAtMaxDepth: boolean,
	onInfo: (info: EngineInfo) => void,
): Promise<void> {
	const channel = new Channel<EngineInfoDto>();
	// The payload is the backend EngineInfoDto JSON the callback type has
	// always described; the cast only narrows `status` to EngineStatus.
	channel.onmessage = (info) => onInfo(info as EngineInfo);
	return fromResult(
		gen.engineStart(label, config, fen, maxDepth, stopAtMaxDepth, channel),
		{ silent: true },
	).then(() => {});
}

export function engineSetPosition(label: string, fen: string): Promise<void> {
	return fromResult(gen.engineSetPosition(label, fen), { silent: true }).then(
		() => {},
	);
}

export function engineContinue(label: string): Promise<void> {
	return fromResult(gen.engineContinue(label), { silent: true }).then(() => {});
}

export function enginePause(label: string): Promise<void> {
	return fromResult(gen.enginePause(label), { silent: true }).then(() => {});
}

export function engineStop(label: string): Promise<void> {
	return fromResult(gen.engineStop(label), { silent: true }).then(() => {});
}

export function clipboardSystemList(): Promise<ClipboardSource> {
	return fromResult(gen.clipboardSystemList(), { silent: true });
}

export function getAppClipboardPath(): Promise<string> {
	return fromRaw(gen.getAppClipboardPath());
}

export function ensureAppClipboard(): Promise<void> {
	return fromResult(gen.ensureAppClipboard(), { silent: true }).then(() => {});
}

export function clipboardLoadGame(
	pane: ClipboardPaneKind,
	gameId: number,
): Promise<GameViewData> {
	return fromResult(gen.clipboardLoadGame(pane, gameId), { silent: true });
}

export function clipboardSaveGame(
	pane: ClipboardPaneKind,
	gameId: number,
	initialFen: string,
	initialComment: string | null,
	initialTags: GameViewData["initial_tags"],
	annotations: AnnotatedMoveDto[],
	tags: GameTagsView,
): Promise<ClipboardWriteBack> {
	return fromResult(
		gen.clipboardSaveGame(pane, gameId, {
			gameId,
			initialFen,
			initialComment,
			initialTags,
			annotations,
			tags: toTagsDto(tags),
		}),
	);
}

export function clipboardCreateGame(
	pane: ClipboardPaneKind,
	initialFen: string,
	initialComment: string | null,
	initialTags: GameViewData["initial_tags"],
	annotations: AnnotatedMoveDto[],
	tags: GameTagsView,
): Promise<number> {
	return fromResult(
		gen.clipboardCreateGame(pane, {
			initialFen,
			initialComment,
			initialTags,
			annotations,
			tags: toTagsDto(tags),
		}),
		{ silent: true },
	);
}

export function clipboardDeleteGames(
	pane: ClipboardPaneKind,
	ids: number[],
): Promise<number> {
	return fromResult(gen.clipboardDeleteGames(pane, ids), { silent: true });
}

export function clipboardMoveGames(
	sourcePane: ClipboardPaneKind,
	ids: number[],
): Promise<ClipboardMove> {
	// The backend command was always `clipboard_move`; codegen emits the
	// verbatim name, so no special-casing is needed anymore.
	return fromResult(gen.clipboardMove(sourcePane, ids), { silent: true });
}

export function clipboardCopyGame(
	pane: ClipboardPaneKind,
	gameId: number,
	req: CopyGameRequest,
): Promise<string> {
	return fromResult(gen.clipboardCopyGame(pane, gameId, req), { silent: true });
}

export function appendGamesToAppClipboard(
	path: string,
	format: "chess_browser" | "pgn" | "chessbase",
	selector: GameSelector,
): Promise<number> {
	return fromResult(
		gen.appendGamesToAppClipboard(path, format, toSelectorDto(selector)),
		{
			silent: true,
		},
	);
}

export function inspectGameTransfer(
	sources: TransferSourceCommand[],
): Promise<TransferInspection[]> {
	return fromResult(gen.inspectGameTransfer(sources.map(toTransferSourceDto)), {
		silent: true,
	});
}

export function clearAppClipboard(): Promise<void> {
	return fromResult(gen.clearAppClipboard(), { silent: true }).then(() => {});
}

// ---------------------------------------------------------------------------
// Background tasks
// ---------------------------------------------------------------------------

/** Creates an import task for PGN files; it starts in awaiting-confirmation. */
export function createImportTask(
	dbPath: string,
	pgnPaths: string[],
): Promise<Task> {
	return fromResult(gen.createImportTask(dbPath, pgnPaths), { silent: true });
}

/** Creates a game-transfer task; pass autoConfirmMs to enable a countdown. */
export function createGameTransferTask(params: {
	sources: TransferSourceCommand[];
	destinationKind: string;
	destinationPath: string;
	destinationPane: string | null;
	destinationName: string;
	autoConfirmMs?: number;
}): Promise<Task> {
	return fromResult(
		gen.createGameTransferTask(
			params.sources.map(toTransferSourceDto),
			params.destinationKind,
			params.destinationPath,
			params.destinationPane,
			params.destinationName,
			params.autoConfirmMs ?? null,
		),
		{ silent: true },
	);
}

/** Creates and immediately starts (or queues) a maintenance task. */
export function createMaintenanceTask(
	kind: MaintenanceTaskKind,
	path: string,
): Promise<Task> {
	return fromResult(gen.createMaintenanceTask(kind, path), { silent: true });
}

/** Soft-deletes (deleted=true) or restores the selected CBDB games inline. */
export function setGamesDeleted(
	dbPath: string,
	selector: GameSelector,
	deleted: boolean,
): Promise<number> {
	return fromResult(
		gen.setGamesDeleted(dbPath, toSelectorDto(selector), deleted),
		{
			silent: true,
		},
	);
}

export function listTasks(): Promise<Task[]> {
	return fromResult(gen.listTasks(), { silent: true });
}

export function startTask(id: number): Promise<Task> {
	return fromResult(gen.startTask(id), { silent: true });
}

export function cancelTask(id: number): Promise<Task> {
	return fromResult(gen.cancelTask(id), { silent: true });
}

export function removeTask(id: number): Promise<Task> {
	return fromResult(gen.removeTask(id), { silent: true });
}

export function clearFinishedTasks(): Promise<number> {
	return fromResult(gen.clearFinishedTasks(), { silent: true });
}

/** Confirms quitting despite active background tasks. */
export function requestExit(): Promise<void> {
	return fromResult(gen.requestExit(), { silent: true }).then(() => {});
}

// --- ChessBase (classic CBH, read-only) ---

export function cbhQueryGames(
	path: string,
	filter: GameFilter,
	offset: number,
	limit: number,
	sortColumn: keyof GameRecord,
	descending: boolean,
	includeTotal = true,
): Promise<GamesPage> {
	return fromResult(
		gen.cbhQueryGames(
			path,
			toGamesQuery(filter, offset, limit, sortColumn, descending, includeTotal),
		),
		{ silent: true },
	);
}

export function cbhLoadGame(
	path: string,
	gameId: number,
): Promise<GameViewData> {
	return fromResult(gen.cbhLoadGame(path, gameId), { silent: true });
}

export function cbhListPlayers(path: string): Promise<EntityEntry[]> {
	return fromResult(gen.cbhListPlayers(path), { silent: true });
}

export function cbhListEvents(path: string): Promise<EntityEntry[]> {
	return fromResult(gen.cbhListEvents(path), { silent: true });
}
