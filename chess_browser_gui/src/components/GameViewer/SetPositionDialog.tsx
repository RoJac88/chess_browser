import { createSignal, Show } from "solid-js";
import { useAction, useDispatch } from "../../actions";
import { extractError, positionInfo } from "../../commands";
import type { PositionInfoDto } from "../../types";
import { BoardEditor, type BoardEditorApi } from "../BoardEditor/BoardEditor";
import { Button } from "../ui/Button";
import { ConfirmDialog } from "../ui/ConfirmDialog";
import { DialogFooter } from "../ui/DialogFooter";
import { DialogHeader } from "../ui/DialogHeader";
import { Modal } from "../ui/Modal";
import { StatusMessage } from "../ui/StatusMessage";
import "./SetPositionDialog.css";

interface SetPositionDialogProps {
	/** FEN the editor starts from (the game's current position). */
	initialFen: string;
	/** Whether confirming erases moves; the destructive warning is shown
	 * only in that case. */
	hasMoves: boolean;
	onConfirm: (fen: string, info: PositionInfoDto) => void;
	onCancel: () => void;
}

export function SetPositionDialog(props: SetPositionDialogProps) {
	const dispatch = useDispatch();
	let editorApi: BoardEditorApi | null = null;
	const [validating, setValidating] = createSignal(false);
	const [error, setError] = createSignal<string | null>(null);
	/** Set while the destructive warning is shown on top of the editor. */
	const [pending, setPending] = createSignal<PositionInfoDto | null>(null);

	async function handleConfirm() {
		if (validating() || !editorApi) return;
		setValidating(true);
		setError(null);
		try {
			// Validates the FEN (shakmaty rejects illegal positions) and
			// provides the tree-root data for applying it.
			const info = await positionInfo(editorApi.getFen());
			if (props.hasMoves) {
				setPending(info);
			} else {
				props.onConfirm(info.fen, info);
			}
		} catch (e) {
			setError(extractError(e).message);
		} finally {
			setValidating(false);
		}
	}

	function confirmPending() {
		const info = pending();
		if (!info) return;
		setPending(null);
		props.onConfirm(info.fen, info);
	}

	useAction({
		id: "game.set-position-confirm",
		when: () => !pending() && !validating(),
		run: () => void handleConfirm(),
		allowInEditable: true,
	});
	// The warning ConfirmDialog owns dialog.cancel while it is open; this
	// registration stays inert in that state so Escape does not close both
	// dialogs (the dispatcher runs every matching registration).
	useAction({
		id: "dialog.cancel",
		when: () => !pending(),
		run: props.onCancel,
	});

	return (
		<>
			<Modal
				onClose={() => dispatch("dialog.cancel")}
				busy={validating()}
				wide
				class="set-position-dialog"
				ariaLabel="Set up position"
			>
				<DialogHeader title="Set up position" />
				<div class="dialog__body">
					<p class="set-position-dialog__hint">
						Edit the starting position of this game. Confirming replaces the
						game's initial position.
					</p>
					<BoardEditor
						initialFen={props.initialFen}
						ref={(api) => (editorApi = api)}
					/>
					<Show when={error()}>
						<StatusMessage variant="danger" class="status-message--inline">
							{error()}
						</StatusMessage>
					</Show>
				</div>
				<DialogFooter>
					<Button
						variant="cancel"
						onClick={() => dispatch("dialog.cancel")}
						disabled={validating()}
					>
						Cancel
					</Button>
					<Button
						variant="primary"
						onClick={() => dispatch("game.set-position-confirm")}
						disabled={validating()}
					>
						{validating() ? "Validating..." : "Set Position"}
					</Button>
				</DialogFooter>
			</Modal>
			<Show when={pending()}>
				<ConfirmDialog
					title="Set up initial position"
					message="Setting up a different initial position erases all moves and related annotations in this game."
					confirmLabel="Set position"
					danger
					onConfirm={confirmPending}
					onCancel={() => setPending(null)}
				/>
			</Show>
		</>
	);
}
