import { createSignal } from "solid-js";
import {
	type PromotionContext,
	type UserMoveContext,
	useAction,
} from "../../../actions";
import type { GameTreeNode, MoveResultDto } from "../../../commands";
import { validateMove } from "../../../commands";
import { showError } from "../../../notify";
import type { GameStoreValue } from "../../../stores/gameStore";
import type { GameViewerConfigStoreValue } from "../../../stores/gameViewerConfigStore";

const MAX_VARIATION_DEPTH = 4;

type EngineMoveInsertMode = "prompt" | "mainline" | "variation";

/** Move insertion from every input source: board drops (`handleUserMove`),
 * the Book tab (`playBookMove`) and the engine pane (`insertEngineMove`).
 * Owns the insert-move and promotion dialog state. Board resets (bumping
 * `boardResetKey`) are delegated to the caller so a single counter drives
 * the chessboard's reset effect. */
export function useMoveInsertion(
	gameStore: GameStoreValue,
	configStore: GameViewerConfigStoreValue,
	options: {
		stopPlay: () => void;
		shortcutsAllowed: () => boolean;
		bumpBoardReset: () => void;
	},
) {
	const [showInsertDialog, setShowInsertDialog] = createSignal(false);
	const [pendingInsertUci, setPendingInsertUci] = createSignal<string | null>(
		null,
	);
	const [pendingInsertResult, setPendingInsertResult] =
		createSignal<MoveResultDto | null>(null);
	const [showPromotionDialog, setShowPromotionDialog] = createSignal(false);
	const [promotionFrom, setPromotionFrom] = createSignal<string | null>(null);
	const [promotionTo, setPromotionTo] = createSignal<string | null>(null);

	async function insertOrAdvance(
		node: GameTreeNode,
		uci: string,
		placement: EngineMoveInsertMode,
	): Promise<void> {
		const path = gameStore.currentPath();
		for (let i = 0; i < node.children.length; i++) {
			if (node.children[i].uci === uci) {
				gameStore.setCurrentPath([...path, i]);
				return;
			}
		}

		let result: MoveResultDto;
		try {
			result = await validateMove(node.fen, uci);
		} catch {
			return;
		}

		if (placement === "mainline") {
			gameStore.insertMoveAsMainline(uci, result);
			return;
		}
		if (placement === "variation") {
			if (gameStore.currentVariationDepth() < MAX_VARIATION_DEPTH) {
				gameStore.insertMoveAsVariation(uci, result);
			}
			return;
		}
		// "prompt": leaf moves extend the main line directly, anything else
		// opens the insert dialog so the user picks mainline/variation.
		if (node.children.length === 0) {
			gameStore.insertMoveAsMainline(uci, result);
		} else {
			setPendingInsertUci(uci);
			setPendingInsertResult(result);
			setShowInsertDialog(true);
		}
	}

	async function handleUserMove(from: string, to: string, promotion?: string) {
		options.stopPlay();
		const data = gameStore.gameData();
		if (!data) return;
		const node = gameStore.getNodeAt(data.tree, gameStore.currentPath());
		if (!node) return;
		await insertOrAdvance(node, from + to + (promotion ?? ""), "prompt");
	}

	function handlePromotionSelect(role: "queen" | "rook" | "bishop" | "knight") {
		setShowPromotionDialog(false);
		const from = promotionFrom();
		const to = promotionTo();
		setPromotionFrom(null);
		setPromotionTo(null);
		if (!from || !to) return;
		const suffix =
			role === "queen"
				? "q"
				: role === "rook"
					? "r"
					: role === "bishop"
						? "b"
						: "n";
		void handleUserMove(from, to, suffix);
	}

	function handlePromotionCancel() {
		setShowPromotionDialog(false);
		setPromotionFrom(null);
		setPromotionTo(null);
		options.bumpBoardReset();
	}

	function confirmInsertAsMainline() {
		const uci = pendingInsertUci();
		const result = pendingInsertResult();
		if (!uci || !result) return;
		gameStore.insertMoveAsMainline(uci, result);
		setShowInsertDialog(false);
		setPendingInsertUci(null);
		setPendingInsertResult(null);
	}

	function confirmInsertAsVariation() {
		const uci = pendingInsertUci();
		const result = pendingInsertResult();
		if (!uci || !result) return;
		gameStore.insertMoveAsVariation(uci, result);
		setShowInsertDialog(false);
		setPendingInsertUci(null);
		setPendingInsertResult(null);
	}

	function cancelInsertDialog() {
		setShowInsertDialog(false);
		setPendingInsertUci(null);
		setPendingInsertResult(null);
		options.bumpBoardReset();
	}

	/**
	 * Plays a move picked from the Book tab: advancing to an existing child
	 * wins, a leaf extends the main line, anything else inserts the move as
	 * a new variation (no prompt — the user explicitly chose the move).
	 */
	async function playBookMove(uci: string) {
		const data = gameStore.gameData();
		if (!data) return;
		const node = gameStore.getNodeAt(data.tree, gameStore.currentPath());
		if (!node) return;

		for (let i = 0; i < node.children.length; i++) {
			if (node.children[i].uci === uci) {
				options.stopPlay();
				gameStore.setCurrentPath([...gameStore.currentPath(), i]);
				return;
			}
		}

		try {
			const result = await validateMove(node.fen, uci);
			options.stopPlay();
			if (node.children.length === 0) {
				gameStore.insertMoveAsMainline(uci, result);
			} else if (gameStore.currentVariationDepth() < MAX_VARIATION_DEPTH) {
				gameStore.insertMoveAsVariation(uci, result);
			} else {
				showError(
					"Cannot insert variation",
					`Variations are limited to ${MAX_VARIATION_DEPTH} levels of nesting`,
				);
			}
		} catch {
			return;
		}
	}

	async function insertEngineMove(mode: EngineMoveInsertMode) {
		if (!options.shortcutsAllowed()) return;
		const info = configStore.latestEngineInfo();
		if (
			!configStore.selectedEngine() ||
			!info ||
			info.status === "stopped" ||
			info.fen !== gameStore.currentFen()
		) {
			return;
		}

		const uci = info.lines[0]?.uciPv[0];
		if (!uci) return;

		const node = gameStore.currentNode();
		if (!node) return;
		options.stopPlay();
		await insertOrAdvance(node, uci, mode);
	}

	/** Chessboard promotion callback: arms the dialog. */
	function openPromotion(from: string, to: string) {
		setPromotionFrom(from);
		setPromotionTo(to);
		setShowPromotionDialog(true);
	}

	useAction({
		id: "move.user-move",
		run: (ctx) => {
			if (!ctx) return;
			const move = ctx as UserMoveContext;
			void handleUserMove(move.from, move.to, move.promotion);
		},
	});
	useAction({
		id: "move.insert",
		run: (ctx) => {
			if (!ctx) return;
			const move = ctx as UserMoveContext;
			void handleUserMove(move.from, move.to, move.promotion);
		},
	});
	useAction({
		id: "move.insert-engine-move",
		run: () => void insertEngineMove("prompt"),
	});
	useAction({
		id: "move.promote-pawn",
		run: (ctx) => {
			if (!ctx) return;
			const promotion = ctx as PromotionContext;
			handlePromotionSelect(promotion.role);
		},
	});
	// Prompt keys: live only while their prompt is open, so a key bound to
	// them does not shadow the board's keys the rest of the time.
	useAction({
		id: "move.cancel-promotion",
		when: showPromotionDialog,
		run: handlePromotionCancel,
	});
	useAction({
		id: "move.cancel-insert",
		when: showInsertDialog,
		run: cancelInsertDialog,
	});
	useAction({
		id: "move.insert-mainline",
		when: showInsertDialog,
		run: confirmInsertAsMainline,
	});
	useAction({
		id: "move.insert-variation",
		when: showInsertDialog,
		run: confirmInsertAsVariation,
	});
	useAction({
		id: "move.insert-engine-move-mainline",
		run: () => void insertEngineMove("mainline"),
	});
	useAction({
		id: "move.insert-engine-move-variation",
		run: () => void insertEngineMove("variation"),
	});

	return {
		maxVariationDepth: MAX_VARIATION_DEPTH,
		showInsertDialog,
		pendingInsertUci,
		showPromotionDialog,
		promotionTo,
		openPromotion,
		handleUserMove,
		playBookMove,
	};
}

export type MoveInsertion = ReturnType<typeof useMoveInsertion>;
