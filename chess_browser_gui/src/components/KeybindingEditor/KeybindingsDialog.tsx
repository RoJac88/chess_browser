import { createSignal, Show } from "solid-js";
import { useAction } from "../../actions";
import { getWindowKind, type WindowKind } from "../../windowKind";
import { KeyboardIcon } from "../icons";
import { Button } from "../ui/Button";
import { Modal } from "../ui/Modal";
import { KeybindingEditor } from "./KeybindingEditor";

const SUBTITLES: Record<WindowKind, string> = {
	game: "The shortcuts of game windows. Changes are saved at once.",
	database: "The shortcuts of database windows. Changes are saved at once.",
	crosstable: "The shortcuts of crosstable windows. Changes are saved at once.",
	main: "The shortcuts of the file explorer. Changes are saved at once.",
};

/** The shortcut editor for the current window's actions, on F1 in every
 * window (Settings shows the same editor for all windows). */
export function KeybindingsDialog() {
	const [open, setOpen] = createSignal(false);
	const windowKind = getWindowKind();

	useAction({
		id: "app.toggle-keybindings",
		run: () => setOpen((prev) => !prev),
	});
	useAction({
		id: "dialog.cancel",
		when: () => open(),
		run: () => setOpen(false),
	});

	const close = () => setOpen(false);

	return (
		<Show when={open()}>
			<Modal
				onClose={close}
				size="lg"
				class="keymap-dialog"
				title="Keyboard shortcuts"
				subtitle={SUBTITLES[windowKind]}
				icon={<KeyboardIcon size={16} />}
				footer={
					<Button variant="cancel" onClick={close}>
						Close
					</Button>
				}
			>
				<div class="dialog__body keymap-dialog__body">
					<KeybindingEditor window={windowKind} autofocus />
				</div>
			</Modal>
		</Show>
	);
}
