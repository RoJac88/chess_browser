import { Show } from "solid-js";
import type { CommandError, PgnParseError } from "../../commands";
import { Button } from "../ui/Button";
import { StatusMessage } from "../ui/StatusMessage";

export interface DbStatusBannersProps {
	rebuildProgress: { done: number; total: number } | null;
	cancelRebuild: () => void;
	isChessbase: boolean;
	onConvert: () => void;
	isOldCbdb: boolean;
	onMigrate: () => void;
	/** Closing the incompatible-version banner closes the whole window. */
	onIncompatibleClose: () => void;
	onDismissOldCbdb: () => void;
	/** A cbdb with games stored before opening names were kept. */
	openingsMissing: boolean;
	/** Progress text of the running `classify-openings` task, if any. */
	classifyProgress: string | null;
	onClassifyOpenings: () => void;
	onDismissOpeningsMissing: () => void;
	pgnErrors: PgnParseError[];
	onDismissPgnErrors: () => void;
	loadError: CommandError | null;
	/** Dismissing a generic load error closes the window (mirrors the old
	 * banner behaviour). */
	onLoadErrorClose: () => void;
}

/** The pane's stacked status banners: index-rebuild progress, ChessBase
 * read-only notice, old-cbdb/incompatible-version danger banner, the
 * unclassified-openings notice, PGN parse-error notice and the generic
 * load-error banner. */
export function DbStatusBanners(props: DbStatusBannersProps) {
	return (
		<>
			<Show when={props.rebuildProgress}>
				{(progress) => (
					<StatusMessage variant="info" class="status-message--standalone">
						Rebuilding indexes: {progress().done.toLocaleString()} /{" "}
						{progress().total.toLocaleString()} games
						<button type="button" onClick={props.cancelRebuild}>
							Cancel
						</button>
					</StatusMessage>
				)}
			</Show>
			<Show when={props.isChessbase}>
				<StatusMessage
					variant="warning"
					class="status-message--standalone"
					actions={
						<Button variant="cancel" size="sm" onClick={props.onConvert}>
							Convert to cbdb
						</Button>
					}
				>
					This ChessBase database is read-only.
				</StatusMessage>
			</Show>
			<Show
				when={
					(props.isOldCbdb && props.loadError?.code !== "newer_version") ||
					props.loadError?.code === "incompatible_version"
				}
			>
				<StatusMessage
					variant="danger"
					class="status-message--standalone"
					actions={
						<>
							<Show when={props.isOldCbdb}>
								<Button variant="primary" size="sm" onClick={props.onMigrate}>
									Upgrade format
								</Button>
							</Show>
							<Button
								variant="ghost"
								size="sm"
								onClick={() => {
									if (props.loadError?.code === "incompatible_version") {
										props.onIncompatibleClose();
									} else {
										props.onDismissOldCbdb();
									}
								}}
							>
								Close
							</Button>
						</>
					}
				>
					This database requires an upgrade to the current format.
				</StatusMessage>
			</Show>
			<Show
				when={props.openingsMissing && !props.isOldCbdb && !props.loadError}
			>
				<StatusMessage
					variant="info"
					class="status-message--standalone"
					onDismiss={
						props.classifyProgress ? undefined : props.onDismissOpeningsMissing
					}
					dismissLabel="Dismiss"
					actions={
						<Show when={!props.classifyProgress}>
							<Button
								variant="cancel"
								size="sm"
								onClick={props.onClassifyOpenings}
							>
								Classify openings
							</Button>
						</Show>
					}
				>
					{props.classifyProgress ??
						"Games stored before this version have no ECO code or opening yet. Classify them once to see and sort them all."}
				</StatusMessage>
			</Show>
			<Show when={props.pgnErrors.length > 0}>
				<StatusMessage
					variant="warning"
					class="status-message--standalone"
					onDismiss={props.onDismissPgnErrors}
					dismissLabel="Dismiss"
				>
					{props.pgnErrors.length} game
					{props.pgnErrors.length !== 1 ? "s" : ""} could not be parsed and{" "}
					{props.pgnErrors.length !== 1 ? "are" : "is"} not shown.
				</StatusMessage>
			</Show>
			<Show when={props.loadError}>
				{(err) => (
					<Show when={err().code !== "incompatible_version"} fallback={null}>
						<StatusMessage
							variant="danger"
							class="status-message--standalone"
							title={openErrorTitle(err().code)}
							onDismiss={props.onLoadErrorClose}
							dismissLabel="Close"
						>
							{err().message}
						</StatusMessage>
					</Show>
				)}
			</Show>
		</>
	);
}

/** Maps error codes to banner titles for the generic load-error banner. */
export function openErrorTitle(code: string): string {
	if (code === "incompatible_version") return "Incompatible database";
	if (code === "newer_version") return "Created by a newer version";
	if (code === "database_not_found") return "Database deleted";
	if (code === "database_moved") return "Database moved";
	return "Could not open database";
}
