import { openUrl } from "@tauri-apps/plugin-opener";
import { createSignal, Match, Show, Switch } from "solid-js";
import { useAction } from "../actions";
import { events } from "../bindings";
import type { AppUpdate, UpdateProgress } from "../commands";
import { cancelUpdateDownload, extractError, installUpdate } from "../commands";
import { useTauriEvent } from "../lib/composables";
import { formatDownloadProgress } from "../lib/format";
import { showError } from "../notify";
import { dismissUpdate, offeredUpdate, skipUpdate } from "../stores/updates";
import { ExternalLinkIcon } from "./icons";
import { Button } from "./ui/Button";
import { Modal } from "./ui/Modal";
import { ProgressBar } from "./ui/ProgressBar";
import { StatusMessage } from "./ui/StatusMessage";
import "./UpdateDialog.css";

/** Offers the update found by the last check. Part of every window's
 * chrome, since any window can open Settings and check from there. */
export function UpdateDialog() {
	return (
		<Show when={offeredUpdate()} keyed>
			{(update) => <UpdateOffer update={update} />}
		</Show>
	);
}

function UpdateOffer(props: { update: AppUpdate }) {
	const [busy, setBusy] = createSignal(false);
	const [progress, setProgress] = createSignal<UpdateProgress | null>(null);
	const [problem, setProblem] = createSignal<{
		blocked: boolean;
		message: string;
	} | null>(null);

	// Focus starts on Later, and Enter is not bound to the update, so typing
	// when the dialog appears at startup cannot start it.
	useAction({ id: "dialog.cancel", when: () => !busy(), run: dismissUpdate });

	useTauriEvent(events.updateProgress, (payload) => {
		if (busy()) setProgress(payload);
	});

	const install = async () => {
		setProblem(null);
		setProgress(null);
		setBusy(true);
		try {
			// The app restarts, so the dialog stays busy on success.
			await installUpdate();
		} catch (e) {
			const error = extractError(e);
			setBusy(false);
			if (error.code === "cancelled") return;
			setProblem({
				blocked: error.code === "update_blocked",
				message: error.message,
			});
		}
	};

	const openReleasePage = () => {
		openUrl(props.update.releaseUrl).catch((e) =>
			showError("Could not open the release page", extractError(e).message),
		);
	};

	const percent = () => {
		const current = progress();
		if (!current?.total) return undefined;
		return Math.min(100, (current.downloaded / current.total) * 100);
	};

	const title = () => {
		if (!busy()) {
			return props.update.installed ? "Restart to update" : "Update available";
		}
		return progress()?.installing || props.update.installed
			? "Installing update…"
			: "Downloading update…";
	};

	return (
		<Modal
			title={title()}
			subtitle={`Version ${props.update.version} (you have ${props.update.currentVersion})`}
			busy={busy()}
			onClose={dismissUpdate}
			footer={
				<Show
					when={!busy()}
					fallback={
						<Button
							variant="cancel"
							disabled={progress()?.installing || props.update.installed}
							onClick={() => void cancelUpdateDownload()}
						>
							Cancel
						</Button>
					}
				>
					<Show when={!props.update.installed}>
						<Button
							variant="ghost"
							class="update-dialog__skip"
							onClick={() => skipUpdate(props.update.version)}
						>
							Skip this version
						</Button>
					</Show>
					<Button variant="cancel" data-autofocus="" onClick={dismissUpdate}>
						Later
					</Button>
					<Show
						when={props.update.canInstall || props.update.installed}
						fallback={
							<Button variant="primary" onClick={openReleasePage}>
								Open release page
							</Button>
						}
					>
						<Button variant="primary" onClick={() => void install()}>
							{props.update.installed ? "Restart" : "Update and restart"}
						</Button>
					</Show>
				</Show>
			}
		>
			<div class="dialog__body update-dialog__body">
				<Switch>
					<Match when={busy() && progress()?.installing}>
						<div class="dialog__busy">
							<p class="dialog__text">
								Chess Browser will restart when the update is installed. Your
								system may ask for permission first.
							</p>
							<div class="spinner" />
						</div>
					</Match>
					<Match when={busy()}>
						<div class="dialog__progress-layout">
							<ProgressBar value={percent()} label="Update download" />
							<p class="dialog__text">
								{formatDownloadProgress(
									progress()?.downloaded ?? 0,
									progress()?.total ?? null,
								)}
							</p>
						</div>
					</Match>
					<Match when={!busy()}>
						<Show when={props.update.notes}>
							<p class="update-dialog__notes">{props.update.notes}</p>
						</Show>
						<Show
							when={props.update.canInstall}
							fallback={
								<p class="dialog__text">
									This copy of Chess Browser can't update itself. Update it the
									way you installed it, or download the new version from the
									release page.
								</p>
							}
						>
							<Button size="sm" onClick={openReleasePage}>
								<ExternalLinkIcon size={12} />
								<span>View on GitHub</span>
							</Button>
						</Show>
						<Show when={problem()}>
							{(current) => (
								<StatusMessage
									variant={current().blocked ? "warning" : "danger"}
								>
									{current().message}
								</StatusMessage>
							)}
						</Show>
					</Match>
				</Switch>
			</div>
		</Modal>
	);
}
