import { Channel, invoke } from "@tauri-apps/api/core";
import { readText, writeText } from "@tauri-apps/plugin-clipboard-manager";
import { annotatedGameFromTree } from "./lib/annotations";
import { showError } from "./notify";
import type {
	AnnotatedGameDto,
	AnnotatedMoveDto,
	ClipboardDb,
	ClipboardMove,
	ClipboardPaneKind,
	ClipboardSource,
	ClipboardWriteBack,
	Config,
	ConfigDiagnostic,
	ConfigLoadResult,
	CopyGameRequest,
	DbCacheInfo,
	DeepChecks,
	EngineConfig,
	EngineHandshake,
	EngineInfo,
	EntityEntry,
	EntryMoveReport,
	EntryOperationReport,
	FavoriteEntry,
	FileProperties,
	FsEntry,
	GameFilter,
	GameRecord,
	GameTagsView,
	GameViewData,
	MoveResultDto,
	PasteMode,
	PasteOutcome,
	PgnParseError,
	PositionInfoDto,
	StyleCatalog,
} from "./types";

export type {
	BoardBehaviorConfig,
	ColumnConfig,
	Config,
	ConfigDiagnostic,
	ConfigLoadResult,
	EngineConfig,
	GameViewerConfig,
	StyleCatalog,
	ThemeMode,
} from "./types";

export interface CommandError {
	code: string;
	message: string;
}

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

async function request<T>(
	cmd: string,
	args: Record<string, unknown>,
	opts?: RequestOptions,
): Promise<T> {
	try {
		return await invoke<T>(cmd, args);
	} catch (e) {
		const err = extractError(e);
		if (!opts?.silent) {
			showError("Error", err.message);
		}
		throw err;
	}
}

export function listDirectory(path: string): Promise<FsEntry[]> {
	return request<FsEntry[]>("list_directory", { path }, { silent: true });
}

export function getDefaultDirectory(): Promise<string> {
	return request<string>("get_default_directory", {});
}

export function saveKeybindings(
	keybindings: Record<string, string[]>,
): Promise<void> {
	return request<void>("save_keybindings", { keybindings }, { silent: true });
}

export function createDatabase(
	parentPath: string,
	name: string,
): Promise<FsEntry> {
	return request<FsEntry>(
		"create_database",
		{ parentPath, name },
		{ silent: true },
	);
}

export function createPgnDatabase(
	parentPath: string,
	name: string,
): Promise<FsEntry> {
	return request<FsEntry>(
		"create_pgn_database",
		{ parentPath, name },
		{ silent: true },
	);
}

export function createFolder(
	parentPath: string,
	name: string,
): Promise<FsEntry> {
	return request<FsEntry>(
		"create_folder",
		{ parentPath, name },
		{ silent: true },
	);
}

export function renameEntry(path: string, newName: string): Promise<FsEntry> {
	return request<FsEntry>("rename_entry", { path, newName }, { silent: true });
}

export function trashEntries(paths: string[]): Promise<EntryOperationReport> {
	return request<EntryOperationReport>(
		"trash_entries",
		{ paths },
		{ silent: true },
	);
}

export function deleteEntries(paths: string[]): Promise<EntryOperationReport> {
	return request<EntryOperationReport>(
		"delete_entries",
		{ paths },
		{ silent: true },
	);
}

export function moveEntries(
	paths: string[],
	destinationDir: string,
): Promise<EntryMoveReport> {
	return request<EntryMoveReport>(
		"move_entries",
		{ paths, destinationDir },
		{ silent: true },
	);
}

export function openDatabase(path: string): Promise<void> {
	return request<void>("open_database", { path }, { silent: true });
}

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

export function idsSelector(ids: number[]): GameSelector {
	return { kind: "ids", ids };
}

export interface SelectionStats {
	total: number;
	deletable: number;
	restorable: number;
}

export interface GameIdsPage {
	total: number;
	offset: number;
	ids: number[];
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
	return request<GamesPage>(
		"query_games",
		{
			path,
			query: { filter, offset, limit, sortColumn, descending, includeTotal },
		},
		{ silent: true },
	);
}

export function listPlayers(path: string): Promise<EntityEntry[]> {
	return request<EntityEntry[]>("list_players", { path }, { silent: true });
}

export function listEvents(path: string): Promise<EntityEntry[]> {
	return request<EntityEntry[]>("list_events", { path }, { silent: true });
}

/** Shared entity-cache state for a database path (properties dialog). */
export function dbCacheInfo(path: string): Promise<DbCacheInfo> {
	return request<DbCacheInfo>("db_cache_info", { path }, { silent: true });
}

/**
 * Drops the shared entity cache for `path` and broadcasts
 * `db-cache-cleared`, which makes every window forget its JS snapshot and
 * reload an open pane of that database from fresh queries.
 */
export function clearDbCache(path: string): Promise<void> {
	return request<void>("clear_db_cache", { path }, { silent: true });
}

export function loadGame(
	dbPath: string,
	gameId: number,
): Promise<GameViewData> {
	return request<GameViewData>(
		"load_game",
		{ path: dbPath, gameId },
		{ silent: true },
	);
}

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
	return request<void>(
		"save_game",
		{
			path: dbPath,
			req: {
				gameId,
				initialFen,
				initialComment,
				initialTags,
				annotations,
				tags,
			},
		},
		{ silent: true },
	);
}

export function newGameView(): Promise<GameViewData> {
	return request<GameViewData>("new_game_view", {}, { silent: true });
}

export function copyGamePgn(
	dbPath: string,
	format: "chess_browser" | "pgn",
	newGame: boolean,
	req: CopyGameRequest,
): Promise<string> {
	return request<string>("copy_game_pgn", {
		path: dbPath,
		format,
		newGame,
		req,
	});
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
	return request<PasteOutcome>("apply_paste_game", { req });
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
	return request<number>(
		"create_game",
		{
			path: dbPath,
			req: { initialFen, initialComment, initialTags, annotations, tags },
		},
		{ silent: true },
	);
}

export function deleteGames(
	dbPath: string,
	selector: GameSelector,
): Promise<number> {
	return request<number>(
		"delete_games",
		{ path: dbPath, selector },
		{ silent: true },
	);
}

export function restoreGames(
	dbPath: string,
	selector: GameSelector,
): Promise<number> {
	return request<number>(
		"restore_games",
		{ path: dbPath, selector },
		{ silent: true },
	);
}

export function selectionStats(
	dbPath: string,
	selector: GameSelector,
): Promise<SelectionStats> {
	return request<SelectionStats>(
		"selection_stats",
		{ path: dbPath, selector },
		{ silent: true },
	);
}

export function cancelIndexRebuild(path: string): Promise<boolean> {
	return request<boolean>("cancel_index_rebuild", { path }, { silent: true });
}

export function queryGameIds(
	path: string,
	filter: GameFilter | null,
	sortColumn: keyof GameRecord,
	descending: boolean,
	offset: number,
	limit: number,
): Promise<GameIdsPage> {
	return request<GameIdsPage>(
		"query_game_ids",
		{
			path,
			filter,
			sortColumn,
			descending,
			offset,
			limit,
		},
		{ silent: true },
	);
}

export function pgnDeleteGames(
	dbPath: string,
	indices: number[],
): Promise<number> {
	return request<number>(
		"pgn_delete_games",
		{ path: dbPath, indices },
		{ silent: true },
	);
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
	return request<GamesPage>(
		"pgn_query_games",
		{
			path,
			query: { filter, offset, limit, sortColumn, descending, includeTotal },
		},
		{ silent: true },
	);
}

/** Sections of a PGN file that failed to parse (lazy status-banner data). */
export function pgnParseErrors(path: string): Promise<PgnParseError[]> {
	return request<PgnParseError[]>(
		"pgn_parse_errors",
		{ path },
		{ silent: true },
	);
}

/** Resolves an ids/all-matching selection into PGN file ordinals. */
export function pgnMatchingIds(
	path: string,
	selector: GameSelector,
): Promise<number[]> {
	return request<number[]>(
		"pgn_matching_ids",
		{ path, selector },
		{ silent: true },
	);
}

export function pgnLoadGame(
	dbPath: string,
	gameId: number,
): Promise<GameViewData> {
	return request<GameViewData>(
		"pgn_load_game",
		{ path: dbPath, gameId },
		{ silent: true },
	);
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
	return request<void>(
		"pgn_save_game",
		{
			path: dbPath,
			req: {
				gameId,
				initialFen,
				initialComment,
				initialTags,
				annotations,
				tags,
			},
		},
		{ silent: true },
	);
}

export function pgnCreateGame(
	dbPath: string,
	initialFen: string,
	initialComment: string | null,
	initialTags: GameViewData["initial_tags"],
	annotations: AnnotatedMoveDto[],
	tags: GameTagsView,
): Promise<number> {
	return request<number>(
		"pgn_create_game",
		{
			path: dbPath,
			req: { initialFen, initialComment, initialTags, annotations, tags },
		},
		{ silent: true },
	);
}

export function validateMove(fen: string, uci: string): Promise<MoveResultDto> {
	return request<MoveResultDto>(
		"validate_move",
		{ fen, uci },
		{ silent: true },
	);
}

/** Validates a FEN (shakmaty rejects illegal positions) and returns the
 * static description needed to seed a game tree root. */
export function positionInfo(fen: string): Promise<PositionInfoDto> {
	return request<PositionInfoDto>("position_info", { fen }, { silent: true });
}

export interface BoardStateInfo {
	label: string;
	title: string;
	fen: string;
}

export function setBoardState(
	label: string,
	title: string,
	fen: string,
): Promise<void> {
	return request<void>("set_board_state", { label, title, fen });
}

export function removeBoardState(label: string): Promise<void> {
	return request<void>("remove_board_state", { label });
}

export function listBoardStates(): Promise<BoardStateInfo[]> {
	return request<BoardStateInfo[]>("list_board_states", {});
}

export function getConfig(): Promise<Config> {
	return request<Config>("get_config", {});
}

export function getConfigStartup(): Promise<ConfigLoadResult> {
	return request<ConfigLoadResult>("get_config_startup", {});
}

export function getConfigDirectory(): Promise<string> {
	return request<string>("get_config_directory", {});
}

export function resolveConfigAsset(path: string): Promise<string> {
	return request<string>("resolve_config_asset", { path }, { silent: true });
}

export function getStyleCatalog(): Promise<StyleCatalog> {
	return request<StyleCatalog>("get_style_catalog", {});
}

export function getConfigDiagnostics(): Promise<ConfigDiagnostic[]> {
	return request<ConfigDiagnostic[]>("get_config_diagnostics", {});
}

export function saveConfig(config: Config): Promise<void> {
	return request<void>("save_config", { config }, { silent: true });
}

export function resolveFavorites(paths: string[]): Promise<FavoriteEntry[]> {
	return request<FavoriteEntry[]>("resolve_favorites", { paths });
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

export function copyGamesPgn(
	path: string,
	format: string,
	selector: GameSelector,
): Promise<CopyGamesPgnResult> {
	return request<CopyGamesPgnResult>(
		"copy_games_pgn",
		{ path, format, selector },
		{ silent: true },
	);
}

export function pasteFromClipboard(
	path: string,
	format: string,
	osText: string,
): Promise<PasteResolveResult> {
	return request<PasteResolveResult>(
		"paste_from_clipboard",
		{ path, format, osText },
		{ silent: true },
	);
}

export function pasteGamesAppClipboard(
	path: string,
	format: string,
): Promise<IngestReport> {
	return request<IngestReport>(
		"paste_games_app_clipboard",
		{ path, format },
		{ silent: true },
	);
}

export function pasteGamesBoth(
	path: string,
	format: string,
	osText: string,
): Promise<IngestReport> {
	return request<IngestReport>(
		"paste_games_both",
		{ path, format, osText },
		{ silent: true },
	);
}

export function pasteGames(
	path: string,
	format: string,
	pgn: string,
): Promise<IngestReport> {
	return request<IngestReport>(
		"paste_games",
		{ path, format, pgn },
		{ silent: true },
	);
}

export function getFileProperties(path: string): Promise<FileProperties> {
	return request<FileProperties>(
		"get_file_properties",
		{ path },
		{ silent: true },
	);
}

/**
 * The O(database size) checks (exact compression stats, structural
 * integrity, source-file stats) that `getFileProperties` skips so the dialog
 * opens instantly.
 */
export function getDbDeepProperties(path: string): Promise<DeepChecks> {
	return request<DeepChecks>(
		"get_db_deep_properties",
		{ path },
		{ silent: true },
	);
}

/**
 * The zstd level imports into this database use by default; `null` when the
 * database has no stored default (the built-in default of 3 applies).
 */
export function getCompressionLevel(path: string): Promise<number | null> {
	return request<number | null>(
		"get_compression_level",
		{ dbPath: path },
		{ silent: true },
	);
}

/**
 * Stores (`level`) or resets (`null`) the database's default compression
 * level for imports. Returns the effective default afterwards.
 */
export function setCompressionLevel(
	path: string,
	level: number | null,
): Promise<number | null> {
	return request<number | null>(
		"set_compression_level",
		{ dbPath: path, level },
		{ silent: true },
	);
}

// --- Book tab (opening explorer) ---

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

/** How usable a cbdb's position index is for book queries right now. */
export function bookIndexStatus(path: string): Promise<BookIndexStatus> {
	return request<BookIndexStatus>(
		"book_index_status",
		{ path },
		{ silent: true },
	);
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
	return request<BookPositionStats>(
		"book_moves",
		{ path, fen, limit: limit ?? null },
		{ silent: true },
	);
}

export function engineHandshake(path: string): Promise<EngineHandshake> {
	return request<EngineHandshake>(
		"engine_handshake",
		{ path },
		{ silent: true },
	);
}

export function autodetectStockfish(): Promise<EngineConfig | null> {
	return request<EngineConfig | null>(
		"autodetect_stockfish",
		{},
		{ silent: true },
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
	const channel = new Channel<EngineInfo>();
	channel.onmessage = (info) => onInfo(info);
	return request<void>(
		"engine_start",
		{ label, config, fen, maxDepth, stopAtMaxDepth, onInfo: channel },
		{ silent: true },
	);
}

export function engineSetPosition(label: string, fen: string): Promise<void> {
	return request<void>("engine_set_position", { label, fen }, { silent: true });
}

export function engineContinue(label: string): Promise<void> {
	return request<void>("engine_continue", { label }, { silent: true });
}

export function enginePause(label: string): Promise<void> {
	return request<void>("engine_pause", { label }, { silent: true });
}

export function engineStop(label: string): Promise<void> {
	return request<void>("engine_stop", { label }, { silent: true });
}

export function clipboardList(): Promise<ClipboardDb> {
	return request<ClipboardDb>("clipboard_list", {}, { silent: true });
}

export function clipboardSystemList(): Promise<ClipboardSource> {
	return request<ClipboardSource>(
		"clipboard_system_list",
		{},
		{ silent: true },
	);
}

export function getAppClipboardPath(): Promise<string> {
	return request<string>("get_app_clipboard_path", {}, { silent: true });
}

export function clipboardLoadGame(
	pane: ClipboardPaneKind,
	gameId: number,
): Promise<GameViewData> {
	return request<GameViewData>(
		"clipboard_load_game",
		{ pane, gameId },
		{ silent: true },
	);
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
	return request<ClipboardWriteBack>("clipboard_save_game", {
		pane,
		gameId,
		req: {
			gameId,
			initialFen,
			initialComment,
			initialTags,
			annotations,
			tags,
		},
	});
}

export function clipboardCreateGame(
	pane: ClipboardPaneKind,
	initialFen: string,
	initialComment: string | null,
	initialTags: GameViewData["initial_tags"],
	annotations: AnnotatedMoveDto[],
	tags: GameTagsView,
): Promise<number> {
	return request<number>(
		"clipboard_create_game",
		{
			pane,
			req: { initialFen, initialComment, initialTags, annotations, tags },
		},
		{ silent: true },
	);
}

export function clipboardDeleteGames(
	pane: ClipboardPaneKind,
	ids: number[],
): Promise<number> {
	return request<number>(
		"clipboard_delete_games",
		{ pane, ids },
		{ silent: true },
	);
}

export function clipboardMoveGames(
	sourcePane: ClipboardPaneKind,
	ids: number[],
): Promise<ClipboardMove> {
	return request<ClipboardMove>(
		"clipboard_move",
		{ sourcePane, ids },
		{ silent: true },
	);
}

export function clipboardCopyGame(
	pane: ClipboardPaneKind,
	gameId: number,
	req: CopyGameRequest,
): Promise<string> {
	return request<string>(
		"clipboard_copy_game",
		{ pane, gameId, req },
		{ silent: true },
	);
}

export function appendGamesToAppClipboard(
	path: string,
	format: "chess_browser" | "pgn" | "chessbase",
	selector: GameSelector,
): Promise<number> {
	return request<number>(
		"append_games_to_app_clipboard",
		{ path, format, selector },
		{ silent: true },
	);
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

export function inspectGameTransfer(
	sources: TransferSourceCommand[],
): Promise<TransferInspection[]> {
	return request<TransferInspection[]>(
		"inspect_game_transfer",
		{ sources },
		{ silent: true },
	);
}

export function clearAppClipboard(): Promise<void> {
	return request<void>("clear_app_clipboard", {}, { silent: true });
}

// ---------------------------------------------------------------------------
// Background tasks
// ---------------------------------------------------------------------------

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

/** Creates an import task for PGN files; it starts in awaiting-confirmation. */
export function createImportTask(
	dbPath: string,
	pgnPaths: string[],
): Promise<Task> {
	return request<Task>(
		"create_import_task",
		{ dbPath, pgnPaths },
		{ silent: true },
	);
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
	return request<Task>(
		"create_game_transfer_task",
		{
			sources: params.sources,
			destinationKind: params.destinationKind,
			destinationPath: params.destinationPath,
			destinationPane: params.destinationPane,
			destinationName: params.destinationName,
			autoConfirmMs: params.autoConfirmMs ?? null,
		},
		{ silent: true },
	);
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

/** Creates and immediately starts (or queues) a maintenance/bulk-edit task. */
export function createMaintenanceTask(
	kind: MaintenanceTaskKind,
	path: string,
	selector?: GameSelector,
): Promise<Task> {
	return request<Task>(
		"create_maintenance_task",
		{ kind, path, selector: selector ?? null },
		{ silent: true },
	);
}

export function listTasks(): Promise<Task[]> {
	return request<Task[]>("list_tasks", {}, { silent: true });
}

export function startTask(id: number): Promise<Task> {
	return request<Task>("start_task", { id }, { silent: true });
}

export function cancelTask(id: number): Promise<Task> {
	return request<Task>("cancel_task", { id }, { silent: true });
}

export function removeTask(id: number): Promise<Task> {
	return request<Task>("remove_task", { id }, { silent: true });
}

export function clearFinishedTasks(): Promise<number> {
	return request<number>("clear_finished_tasks", {}, { silent: true });
}

/** Confirms quitting despite active background tasks. */
export function requestExit(): Promise<void> {
	return request<void>("request_exit", {}, { silent: true });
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
	return request<GamesPage>(
		"cbh_query_games",
		{
			path,
			query: { filter, offset, limit, sortColumn, descending, includeTotal },
		},
		{ silent: true },
	);
}

export function cbhLoadGame(
	path: string,
	gameId: number,
): Promise<GameViewData> {
	return request<GameViewData>(
		"cbh_load_game",
		{ path, gameId },
		{ silent: true },
	);
}

export function cbhListPlayers(path: string): Promise<EntityEntry[]> {
	return request<EntityEntry[]>("cbh_list_players", { path }, { silent: true });
}

export function cbhListEvents(path: string): Promise<EntityEntry[]> {
	return request<EntityEntry[]>("cbh_list_events", { path }, { silent: true });
}
