import { Channel, invoke } from "@tauri-apps/api/core";
import { readText, writeText } from "@tauri-apps/plugin-clipboard-manager";
import type {
	BoardStateInfo,
	BookIndexStatus,
	BookPositionStats,
	CopyGamesPgnResult,
	GameSelector,
	GamesPage,
	IngestReport,
	MaintenanceTaskKind,
	PasteResolveResult,
	SelectionStats,
	Task,
	TransferInspection,
	TransferSourceCommand,
} from "./dto";
import { annotatedGameFromTree } from "./lib/annotations";
import { showError } from "./notify";

export type {
	BoardStateInfo,
	BookIndexState,
	BookIndexStatus,
	BookMoveStats,
	BookPositionStats,
	CopyGamesPgnResult,
	GameSelector,
	GamesPage,
	GameTransferReport,
	IngestReport,
	MaintenanceTaskKind,
	PasteResolveResult,
	PasteSourceCount,
	PasteSources,
	SelectionStats,
	Task,
	TaskPayload,
	TaskProgress,
	TaskStatus,
	TransferInspection,
	TransferSourceCommand,
} from "./dto";

import type {
	AnnotatedGameDto,
	AnnotatedMoveDto,
	ClipboardMove,
	ClipboardPaneKind,
	ClipboardSource,
	ClipboardWriteBack,
	Config,
	ConfigDiagnostic,
	ConfigLoadResult,
	ConfigPatch,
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
} from "./dto";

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
} from "./dto";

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

/**
 * Derives the backend command name from a camelCase wrapper name
 * (`listDirectory` → `list_directory`). Backend commands follow this
 * convention; `clipboardMoveGames` is the one exception and is called with
 * its literal name (`clipboard_move`), which the derivation leaves untouched.
 */
function commandName(name: string): string {
	return name.replace(/([a-z0-9])([A-Z])/g, "$1_$2").toLowerCase();
}

/** Typed invoke wrapper for a backend command; the command name is derived
 * from the wrapper name. Non-`silent` failures toast before rethrowing. */
function call<T>(
	name: string,
	args: Record<string, unknown>,
	opts?: RequestOptions,
): Promise<T> {
	return request<T>(commandName(name), args, opts);
}

export function listDirectory(path: string): Promise<FsEntry[]> {
	return call<FsEntry[]>("listDirectory", { path }, { silent: true });
}

export function getDefaultDirectory(): Promise<string> {
	return call<string>("getDefaultDirectory", {});
}

export function createDatabase(
	parentPath: string,
	name: string,
): Promise<FsEntry> {
	return call<FsEntry>(
		"createDatabase",
		{ parentPath, name },
		{ silent: true },
	);
}

export function createPgnDatabase(
	parentPath: string,
	name: string,
): Promise<FsEntry> {
	return call<FsEntry>(
		"createPgnDatabase",
		{ parentPath, name },
		{ silent: true },
	);
}

export function createFolder(
	parentPath: string,
	name: string,
): Promise<FsEntry> {
	return call<FsEntry>("createFolder", { parentPath, name }, { silent: true });
}

export function renameEntry(path: string, newName: string): Promise<FsEntry> {
	return call<FsEntry>("renameEntry", { path, newName }, { silent: true });
}

export function trashEntries(paths: string[]): Promise<EntryOperationReport> {
	return call<EntryOperationReport>(
		"trashEntries",
		{ paths },
		{ silent: true },
	);
}

export function deleteEntries(paths: string[]): Promise<EntryOperationReport> {
	return call<EntryOperationReport>(
		"deleteEntries",
		{ paths },
		{ silent: true },
	);
}

export function moveEntries(
	paths: string[],
	destinationDir: string,
): Promise<EntryMoveReport> {
	return call<EntryMoveReport>(
		"moveEntries",
		{ paths, destinationDir },
		{ silent: true },
	);
}

export function openDatabase(path: string): Promise<void> {
	return call<void>("openDatabase", { path }, { silent: true });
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
	return call<GamesPage>(
		"queryGames",
		{
			path,
			query: { filter, offset, limit, sortColumn, descending, includeTotal },
		},
		{ silent: true },
	);
}

export function listPlayers(path: string): Promise<EntityEntry[]> {
	return call<EntityEntry[]>("listPlayers", { path }, { silent: true });
}

export function listEvents(path: string): Promise<EntityEntry[]> {
	return call<EntityEntry[]>("listEvents", { path }, { silent: true });
}

/** Shared entity-cache state for a database path (properties dialog). */
export function dbCacheInfo(path: string): Promise<DbCacheInfo> {
	return call<DbCacheInfo>("dbCacheInfo", { path }, { silent: true });
}

/**
 * Drops the shared entity cache for `path` and broadcasts
 * `db-cache-cleared`, which makes every window forget its JS snapshot and
 * reload an open pane of that database from fresh queries.
 */
export function clearDbCache(path: string): Promise<void> {
	return call<void>("clearDbCache", { path }, { silent: true });
}

export function loadGame(
	dbPath: string,
	gameId: number,
): Promise<GameViewData> {
	return call<GameViewData>(
		"loadGame",
		{ path: dbPath, gameId },
		{ silent: true },
	);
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
	return call<void>(
		"saveGame",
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
	return call<GameViewData>("newGameView", {}, { silent: true });
}

export function copyGamePgn(
	dbPath: string,
	format: "chess_browser" | "pgn",
	newGame: boolean,
	req: CopyGameRequest,
): Promise<string> {
	return call<string>("copyGamePgn", { path: dbPath, format, newGame, req });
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
	return call<PasteOutcome>("applyPasteGame", { req });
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
	return call<number>(
		"createGame",
		{
			path: dbPath,
			req: { initialFen, initialComment, initialTags, annotations, tags },
		},
		{ silent: true },
	);
}

export function selectionStats(
	dbPath: string,
	selector: GameSelector,
): Promise<SelectionStats> {
	return call<SelectionStats>(
		"selectionStats",
		{ path: dbPath, selector },
		{ silent: true },
	);
}

export function cancelIndexRebuild(path: string): Promise<boolean> {
	return call<boolean>("cancelIndexRebuild", { path }, { silent: true });
}

export function pgnDeleteGames(
	dbPath: string,
	indices: number[],
): Promise<number> {
	return call<number>(
		"pgnDeleteGames",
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
	return call<GamesPage>(
		"pgnQueryGames",
		{
			path,
			query: { filter, offset, limit, sortColumn, descending, includeTotal },
		},
		{ silent: true },
	);
}

/** Sections of a PGN file that failed to parse (lazy status-banner data). */
export function pgnParseErrors(path: string): Promise<PgnParseError[]> {
	return call<PgnParseError[]>("pgnParseErrors", { path }, { silent: true });
}

/** Resolves an ids/all-matching selection into PGN file ordinals. */
export function pgnMatchingIds(
	path: string,
	selector: GameSelector,
): Promise<number[]> {
	return call<number[]>("pgnMatchingIds", { path, selector }, { silent: true });
}

export function pgnLoadGame(
	dbPath: string,
	gameId: number,
): Promise<GameViewData> {
	return call<GameViewData>(
		"pgnLoadGame",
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
	return call<void>(
		"pgnSaveGame",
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
	return call<number>(
		"pgnCreateGame",
		{
			path: dbPath,
			req: { initialFen, initialComment, initialTags, annotations, tags },
		},
		{ silent: true },
	);
}

export function validateMove(fen: string, uci: string): Promise<MoveResultDto> {
	return call<MoveResultDto>("validateMove", { fen, uci }, { silent: true });
}

/** Validates a FEN (shakmaty rejects illegal positions) and returns the
 * static description needed to seed a game tree root. */
export function positionInfo(fen: string): Promise<PositionInfoDto> {
	return call<PositionInfoDto>("positionInfo", { fen }, { silent: true });
}

export function setBoardState(
	label: string,
	title: string,
	fen: string,
): Promise<void> {
	return call<void>("setBoardState", { label, title, fen });
}

export function removeBoardState(label: string): Promise<void> {
	return call<void>("removeBoardState", { label });
}

export function listBoardStates(): Promise<BoardStateInfo[]> {
	return call<BoardStateInfo[]>("listBoardStates", {});
}

export function getConfig(): Promise<Config> {
	return call<Config>("getConfig", {});
}

export function getConfigStartup(): Promise<ConfigLoadResult> {
	return call<ConfigLoadResult>("getConfigStartup", {});
}

export function getConfigDirectory(): Promise<string> {
	return call<string>("getConfigDirectory", {});
}

export function resolveConfigAsset(path: string): Promise<string> {
	return call<string>("resolveConfigAsset", { path }, { silent: true });
}

export function getStyleCatalog(): Promise<StyleCatalog> {
	return call<StyleCatalog>("getStyleCatalog", {});
}

export function getConfigDiagnostics(): Promise<ConfigDiagnostic[]> {
	return call<ConfigDiagnostic[]>("getConfigDiagnostics", {});
}

export function saveConfig(patch: ConfigPatch): Promise<void> {
	return call<void>("saveConfig", { patch }, { silent: true });
}

export function resolveFavorites(paths: string[]): Promise<FavoriteEntry[]> {
	return call<FavoriteEntry[]>("resolveFavorites", { paths });
}

export function copyGamesPgn(
	path: string,
	format: string,
	selector: GameSelector,
): Promise<CopyGamesPgnResult> {
	return call<CopyGamesPgnResult>(
		"copyGamesPgn",
		{ path, format, selector },
		{ silent: true },
	);
}

export function pasteFromClipboard(
	path: string,
	format: string,
	osText: string,
): Promise<PasteResolveResult> {
	return call<PasteResolveResult>(
		"pasteFromClipboard",
		{ path, format, osText },
		{ silent: true },
	);
}

export function pasteGamesAppClipboard(
	path: string,
	format: string,
): Promise<IngestReport> {
	return call<IngestReport>(
		"pasteGamesAppClipboard",
		{ path, format },
		{ silent: true },
	);
}

export function pasteGamesBoth(
	path: string,
	format: string,
	osText: string,
): Promise<IngestReport> {
	return call<IngestReport>(
		"pasteGamesBoth",
		{ path, format, osText },
		{ silent: true },
	);
}

export function pasteGames(
	path: string,
	format: string,
	pgn: string,
): Promise<IngestReport> {
	return call<IngestReport>(
		"pasteGames",
		{ path, format, pgn },
		{ silent: true },
	);
}

export function getFileProperties(path: string): Promise<FileProperties> {
	return call<FileProperties>("getFileProperties", { path }, { silent: true });
}

/**
 * The O(database size) checks (exact compression stats, structural
 * integrity, source-file stats) that `getFileProperties` skips so the dialog
 * opens instantly.
 */
export function getDbDeepProperties(path: string): Promise<DeepChecks> {
	return call<DeepChecks>("getDbDeepProperties", { path }, { silent: true });
}

/**
 * The zstd level imports into this database use by default; `null` when the
 * database has no stored default (the built-in default of 3 applies).
 */
export function getCompressionLevel(path: string): Promise<number | null> {
	return call<number | null>(
		"getCompressionLevel",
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
	return call<number | null>(
		"setCompressionLevel",
		{ dbPath: path, level },
		{ silent: true },
	);
}

// --- Book tab (opening explorer) ---

/** How usable a cbdb's position index is for book queries right now. */
export function bookIndexStatus(path: string): Promise<BookIndexStatus> {
	return call<BookIndexStatus>("bookIndexStatus", { path }, { silent: true });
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
	return call<BookPositionStats>(
		"bookMoves",
		{ path, fen, limit: limit ?? null },
		{ silent: true },
	);
}

export function engineHandshake(path: string): Promise<EngineHandshake> {
	return call<EngineHandshake>("engineHandshake", { path }, { silent: true });
}

export function autodetectStockfish(): Promise<EngineConfig | null> {
	return call<EngineConfig | null>("autodetectStockfish", {}, { silent: true });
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
	return call<void>(
		"engineStart",
		{ label, config, fen, maxDepth, stopAtMaxDepth, onInfo: channel },
		{ silent: true },
	);
}

export function engineSetPosition(label: string, fen: string): Promise<void> {
	return call<void>("engineSetPosition", { label, fen }, { silent: true });
}

export function engineContinue(label: string): Promise<void> {
	return call<void>("engineContinue", { label }, { silent: true });
}

export function enginePause(label: string): Promise<void> {
	return call<void>("enginePause", { label }, { silent: true });
}

export function engineStop(label: string): Promise<void> {
	return call<void>("engineStop", { label }, { silent: true });
}

export function clipboardSystemList(): Promise<ClipboardSource> {
	return call<ClipboardSource>("clipboardSystemList", {}, { silent: true });
}

export function getAppClipboardPath(): Promise<string> {
	return call<string>("getAppClipboardPath", {}, { silent: true });
}

export function clipboardLoadGame(
	pane: ClipboardPaneKind,
	gameId: number,
): Promise<GameViewData> {
	return call<GameViewData>(
		"clipboardLoadGame",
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
	return call<ClipboardWriteBack>("clipboardSaveGame", {
		pane,
		gameId,
		req: { gameId, initialFen, initialComment, initialTags, annotations, tags },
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
	return call<number>(
		"clipboardCreateGame",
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
	return call<number>("clipboardDeleteGames", { pane, ids }, { silent: true });
}

export function clipboardMoveGames(
	sourcePane: ClipboardPaneKind,
	ids: number[],
): Promise<ClipboardMove> {
	return call<ClipboardMove>(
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
	return call<string>(
		"clipboardCopyGame",
		{ pane, gameId, req },
		{ silent: true },
	);
}

export function appendGamesToAppClipboard(
	path: string,
	format: "chess_browser" | "pgn" | "chessbase",
	selector: GameSelector,
): Promise<number> {
	return call<number>(
		"appendGamesToAppClipboard",
		{ path, format, selector },
		{ silent: true },
	);
}

export function inspectGameTransfer(
	sources: TransferSourceCommand[],
): Promise<TransferInspection[]> {
	return call<TransferInspection[]>(
		"inspectGameTransfer",
		{ sources },
		{ silent: true },
	);
}

export function clearAppClipboard(): Promise<void> {
	return call<void>("clearAppClipboard", {}, { silent: true });
}

// ---------------------------------------------------------------------------
// Background tasks
// ---------------------------------------------------------------------------

/** Creates an import task for PGN files; it starts in awaiting-confirmation. */
export function createImportTask(
	dbPath: string,
	pgnPaths: string[],
): Promise<Task> {
	return call<Task>("createImportTask", { dbPath, pgnPaths }, { silent: true });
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
	return call<Task>(
		"createGameTransferTask",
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

/** Creates and immediately starts (or queues) a maintenance/bulk-edit task. */
export function createMaintenanceTask(
	kind: MaintenanceTaskKind,
	path: string,
	selector?: GameSelector,
): Promise<Task> {
	return call<Task>(
		"createMaintenanceTask",
		{ kind, path, selector: selector ?? null },
		{ silent: true },
	);
}

export function listTasks(): Promise<Task[]> {
	return call<Task[]>("listTasks", {}, { silent: true });
}

export function startTask(id: number): Promise<Task> {
	return call<Task>("startTask", { id }, { silent: true });
}

export function cancelTask(id: number): Promise<Task> {
	return call<Task>("cancelTask", { id }, { silent: true });
}

export function removeTask(id: number): Promise<Task> {
	return call<Task>("removeTask", { id }, { silent: true });
}

export function clearFinishedTasks(): Promise<number> {
	return call<number>("clearFinishedTasks", {}, { silent: true });
}

/** Confirms quitting despite active background tasks. */
export function requestExit(): Promise<void> {
	return call<void>("requestExit", {}, { silent: true });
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
	return call<GamesPage>(
		"cbhQueryGames",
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
	return call<GameViewData>("cbhLoadGame", { path, gameId }, { silent: true });
}

export function cbhListPlayers(path: string): Promise<EntityEntry[]> {
	return call<EntityEntry[]>("cbhListPlayers", { path }, { silent: true });
}

export function cbhListEvents(path: string): Promise<EntityEntry[]> {
	return call<EntityEntry[]>("cbhListEvents", { path }, { silent: true });
}
