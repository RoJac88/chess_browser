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
	ClipboardWriteBack,
	CompactionResult,
	Config,
	ConfigDiagnostic,
	ConfigLoadResult,
	CopyGameRequest,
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
	MigrationResult,
	MoveResultDto,
	PasteMode,
	PasteOutcome,
	PgnListResult,
	StyleCatalog,
	VerifyReport,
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
	initialComment: string | null,
	initialTags: GameViewData["initial_tags"],
	annotations: AnnotatedMoveDto[],
	tags: GameTagsView,
): Promise<void> {
	return request<void>(
		"save_game",
		{
			path: dbPath,
			req: { gameId, initialComment, initialTags, annotations, tags },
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

/** Rebuilds every stale board-search index; resolves with the rebuilt names. */
export function reindexDatabase(path: string): Promise<string[]> {
	return request<string[]>("reindex_database", { path }, { silent: true });
}

export function migrateDatabase(path: string): Promise<MigrationResult> {
	return request<MigrationResult>("migrate_database", { path });
}

export function verifyDatabase(
	path: string,
	deep: boolean,
): Promise<VerifyReport> {
	return request<VerifyReport>("verify_database", { path, deep });
}

export function compactDatabase(path: string): Promise<CompactionResult> {
	return request<CompactionResult>("compact_database", { path });
}

export function vacuumDatabase(path: string): Promise<number> {
	return request<number>("vacuum_database", { path });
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

export function purgeDeletedGames(dbPath: string): Promise<number> {
	return request<number>(
		"purge_deleted_games",
		{ path: dbPath },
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

export function pgnListGames(path: string): Promise<PgnListResult> {
	return request<PgnListResult>("pgn_list_games", { path }, { silent: true });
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
	initialComment: string | null,
	initialTags: GameViewData["initial_tags"],
	annotations: AnnotatedMoveDto[],
	tags: GameTagsView,
): Promise<void> {
	return request<void>(
		"pgn_save_game",
		{
			path: dbPath,
			req: { gameId, initialComment, initialTags, annotations, tags },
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
	destination: "system" | "scratch";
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

export function pasteGamesScratch(
	path: string,
	format: string,
): Promise<IngestReport> {
	return request<IngestReport>(
		"paste_games_scratch",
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

export interface ImportProgressDto {
	phase: "opening" | "parsing" | "persisting" | "completed";
	fileIndex: number;
	totalFiles: number;
	file: string;
	completed: number;
	total?: number | null;
	completedWork: number;
	totalWork: number;
	gamesAdded: number;
	gamesRestored: number;
	gamesSkipped: number;
	errorCount: number;
	errors: [number, string][];
	error?: string | null;
}

export function importPgnsWithProgress(
	dbPath: string,
	pgnPaths: string[],
	onProgress: (p: ImportProgressDto) => void,
): Promise<IngestReport[]> {
	const channel = new Channel<ImportProgressDto>();
	channel.onmessage = (p) => onProgress(p);
	return request<IngestReport[]>(
		"import_pgns_with_progress",
		{ dbPath, pgnPaths, onProgress: channel },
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

export function engineHandshake(path: string): Promise<EngineHandshake> {
	return request<EngineHandshake>(
		"engine_handshake",
		{ path },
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
	initialComment: string | null,
	initialTags: GameViewData["initial_tags"],
	annotations: AnnotatedMoveDto[],
	tags: GameTagsView,
): Promise<ClipboardWriteBack> {
	return request<ClipboardWriteBack>(
		"clipboard_save_game",
		{
			pane,
			gameId,
			req: { gameId, initialComment, initialTags, annotations, tags },
		},
		{ silent: true },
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

export function appendGamesToScratchpad(
	path: string,
	format: "chess_browser" | "pgn",
	selector: GameSelector,
): Promise<number> {
	return request<number>(
		"append_games_to_scratchpad",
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
	sourceKind: "chess_browser" | "pgn" | "clipboard";
	sourcePath: string;
	sourcePane: "system" | "scratch" | null;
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

export function importGameTransfer(
	sources: TransferSourceCommand[],
	destinationKind: string,
	destinationPath: string,
	destinationPane: string | null,
	onProgress: (p: ImportProgressDto) => void,
): Promise<GameTransferReport[]> {
	const channel = new Channel<ImportProgressDto>();
	channel.onmessage = (p) => onProgress(p);
	return request<GameTransferReport[]>(
		"import_game_transfer",
		{
			sources,
			destinationKind,
			destinationPath,
			destinationPane,
			onProgress: channel,
		},
		{ silent: true },
	);
}

export function cancelImport(): Promise<void> {
	return request<void>("cancel_import", {}, { silent: true });
}

export function clearScratchpad(): Promise<void> {
	return request<void>("clear_scratchpad", {}, { silent: true });
}
