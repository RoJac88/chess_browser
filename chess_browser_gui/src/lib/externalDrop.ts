import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { TransferSourceCommand } from "../commands";
import { entryInfo } from "../commands";
import { hasFileMove, hasGameTransfer } from "../gameTransfer";
import { showError, showInfo } from "../notify";
import { runGameTransferTask } from "./gameTransferTasks";
import { basename } from "./path";

/**
 * External (OS file manager → app) drag-and-drop. With Tauri's native
 * drag-drop hook disabled (required for the app's internal HTML5 DnD) the
 * webviews never expose dropped file paths themselves: WebView2 (Windows)
 * resolves them via the native message bridge below, WebKitGTK (Linux)
 * delivers `text/uri-list` with `file://` URIs, and WKWebView (macOS)
 * provides no paths at all — macOS external drops stay unsupported until a
 * byte-staging path lands.
 */

/** Shared with `EXT_DROP_TOKEN` in `src-tauri/src/ext_drop.rs`. */
const EXT_DROP_TOKEN = "__CB_EXT_DROP__";

/** Shared with `EXT_DROP_EVENT` in `src-tauri/src/ext_drop.rs`. */
const EXT_DROP_EVENT = "cb-external-drop";

const EXT_DROP_TIMEOUT_MS = 3000;

interface WebView2HostObject {
	postMessageWithAdditionalObjects(message: string, objects: unknown): void;
}

declare global {
	interface Window {
		chrome?: { webview?: WebView2HostObject };
	}
}

interface PendingExternalDrop {
	resolve: (paths: string[]) => void;
	reject: (error: Error) => void;
}

let unlistenBridge: Promise<UnlistenFn> | null = null;
let pendingDrop: PendingExternalDrop | null = null;

function ensureBridgeListener(): Promise<UnlistenFn> {
	if (!unlistenBridge) {
		unlistenBridge = listen<string[]>(EXT_DROP_EVENT, (event) => {
			const pending = pendingDrop;
			pendingDrop = null;
			pending?.resolve(event.payload);
		});
	}
	return unlistenBridge;
}

/** Waits for the native handler to answer the posted drop (Windows). */
function awaitExternalDropPaths(): Promise<string[]> {
	void ensureBridgeListener();
	if (pendingDrop) {
		pendingDrop.reject(new Error("Superseded by a newer drop"));
	}
	return new Promise<string[]>((resolve, reject) => {
		pendingDrop = { resolve, reject };
		window.setTimeout(() => {
			if (pendingDrop?.resolve === resolve) {
				pendingDrop = null;
				reject(new Error("Timed out resolving dropped file paths"));
			}
		}, EXT_DROP_TIMEOUT_MS);
	});
}

/**
 * Windows-only bridge: WebView2 does not expose dropped file paths to web
 * content, so the dropped `File` objects are posted to the native handler
 * (`ext_drop.rs`), which resolves their paths and answers with the
 * `cb-external-drop` event. Registers the event listener up front so the
 * reply can never race the registration. No-op on other platforms.
 */
export function initExternalDropBridge(): void {
	const host = window.chrome?.webview;
	if (!host?.postMessageWithAdditionalObjects) return;
	void ensureBridgeListener();
	document.addEventListener("drop", (e) => {
		const files = e.dataTransfer?.files;
		if (!files || files.length === 0) return;
		e.preventDefault();
		host.postMessageWithAdditionalObjects(EXT_DROP_TOKEN, files);
	});
}

/** True when the drag carries OS files instead of an internal app payload. */
export function isExternalFileDrop(e: DragEvent): boolean {
	if (hasGameTransfer(e) || hasFileMove(e)) return false;
	return (e.dataTransfer?.files.length ?? 0) > 0;
}

export interface ExternalDropSnapshot {
	files: File[];
	uriList: string[];
}

/**
 * Captures everything the drop event exposes. Must be called synchronously
 * inside the drop handler — the dataTransfer is only readable during
 * dispatch.
 */
export function snapshotExternalDrop(e: DragEvent): ExternalDropSnapshot {
	const dt = e.dataTransfer;
	let raw = "";
	try {
		raw = dt?.getData("text/uri-list") ?? "";
	} catch {
		raw = "";
	}
	const uriList: string[] = [];
	for (const line of raw.split(/\r?\n/)) {
		const trimmed = line.trim();
		if (trimmed && !trimmed.startsWith("#")) uriList.push(trimmed);
	}
	return { files: dt ? Array.from(dt.files) : [], uriList };
}

type PlatformKind = "windows" | "macos" | "linux" | "unknown";

function webviewPlatform(): PlatformKind {
	const ua = navigator.userAgent;
	if (/Windows NT/.test(ua)) return "windows";
	if (/Macintosh|Mac OS X/.test(ua)) return "macos";
	if (/(Linux|X11)/.test(ua) && !/Android/.test(ua)) return "linux";
	return "unknown";
}

function pathFromFileUri(uri: string): string | null {
	let url: URL;
	try {
		url = new URL(uri);
	} catch {
		return null;
	}
	if (url.protocol !== "file:") return null;
	let path: string;
	try {
		path = decodeURIComponent(url.pathname);
	} catch {
		return null;
	}
	// file:///C:/… → C:/… (Windows hosts; a no-op on POSIX paths).
	if (/^\/[A-Za-z]:\//.test(path)) path = path.slice(1);
	return path.length > 0 ? path : null;
}

export type ExternalPaths =
	| { supported: true; paths: string[] }
	| { supported: false; reason: "platform" | "no-paths" };

/** Resolves OS file paths for a captured drop snapshot. */
export async function resolveExternalPaths(
	snapshot: ExternalDropSnapshot,
): Promise<ExternalPaths> {
	const platform = webviewPlatform();
	if (platform === "windows") {
		try {
			const paths = await awaitExternalDropPaths();
			return paths.length > 0
				? { supported: true, paths }
				: { supported: false, reason: "no-paths" };
		} catch {
			return { supported: false, reason: "no-paths" };
		}
	}
	if (platform !== "linux") return { supported: false, reason: "platform" };
	const paths: string[] = [];
	const seen = new Set<string>();
	for (const uri of snapshot.uriList) {
		const path = pathFromFileUri(uri);
		if (path && !seen.has(path)) {
			seen.add(path);
			paths.push(path);
		}
	}
	if (paths.length === 0) {
		return snapshot.files.length > 0
			? { supported: false, reason: "no-paths" }
			: { supported: false, reason: "platform" };
	}
	return { supported: true, paths };
}

export function unsupportedDropMessage(
	reason: "platform" | "no-paths",
): string {
	return reason === "platform"
		? "Dropping files from the OS file manager is not supported on this platform yet."
		: "The dropped files could not be resolved to file paths.";
}

/**
 * Resolves a snapshot to OS paths, showing the standard "not supported"
 * toast when the platform cannot provide them. Returns null when the
 * caller must bail out.
 */
export async function resolveDropPathsOrNotify(
	snapshot: ExternalDropSnapshot,
): Promise<string[] | null> {
	const resolved = await resolveExternalPaths(snapshot);
	if (!resolved.supported) {
		showError("Drop not supported", unsupportedDropMessage(resolved.reason));
		return null;
	}
	return resolved.paths;
}

export interface ExternalSources {
	sources: TransferSourceCommand[];
	/** Names that cannot be imported (junk files, folders, unreadable paths). */
	unimportable: string[];
}

/** Classifies dropped paths into the same sources an internal drag produces. */
export async function sourcesFromPaths(
	paths: string[],
): Promise<ExternalSources> {
	const sources: TransferSourceCommand[] = [];
	const unimportable: string[] = [];
	const infos = await Promise.allSettled(paths.map((path) => entryInfo(path)));
	for (let index = 0; index < paths.length; index += 1) {
		const info = infos[index];
		if (info.status !== "fulfilled") {
			unimportable.push(basename(paths[index]));
			continue;
		}
		const entry = info.value;
		const kind =
			entry.entry_type === "database"
				? "chess_browser"
				: entry.entry_type === "chessbase"
					? "chessbase"
					: entry.entry_type === "pgn_file" &&
							entry.name.toLowerCase().endsWith(".pgn")
						? "pgn"
						: null;
		if (!kind) {
			unimportable.push(entry.name);
			continue;
		}
		sources.push({
			sourceKind: kind,
			sourcePath: entry.path,
			sourcePane: null,
			sourceIds: [],
			allGames: true,
			sourceName: entry.name,
		});
	}
	return { sources, unimportable };
}

export interface ExternalDropDestination {
	kind: "chess_browser" | "pgn" | "clipboard";
	path: string;
	pane: "system" | "app" | null;
	name: string;
}

export interface ExternalDropTaskOptions {
	destination: ExternalDropDestination;
	/** Source path to ignore (a drop onto the entry itself). */
	selfPath?: string | null;
	/** Shared busy-guard, mirroring the internal drag flow. */
	begin?: () => boolean;
	end?: () => void;
}

/**
 * Runs an external file drop through the same inspect → transfer-task
 * pipeline an internal explorer drag uses, including its messaging.
 */
export async function runExternalDropTask(
	snapshot: ExternalDropSnapshot,
	options: ExternalDropTaskOptions,
): Promise<void> {
	const paths = await resolveDropPathsOrNotify(snapshot);
	if (!paths || paths.length === 0) return;
	const { sources, unimportable } = await sourcesFromPaths(paths);
	const usable = sources.filter(
		(source) => source.sourcePath !== options.selfPath,
	);
	const skipped = unimportable.length + (sources.length - usable.length);
	if (usable.length === 0) {
		if (skipped > 0) {
			showInfo(
				"Nothing to import",
				"The dropped items are not chess files that can be imported.",
			);
		}
		return;
	}
	await runGameTransferTask({
		sources: usable,
		destinationKind: options.destination.kind,
		destinationPath: options.destination.path,
		destinationPane: options.destination.pane,
		destinationName: options.destination.name,
		begin: options.begin,
		end: options.end,
	});
	if (skipped > 0) {
		showInfo(
			"Some items skipped",
			`${skipped} dropped ${skipped === 1 ? "item is" : "items are"} not importable chess files.`,
		);
	}
}
