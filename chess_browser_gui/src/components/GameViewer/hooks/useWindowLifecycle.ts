import { createEffect, createSignal, onCleanup, onMount } from "solid-js";
import {
	extractError,
	removeBoardState,
	setBoardState,
	setUnsavedChanges,
} from "../../../commands";
import { showError } from "../../../notify";
import type { GameStoreValue } from "../../../stores/gameStore";
import {
	destroyCurrentWindow,
	getCurrentWindowLabel,
	listenCurrentWindowCloseRequested,
} from "../../../webview";

/** Window-level concerns for a game window: the async window label, the
 * board-state mirror effect, and the unsaved-changes close guard (with the
 * promise-race-safe listener disposal and restore-on-failure behaviour). */
export function useWindowLifecycle(gameStore: GameStoreValue) {
	const [windowLabel, setWindowLabel] = createSignal<string | null>(null);
	const [showUnsavedDialog, setShowUnsavedDialog] = createSignal(false);
	const [closingWindow, setClosingWindow] = createSignal(false);

	let allowWindowClose = false;
	let unlistenClose: (() => void) | undefined;
	let closeListenerDisposed = false;

	const installCloseListener = () => {
		void listenCurrentWindowCloseRequested((event) => {
			if (allowWindowClose || !gameStore.isDirty()) return;
			event.preventDefault();
			if (!showUnsavedDialog()) setShowUnsavedDialog(true);
		})
			.then((dispose) => {
				if (closeListenerDisposed) {
					dispose();
				} else {
					unlistenClose = dispose;
				}
			})
			.catch(() => {});
	};

	onMount(async () => {
		setWindowLabel(await getCurrentWindowLabel());
	});

	createEffect(() => {
		const label = windowLabel();
		const fen = gameStore.currentFen();
		if (label && fen) {
			setBoardState(label, document.title, fen);
		}
	});

	// An app update restarts without asking each window to close, so the
	// updater reads the unsaved state from the backend instead.
	createEffect(() => {
		void setUnsavedChanges(gameStore.isDirty()).catch(() => {});
	});

	onMount(() => {
		installCloseListener();
		onCleanup(() => {
			closeListenerDisposed = true;
			unlistenClose?.();
			unlistenClose = undefined;
		});
	});

	onCleanup(() => {
		const label = windowLabel();
		if (label) removeBoardState(label);
	});

	return {
		windowLabel,
		showUnsavedDialog,
		setShowUnsavedDialog,
		closingWindow,
		setClosingWindow,
		/** Arms the close bypass, tears down the guard and destroys the
		 * window; restores the guard (and the unsaved-changes dialog) when
		 * destroying fails. */
		async teardownGuardAndClose() {
			allowWindowClose = true;
			unlistenClose?.();
			unlistenClose = undefined;
			setShowUnsavedDialog(false);
			try {
				await destroyCurrentWindow();
			} catch (error) {
				allowWindowClose = false;
				setClosingWindow(false);
				setShowUnsavedDialog(true);
				installCloseListener();
				showError("Failed to close window", extractError(error).message);
			}
		},
	};
}

export type WindowLifecycle = ReturnType<typeof useWindowLifecycle>;
