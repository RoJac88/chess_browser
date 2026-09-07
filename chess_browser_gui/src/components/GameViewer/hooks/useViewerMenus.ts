import { createSignal } from "solid-js";
import type { MoveEntry } from "../../../commands";

export interface ViewerContextMenuState {
	x: number;
	y: number;
	entry: MoveEntry;
	drawingsOnly: boolean;
}

/** Context-menu position state for the move list, the clocks pane and the
 * initial comment block. Pure state + open/close helpers. */
export function useViewerMenus() {
	const [contextMenu, setContextMenu] =
		createSignal<ViewerContextMenuState | null>(null);
	const [clockMenu, setClockMenu] = createSignal<{
		x: number;
		y: number;
	} | null>(null);
	const [initialCommentMenu, setInitialCommentMenu] = createSignal<{
		x: number;
		y: number;
	} | null>(null);

	function handleContextMenu(e: MouseEvent, entry: MoveEntry) {
		e.preventDefault();
		setContextMenu({ x: e.clientX, y: e.clientY, entry, drawingsOnly: false });
	}

	function handleDrawingContextMenu(e: MouseEvent, entry: MoveEntry) {
		e.preventDefault();
		setContextMenu({ x: e.clientX, y: e.clientY, entry, drawingsOnly: true });
	}

	function closeContextMenu() {
		setContextMenu(null);
	}

	function closeClockMenu() {
		setClockMenu(null);
	}

	function openClockMenu(event: MouseEvent) {
		event.preventDefault();
		setClockMenu({ x: event.clientX, y: event.clientY });
	}

	function openInitialCommentMenu(e: MouseEvent) {
		e.preventDefault();
		setInitialCommentMenu({ x: e.clientX, y: e.clientY });
	}

	function closeInitialCommentMenu() {
		setInitialCommentMenu(null);
	}

	return {
		contextMenu,
		clockMenu,
		initialCommentMenu,
		handleContextMenu,
		handleDrawingContextMenu,
		closeContextMenu,
		closeClockMenu,
		openClockMenu,
		openInitialCommentMenu,
		closeInitialCommentMenu,
	};
}

export type ViewerMenus = ReturnType<typeof useViewerMenus>;
