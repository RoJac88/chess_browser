import { Show } from "solid-js";
import type { GameTransferReport } from "../commands";
import type {
	GameTransferDestination,
	GameTransferPayload,
} from "../gameTransfer";
import { ImportResult } from "./ImportResult";
import { Button } from "./ui/Button";
import { Modal } from "./ui/Modal";

interface GameTransferDialogProps {
	transfer: GameTransferPayload;
	destination: GameTransferDestination;
	state: "confirm" | "importing" | "result";
	reports?: GameTransferReport[] | null;
	error?: string | null;
	onConfirm: () => void;
	onClose: () => void;
}

export function GameTransferDialog(props: GameTransferDialogProps) {
	const sources = () => props.transfer.sources;
	const count = () =>
		sources().reduce((total, source) => total + source.count, 0);
	const sourceLabel = () =>
		sources()
			.map((source) => source.sourceName)
			.join(", ");
	return (
		<Modal
			onClose={props.onClose}
			busy={props.state === "importing"}
			ariaLabel="Copy games"
		>
			<Show when={props.state === "confirm"}>
				<div class="dialog__body">
					<h2 class="dialog__title">Copy games</h2>
					<p class="dialog__text">
						Import <strong>{count()}</strong> game{count() !== 1 ? "s" : ""}{" "}
						from <strong>{sourceLabel()}</strong> into{" "}
						<strong>{props.destination.name}</strong>?
					</p>
				</div>
				<div class="dialog__footer">
					<Button variant="cancel" onClick={props.onClose}>
						Cancel
					</Button>
					<Button variant="primary" onClick={props.onConfirm}>
						Copy
					</Button>
				</div>
			</Show>
			<Show when={props.state === "importing"}>
				<div class="dialog__body">
					<h2 class="dialog__title">Importing games...</h2>
					<p class="dialog__text">
						Importing <strong>{count()}</strong> game{count() !== 1 ? "s" : ""}{" "}
						into <strong>{props.destination.name}</strong>...
					</p>
					<div class="spinner" />
				</div>
			</Show>
			<Show when={props.state === "result"}>
				<div class="dialog__body">
					<h2 class="dialog__title">
						{props.error ? "Import failed" : "Import complete"}
					</h2>
					<ImportResult
						result={props.reports ?? undefined}
						error={props.error ?? undefined}
					/>
				</div>
				<div class="dialog__footer">
					<Button variant="primary" onClick={props.onClose}>
						Close
					</Button>
				</div>
			</Show>
		</Modal>
	);
}
