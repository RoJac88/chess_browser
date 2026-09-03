import type { UnlistenFn } from "@tauri-apps/api/event";
import type { CloseRequestedEvent } from "@tauri-apps/api/window";
import type { GameFilter } from "./types";
import { hashString, loadGameWindowSize } from "./utils";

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
		});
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
	const label = `db-${labelSuffix}`;
	const title = path.split(/[\\/]/).pop() ?? path;
	import("@tauri-apps/api/webviewWindow").then(async ({ WebviewWindow }) => {
		try {
			const existing = await WebviewWindow.getByLabel(label);
			if (existing) {
				await existing.setFocus();
				return;
			}
		} catch {
			// best-effort dedup
		}
		const win = new WebviewWindow(label, {
			url,
			title,
			width: 900,
			height: 600,
			center: true,
		});
		win.once("tauri://error", (event) => {
			console.error("[openDatabaseWindow] failed", event);
		});
	});
}

export async function setCurrentWindowTitle(title: string): Promise<void> {
	document.title = title;
	try {
		const { getCurrentWebviewWindow } = await import(
			"@tauri-apps/api/webviewWindow"
		);
		await getCurrentWebviewWindow().setTitle(title);
	} catch {
		// best-effort
	}
}

export async function getCurrentWindowLabel(): Promise<string | null> {
	try {
		const { getCurrentWebviewWindow } = await import(
			"@tauri-apps/api/webviewWindow"
		);
		return getCurrentWebviewWindow().label;
	} catch {
		return null;
	}
}

export async function listenCurrentWindowCloseRequested(
	handler: (event: CloseRequestedEvent) => void | Promise<void>,
): Promise<UnlistenFn> {
	const { getCurrentWebviewWindow } = await import(
		"@tauri-apps/api/webviewWindow"
	);
	return getCurrentWebviewWindow().onCloseRequested(handler);
}

export function closeCurrentWindow(): void {
	void requestCurrentWindowClose().catch(() => {});
}

export async function requestCurrentWindowClose(): Promise<void> {
	const { getCurrentWebviewWindow } = await import(
		"@tauri-apps/api/webviewWindow"
	);
	await getCurrentWebviewWindow().close();
}

export async function destroyCurrentWindow(): Promise<void> {
	const { getCurrentWebviewWindow } = await import(
		"@tauri-apps/api/webviewWindow"
	);
	await getCurrentWebviewWindow().destroy();
}
