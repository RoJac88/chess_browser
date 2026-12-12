import { createSignal } from "solid-js";
import { type MovePathContext, useAction } from "../../../actions";
import type { GameStoreValue } from "../../../stores/gameStore";
import type { GameViewerConfigStoreValue } from "../../../stores/gameViewerConfigStore";

/** Autoplay and path navigation. Owns the autoplay interval (cleaned up on
 * dispose) and the variation-selector state shown when the current node has
 * several children. Every navigation stops playback first. */
export function useGameNavigation(
	gameStore: GameStoreValue,
	configStore: GameViewerConfigStoreValue,
	options: { shortcutsAllowed: () => boolean },
) {
	const [showVariationSelector, setShowVariationSelector] = createSignal(false);
	const [pendingForwardPath, setPendingForwardPath] = createSignal<
		number[] | null
	>(null);

	let playTimer: ReturnType<typeof setInterval> | null = null;

	function stopPlay() {
		if (playTimer !== null) {
			clearInterval(playTimer);
			playTimer = null;
		}
		configStore.setIsPlaying(false);
	}

	function togglePlay() {
		if (configStore.isPlaying()) {
			stopPlay();
		} else {
			const node = gameStore.currentNode();
			if (!node || node.children.length === 0) return;
			configStore.setIsPlaying(true);
			playTimer = setInterval(() => {
				const n = gameStore.currentNode();
				if (!n || n.children.length === 0) {
					stopPlay();
					return;
				}
				gameStore.setCurrentPath((prev) => [...prev, 0]);
			}, configStore.autoplayIntervalMs());
		}
	}

	function goForward(mainlineOnly: boolean = false) {
		stopPlay();
		const node = gameStore.currentNode();
		if (!node || node.children.length === 0) return;

		if (!mainlineOnly && node.children.length > 1) {
			setPendingForwardPath(gameStore.currentPath());
			setShowVariationSelector(true);
			return;
		}

		gameStore.setCurrentPath((prev) => [...prev, 0]);
	}

	function goBackward() {
		stopPlay();
		const path = gameStore.currentPath();
		if (path.length === 0) return;
		gameStore.setCurrentPath(path.slice(0, -1));
	}

	function goToStart() {
		stopPlay();
		gameStore.setCurrentPath([]);
	}

	/** End of the line being viewed: inside a variation this stays in the
	 * variation (follows its first children) instead of jumping to the end
	 * of the main line. */
	function goToEnd() {
		stopPlay();
		let node = gameStore.currentNode();
		if (!node) return;

		const path = [...gameStore.currentPath()];
		while (node.children.length > 0) {
			path.push(0);
			node = node.children[0];
		}
		gameStore.setCurrentPath(path);
	}

	function jumpToPly(path?: number[]) {
		if (path !== undefined) {
			stopPlay();
			gameStore.setCurrentPath(path);
		}
	}

	async function selectVariation(childIndex: number) {
		setShowVariationSelector(false);
		const branchPath = pendingForwardPath();
		if (branchPath === null) return;

		stopPlay();
		gameStore.setCurrentPath([...branchPath, childIndex]);
		setPendingForwardPath(null);
	}

	function cancelVariationSelector() {
		setShowVariationSelector(false);
		setPendingForwardPath(null);
	}

	useAction({
		id: "move.advance",
		when: options.shortcutsAllowed,
		run: () => goForward(false),
	});
	useAction({
		id: "move.advance-mainline",
		when: options.shortcutsAllowed,
		run: () => goForward(true),
	});
	useAction({
		id: "move.back",
		when: options.shortcutsAllowed,
		run: goBackward,
	});
	useAction({
		id: "move.first",
		when: options.shortcutsAllowed,
		run: goToStart,
	});
	useAction({ id: "move.last", when: options.shortcutsAllowed, run: goToEnd });
	useAction({
		id: "move.jump-to-ply",
		run: (ctx) => {
			if (!ctx) return;
			const move = ctx as MovePathContext;
			jumpToPly(move.path);
		},
	});
	useAction({ id: "game.play-pause", run: togglePlay });

	return {
		showVariationSelector,
		selectVariation,
		cancelVariationSelector,
		stopPlay,
		togglePlay,
		goForward,
		goBackward,
		goToStart,
		goToEnd,
		jumpToPly,
	};
}

export type GameNavigation = ReturnType<typeof useGameNavigation>;
