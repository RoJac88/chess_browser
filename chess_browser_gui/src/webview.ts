import type { UnlistenFn } from "@tauri-apps/api/event";
import type { CloseRequestedEvent } from "@tauri-apps/api/window";
import type { ClipboardPaneKind, DbKind, GameFilter } from "./commands";
import { basename, hashString } from "./lib/path";
import { showError } from "./notify";
import { loadGameWindowSize } from "./utils";

export function openGameWindow(
	label: string,
	url: string,
	title: string,
): void {
	const size = loadGameWindowSize();
	import("@tauri-apps/api/webviewWindow").then(({ WebviewWindow }) => {
		new WebviewWindow(label, {
			url,
			title,
			width: size?.width ?? 1000,
			height: size?.height ?? 700,
			center: true,
			dragDropEnabled: false,
		});
	});
}

interface OpenOrFocusOptions {
	label: string;
	url: string;
	title: string;
	width?: number;
	height?: number;
	/** Extra console/`tauri://error` context for diagnostics. */
	context: string;
	onError?: (message: string) => void;
}

/**
 * Single implementation of the focus-or-open window dance used by the
 * database window, the clipboard window and the explorer's "open in window".
 */
export function openOrFocusWindow(options: OpenOrFocusOptions): void {
	getWebviewApi()
		.then(async ({ WebviewWindow }) => {
			try {
				const existing = await WebviewWindow.getByLabel(options.label);
				if (existing) {
					await existing.setFocus();
					return;
				}
			} catch {
				// best-effort dedup
			}
			const win = new WebviewWindow(options.label, {
				url: options.url,
				title: options.title,
				width: options.width ?? 900,
				height: options.height ?? 600,
				center: true,
				dragDropEnabled: false,
			});
			win.once("tauri://error", (event) => {
				console.error(`[${options.context}] failed`, event);
				options.onError?.("The window could not be opened.");
			});
		})
		.catch((e) => {
			console.error(`[${options.context}] failed`, e);
			options.onError?.(String(e));
		});
}

export function openDatabaseWindow(
	path: string,
	filter?: GameFilter | null,
): void {
	const filterPart =
		filter?.boardFen && filter.boardMode === "exact"
			? `&boardMode=exact&boardFen=${encodeURIComponent(filter.boardFen)}`
			: "";
	const url = `/index.html?db=${encodeURIComponent(path)}${filterPart}`;
	const labelSuffix = filterPart
		? hashString(path + filterPart)
		: hashString(path);
	openOrFocusWindow({
		label: `db-${labelSuffix}`,
		url,
		title: basename(path),
		context: "openDatabaseWindow",
	});
}

/** Where a new game window should be created. */
export type NewGameTarget =
	| { kind: "database"; path: string; format: Exclude<DbKind, "chessbase"> }
	| { kind: "clipboard"; pane: ClipboardPaneKind };

/**
 * Opens a fresh game window. Unlike database windows these are never
 * deduplicated — each invocation gets a timestamped label so several new
 * games can be edited in parallel.
 */
export function openNewGameWindow(target: NewGameTarget): void {
	const timestamp = Date.now();
	if (target.kind === "clipboard") {
		openGameWindow(
			`game-new-clipboard-${target.pane}-${timestamp}`,
			`/index.html?format=clipboard&pane=${target.pane}&new=1`,
			"New game",
		);
		return;
	}
	const format = target.format === "pgn" ? "&format=pgn" : "";
	openGameWindow(
		`game-new-${hashString(target.path)}-${timestamp}`,
		`/index.html?db=${encodeURIComponent(target.path)}&new=1${format}`,
		"New game",
	);
}

/** The URL part naming a database's format, empty for the app's own. */
function formatParam(format: DbKind): string {
	return format === "chess_browser" ? "" : `&format=${format}`;
}

/** Opens the crosstable of the tournament a game belongs to. */
export function openCrosstableWindow(target: {
	path: string;
	format: DbKind;
	gameId: number;
}): void {
	const db = encodeURIComponent(target.path);
	openOrFocusWindow({
		label: `crosstable-${hashString(target.path)}-${target.gameId}`,
		url: `/index.html?db=${db}&crosstable=${target.gameId}${formatParam(target.format)}`,
		title: "Crosstable",
		width: 1000,
		height: 700,
		context: "openCrosstableWindow",
		onError: (message) => showError("Could not open the crosstable", message),
	});
}

/** Which stored game to open in its own window. */
export type StoredGameTarget =
	| {
			kind: "database";
			path: string;
			format: DbKind;
			gameId: number;
			/** localStorage key of the games playlist for the Games tab. */
			playlistKey?: string;
	  }
	| { kind: "clipboard"; pane: ClipboardPaneKind; gameId: number };

/** Opens a stored game window; the label is stable per game so callers can
 * re-activate the same game window repeatedly. */
export function openStoredGameWindow(target: StoredGameTarget): void {
	const title = `Game #${target.gameId}`;
	if (target.kind === "clipboard") {
		openGameWindow(
			`game-clipboard-${target.pane}-${target.gameId}`,
			`/index.html?format=clipboard&pane=${target.pane}&game=${target.gameId}`,
			title,
		);
		return;
	}
	const playlist =
		target.kind === "database" && target.playlistKey
			? `&playlist=${encodeURIComponent(target.playlistKey)}`
			: "";
	openGameWindow(
		target.format === "pgn"
			? `game-pgn-${hashString(target.path)}-${target.gameId}`
			: `game-${target.gameId}`,
		`/index.html?db=${encodeURIComponent(target.path)}&game=${target.gameId}${formatParam(target.format)}${playlist}`,
		title,
	);
}

let webviewApi: Promise<typeof import("@tauri-apps/api/webviewWindow")> | null =
	null;
function getWebviewApi() {
	if (!webviewApi) webviewApi = import("@tauri-apps/api/webviewWindow");
	return webviewApi;
}

export async function setCurrentWindowTitle(title: string): Promise<void> {
	document.title = title;
	try {
		const { getCurrentWebviewWindow } = await getWebviewApi();
		await getCurrentWebviewWindow().setTitle(title);
	} catch {
		// best-effort
	}
}

export async function getCurrentWindowLabel(): Promise<string | null> {
	try {
		const { getCurrentWebviewWindow } = await getWebviewApi();
		return getCurrentWebviewWindow().label;
	} catch {
		return null;
	}
}

export async function listenCurrentWindowCloseRequested(
	handler: (event: CloseRequestedEvent) => void | Promise<void>,
): Promise<UnlistenFn> {
	const { getCurrentWebviewWindow } = await getWebviewApi();
	return getCurrentWebviewWindow().onCloseRequested(handler);
}

export function closeCurrentWindow(): void {
	void requestCurrentWindowClose().catch(() => {});
}

export async function requestCurrentWindowClose(): Promise<void> {
	const { getCurrentWebviewWindow } = await getWebviewApi();
	await getCurrentWebviewWindow().close();
}

export async function destroyCurrentWindow(): Promise<void> {
	const { getCurrentWebviewWindow } = await getWebviewApi();
	await getCurrentWebviewWindow().destroy();
}
