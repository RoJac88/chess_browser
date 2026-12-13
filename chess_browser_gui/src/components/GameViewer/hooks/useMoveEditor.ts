import { createSignal } from "solid-js";
import { useAction } from "../../../actions";
import type { CommentTag, MoveEntry } from "../../../commands";
import { formatSan } from "../../../lib/sanFormat";
import type { GameStoreValue } from "../../../stores/gameStore";
import type { GameViewerConfigStoreValue } from "../../../stores/gameViewerConfigStore";
import type { EditMovePane } from "../EditMoveDialog";
import type { ViewerMenus } from "./useViewerMenus";

export interface MoveEditTarget {
	path: number[];
	comment: string;
	tags: CommentTag[];
	clockTag: "clk" | "clkc";
	nags: number[];
	moveLabel: string;
	activePane: EditMovePane;
}

/** Move-level editing: the move dialog target, initial-comment dialog,
 * clear-annotations flow, and the context-menu edit actions. */
export function useMoveEditor(
	gameStore: GameStoreValue,
	configStore: GameViewerConfigStoreValue,
	menus: ViewerMenus,
) {
	const [editTarget, setEditTarget] = createSignal<MoveEditTarget | null>(null);
	const [showInitialCommentDialog, setShowInitialCommentDialog] =
		createSignal(false);
	const [showClearDialog, setShowClearDialog] = createSignal(false);

	function formatMoveLabel(entry: MoveEntry): string {
		return `${entry.move_number}${entry.is_white ? "." : "..."}${formatSan(entry.san, configStore.notationStyle())}`;
	}

	function openMoveEditor(entry: MoveEntry, activePane: EditMovePane) {
		const data = gameStore.gameData();
		if (!data || gameStore.locked()) return;
		const node = gameStore.getNodeAt(data.tree, entry.path);
		if (!node) return;
		setEditTarget({
			path: entry.path,
			comment: node.comment ?? "",
			tags: node.tags,
			// Backend clock tags are always "clk" or "clkc"; the generated
			// type is plain string, so narrow back to the target contract.
			clockTag: data.clock_tag as "clk" | "clkc",
			nags: node.nags,
			moveLabel: formatMoveLabel(entry),
			activePane,
		});
		menus.closeContextMenu();
	}

	function saveEdit(result: {
		comment: string | null;
		tags: CommentTag[];
		nags: number[];
	}) {
		const target = editTarget();
		if (!target) return;
		gameStore.saveEdit(target.path, result);
		setEditTarget(null);
	}

	function cancelEdit() {
		setEditTarget(null);
	}

	function isFirstWhiteMove(entry: MoveEntry): boolean {
		return entry.ply === 1 && entry.is_white && !entry.is_variation;
	}

	function openInitialCommentEditor() {
		menus.closeInitialCommentMenu();
		if (gameStore.locked()) return;
		setShowInitialCommentDialog(true);
	}

	function saveInitialComment(result: {
		comment: string | null;
		tags: CommentTag[];
	}) {
		gameStore.editInitialComment(result.comment, result.tags);
		setShowInitialCommentDialog(false);
	}

	function cancelInitialCommentEditor() {
		setShowInitialCommentDialog(false);
	}

	function handleClearAnnotations(selections: {
		nags: boolean;
		variations: boolean;
		comments: {
			prose: boolean;
			clocks: boolean;
			drawings: boolean;
			eval: boolean;
			unknownTags: boolean;
			initialComments: boolean;
		};
	}) {
		gameStore.handleClearAnnotations(selections);
		setShowClearDialog(false);
	}

	/** Context-menu entry or the action context's MoveEntry. */
	function menuEntry(ctx: unknown): MoveEntry | undefined {
		return (ctx as MoveEntry | undefined) ?? menus.contextMenu()?.entry;
	}

	/** Entry whose path still resolves in the live tree. The menu snapshot
	 * can lag the tree (e.g. an engine eval write or another edit landed
	 * while it was open); acting on a stale path must be a no-op. */
	function liveEntry(ctx: unknown): MoveEntry | undefined {
		const entry = menuEntry(ctx);
		if (!entry) return undefined;
		const data = gameStore.gameData();
		if (!data || !gameStore.getNodeAt(data.tree, entry.path)) return undefined;
		return entry;
	}

	useAction({
		id: "game.edit-comment",
		run: (ctx) => {
			const entry = menuEntry(ctx);
			if (entry) openMoveEditor(entry, "comment");
		},
	});
	useAction({
		id: "game.edit-initial-comment",
		run: () => openInitialCommentEditor(),
	});
	useAction({
		id: "game.edit-annotations",
		run: (ctx) => {
			const entry = menuEntry(ctx);
			if (entry) openMoveEditor(entry, "annotations");
		},
	});
	useAction({
		id: "game.remove-comment",
		run: (ctx) => {
			const entry = menuEntry(ctx);
			if (!entry || entry.comment == null) return;
			gameStore.removeComment(entry.path);
			menus.closeContextMenu();
		},
	});
	useAction({
		id: "game.remove-drawings",
		run: (ctx) => {
			const entry = menuEntry(ctx);
			if (!entry) return;
			gameStore.removeDrawings(entry.path);
			menus.closeContextMenu();
		},
	});
	useAction({
		id: "game.delete-variation",
		run: (ctx) => {
			const entry = liveEntry(ctx);
			if (!entry) {
				menus.closeContextMenu();
				return;
			}
			gameStore.deleteVariation(entry.path);
			menus.closeContextMenu();
		},
	});
	useAction({
		id: "game.promote-variation",
		run: (ctx) => {
			const entry = liveEntry(ctx);
			if (!entry) {
				menus.closeContextMenu();
				return;
			}
			gameStore.promoteVariation(entry.path);
			menus.closeContextMenu();
		},
	});
	useAction({
		id: "game.delete-from-here",
		run: (ctx) => {
			const entry = liveEntry(ctx);
			if (!entry) {
				menus.closeContextMenu();
				return;
			}
			gameStore.deleteFromHere(entry.path);
			menus.closeContextMenu();
		},
	});
	useAction({
		id: "game.clear-annotations",
		run: () => {
			if (!gameStore.locked()) setShowClearDialog(true);
		},
	});

	return {
		editTarget,
		showInitialCommentDialog,
		showClearDialog,
		setShowClearDialog,
		formatMoveLabel,
		openMoveEditor,
		saveEdit,
		cancelEdit,
		isFirstWhiteMove,
		openInitialCommentEditor,
		saveInitialComment,
		cancelInitialCommentEditor,
		handleClearAnnotations,
	};
}

export type MoveEditor = ReturnType<typeof useMoveEditor>;
