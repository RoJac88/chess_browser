import type { JSX } from "solid-js";
import { Show } from "solid-js";
import { Button } from "./Button";
import { CircularTimer } from "./CircularTimer";
import { DialogFooter } from "./DialogFooter";
import { Modal } from "./Modal";
import { ProgressBar } from "./ProgressBar";

interface ImportFlowDialogProps {
	state:
		| "calculating"
		| "confirm"
		| "importing"
		| "cancelling"
		| "result";
	confirmTitle: JSX.Element;
	confirmContent: JSX.Element;
	confirmLabel: string;
	importingTitle: JSX.Element;
	importingContent: JSX.Element;
	resultTitle: JSX.Element;
	resultContent: JSX.Element;
	progress?: number;
	onConfirm: () => void;
	onClose: () => void;
	onAbort?: () => void;
	autoConfirmMs?: number;
	wide?: boolean;
	ariaLabel?: string;
	calculatingTitle?: JSX.Element;
	calculatingContent?: JSX.Element;
}

export function ImportFlowDialog(props: ImportFlowDialogProps) {
	return (
		<Modal
			onClose={props.onClose}
			busy={
				props.state === "calculating" ||
				props.state === "importing" ||
				props.state === "cancelling"
			}
			wide={props.wide}
			class="dialog--import-flow"
			ariaLabel={props.ariaLabel}
		>
			<Show when={props.state === "calculating"}>
				<div class="dialog__body">
					<h2 class="dialog__title">{props.calculatingTitle}</h2>
					<div class="dialog__progress-layout">
						<div class="dialog__progress-message">
							{props.calculatingContent}
						</div>
						<ProgressBar label="Import progress" />
						<div class="spinner" />
					</div>
				</div>
				<Show when={props.onAbort}>
					<DialogFooter>
						<Button variant="cancel" onClick={props.onAbort}>
							Abort
						</Button>
					</DialogFooter>
				</Show>
			</Show>
			<Show when={props.state === "confirm"}>
				<div class="dialog__body">
					<h2 class="dialog__title">{props.confirmTitle}</h2>
					{props.confirmContent}
					<Show when={props.autoConfirmMs}>
						<div class="dialog__auto-confirm">
							<CircularTimer
								durationMs={props.autoConfirmMs!}
								onComplete={props.onConfirm}
							/>
							<p class="dialog__text dialog__auto-confirm-text">
								Auto-confirming in{" "}
								{Math.ceil(props.autoConfirmMs! / 1000)}s
							</p>
						</div>
					</Show>
				</div>
				<DialogFooter>
					<Button variant="cancel" onClick={props.onClose}>
						Cancel
					</Button>
					<Button variant="primary" onClick={props.onConfirm}>
						{props.confirmLabel}
					</Button>
				</DialogFooter>
			</Show>
			<Show when={props.state === "importing"}>
				<div class="dialog__body">
					<h2 class="dialog__title">{props.importingTitle}</h2>
					<div class="dialog__progress-layout">
						<div class="dialog__progress-message">
							{props.importingContent}
						</div>
						<ProgressBar
							value={props.progress ?? 0}
							label="Import progress"
						/>
						<div class="spinner" />
					</div>
				</div>
				<Show when={props.onAbort}>
					<DialogFooter>
						<Button variant="cancel" onClick={props.onAbort}>
							Abort
						</Button>
					</DialogFooter>
				</Show>
			</Show>
			<Show when={props.state === "cancelling"}>
				<div class="dialog__body">
					<h2 class="dialog__title">Cancelling import...</h2>
					<div class="dialog__progress-layout">
						<p class="dialog__text">
							Waiting for the import to stop...
						</p>
						<div class="spinner" />
					</div>
				</div>
			</Show>
			<Show when={props.state === "result"}>
				<div class="dialog__body">
					<h2 class="dialog__title">{props.resultTitle}</h2>
					{props.resultContent}
				</div>
				<DialogFooter>
					<Button variant="primary" onClick={props.onClose}>
						Close
					</Button>
				</DialogFooter>
			</Show>
		</Modal>
	);
}
