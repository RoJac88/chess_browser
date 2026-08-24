import { createSignal, For, onMount, Show } from "solid-js";
import { useAction, useDispatch } from "../actions";
import {
	extractError,
	getFileProperties,
	reindexDatabase,
} from "../commands";
import type { FileProperties } from "../types";
import { useTauriEvent } from "../lib/composables";
import { showSuccess } from "../notify";
import { FileEntryIcon } from "./FileEntryIcon";
import { Button } from "./ui/Button";
import { DialogFooter } from "./ui/DialogFooter";
import { Modal } from "./ui/Modal";
import { StatusMessage } from "./ui/StatusMessage";
import "./PropertiesDialog.css";

interface PropertiesDialogProps {
	path: string;
	onClose: () => void;
}

function formatBytes(bytes: number): string {
	if (bytes < 1024) return `${bytes} B`;
	const units = ["KB", "MB", "GB", "TB"];
	let value = bytes;
	let unit = -1;
	do {
		value /= 1024;
		unit += 1;
	} while (value >= 1024 && unit < units.length - 1);
	return `${value.toFixed(1)} ${units[unit]}`;
}

function formatDate(unixSecs: number): string {
	return new Date(unixSecs * 1000).toLocaleString();
}

export function PropertiesDialog(props: PropertiesDialogProps) {
	const dispatch = useDispatch();
	useAction({ id: "dialog.cancel", run: props.onClose });
	const [data, setData] = createSignal<FileProperties | null>(null);
	const [error, setError] = createSignal<string | null>(null);
	const [rebuilding, setRebuilding] = createSignal(false);
	const [rebuildError, setRebuildError] = createSignal<string | null>(null);
	const [progress, setProgress] = createSignal<{
		done: number;
		total: number;
	} | null>(null);

	const refresh = () => {
		return getFileProperties(props.path)
			.then((properties) => setData(properties))
			.catch((e) => setError(extractError(e).message));
	};

	onMount(() => {
		void refresh();
	});

	useTauriEvent<{ path: string; gamesDone: number; gamesTotal: number }>(
		"index-rebuild-progress",
		(event) => {
			if (event.path !== props.path) return;
			setProgress({ done: event.gamesDone, total: event.gamesTotal });
		},
	);
	useTauriEvent<{ path: string }>("index-rebuild-finished", (event) => {
		if (event.path === props.path) setProgress(null);
	});

	const startRebuild = () => {
		setRebuilding(true);
		setRebuildError(null);
		setProgress(null);
		reindexDatabase(props.path)
			.then(async (rebuilt) => {
				if (rebuilt.length > 0) {
					showSuccess(
						"Indexes rebuilt",
						`Rebuilt ${rebuilt.join(", ")}`,
					);
				}
				await refresh();
			})
			.catch((e) => setRebuildError(extractError(e).message))
			.finally(() => {
				setRebuilding(false);
				setProgress(null);
			});
	};

	const typeLabel = () =>
		data()?.entryType === "database" ? "Chess Browser Database" : "PGN file";

	const createdAtLabel = () => {
		const d = data();
		if (!d) return "";
		return d.createdAt !== null ? formatDate(d.createdAt) : "Unknown";
	};

	const hasDatabaseIndexes = () =>
		data() !== null &&
		data()?.entryType === "database" &&
		(data()?.indexes.length ?? 0) > 0;

	const anyIndexDirty = () => data()?.indexes.some((i) => i.dirty) ?? false;

	const progressLabel = () => {
		const p = progress();
		if (!p || p.total === 0) return "Rebuilding…";
		return `Rebuilding… ${Math.min(p.done, p.total).toLocaleString()}/${p.total.toLocaleString()} games`;
	};

	return (
		<Modal
			onClose={() => dispatch("dialog.cancel")}
			ariaLabel="Properties"
			wide
			class="properties-dialog"
		>
			<div class="dialog__body properties-dialog__body">
				<div class="properties-dialog__header">
					<Show when={data()}>
						{(p) => (
							<div class="properties-dialog__file-icon">
								<FileEntryIcon type={p().entryType} />
							</div>
						)}
					</Show>
					<div>
						<h2 class="dialog__title">Properties</h2>
						<Show when={data()}>
							{(p) => <p class="properties-dialog__subtitle">{p().name}</p>}
						</Show>
					</div>
				</div>
				<Show when={error()}>
					<StatusMessage variant="danger" class="status-message--inline">
						{error()}
					</StatusMessage>
				</Show>
				<Show when={!error() && !data()}>
					<div class="spinner" />
				</Show>
				<Show when={data()}>
					{(p) => (
						<>
							<div class="properties-dialog__rows">
								<div class="properties-dialog__row">
									<span class="properties-dialog__row-label">Name</span>
									<span class="properties-dialog__row-value">{p().name}</span>
								</div>
								<div class="properties-dialog__row">
									<span class="properties-dialog__row-label">Type</span>
									<span class="properties-dialog__row-value">
										{typeLabel()}
									</span>
								</div>
								<div class="properties-dialog__row">
									<span class="properties-dialog__row-label">Games</span>
									<span class="properties-dialog__row-value">
										{p().gameCount.toLocaleString()}
									</span>
								</div>
								<Show
									when={
										p().entryType === "database" && p().formatVersion !== null
									}
								>
									<div class="properties-dialog__row">
										<span class="properties-dialog__row-label">Format</span>
										<span class="properties-dialog__row-value">
											v{p().formatVersion}{" "}
											<Show
												when={p().formatCurrent}
												fallback={
													<span class="properties-dialog__badge properties-dialog__badge--warn">
														Migration required
													</span>
												}
											>
												<span class="properties-dialog__badge properties-dialog__badge--ok">
													Current
												</span>
											</Show>
										</span>
									</div>
								</Show>
								<div class="properties-dialog__row">
									<span class="properties-dialog__row-label">Created</span>
									<span class="properties-dialog__row-value">
										{createdAtLabel()}
									</span>
								</div>
								<div class="properties-dialog__row">
									<span class="properties-dialog__row-label">Size on disk</span>
									<span class="properties-dialog__row-value">
										{formatBytes(p().sizeBytes)}
									</span>
								</div>
							</div>

							<Show when={p().entryType === "database"}>
								<div class="properties-dialog__collections">
									<section class="properties-dialog__collection">
										<div class="properties-dialog__collection-header">
											<div>
												<h3>Imported files</h3>
												<p>PGN sources used to build this database</p>
											</div>
											<FileEntryIcon type="pgn_file" />
										</div>
										<div class="properties-dialog__table">
											<For each={p().importedFiles}>
												{(f) => (
													<div class="properties-dialog__table-row">
														<span
															class="properties-dialog__table-name"
															title={f.path}
														>
															<FileEntryIcon type="pgn_file" />
															<span>{f.name}</span>
														</span>
														<span class="properties-dialog__table-size">
															{f.exists && f.sizeBytes !== null
																? formatBytes(f.sizeBytes)
																: "missing"}
														</span>
													</div>
												)}
											</For>
										</div>
										<div class="properties-dialog__collection-footer">
											{p().importedFiles.length.toLocaleString()}{" "}
											{p().importedFiles.length === 1 ? "file" : "files"}
										</div>
									</section>

									<section class="properties-dialog__collection">
										<div class="properties-dialog__collection-header">
											<div>
												<h3>Indexes</h3>
												<p>On-disk structures used for search</p>
											</div>
											<FileEntryIcon type="database" />
										</div>
										<Show when={hasDatabaseIndexes()}>
											<div class="properties-dialog__table">
												<For each={p().indexes}>
													{(i) => (
														<div class="properties-dialog__table-row properties-dialog__table-row--index">
															<span class="properties-dialog__table-name">
																<span>{i.name}</span>
															</span>
															<span class="properties-dialog__table-meta">
																{i.segmentCount}{" "}
																{i.segmentCount === 1 ? "segment" : "segments"}
															</span>
															<Show
																when={i.dirty}
																fallback={
																	<span class="properties-dialog__badge properties-dialog__badge--ok">
																		Up to date
																	</span>
																}
															>
																<span class="properties-dialog__badge properties-dialog__badge--warn">
																	Needs rebuild
																</span>
															</Show>
															<span class="properties-dialog__table-size">
																{formatBytes(i.sizeBytes)}
															</span>
														</div>
													)}
												</For>
											</div>
										</Show>
										<Show when={rebuildError()}>
											<StatusMessage
												variant="danger"
												class="status-message--inline"
											>
												{rebuildError()}
											</StatusMessage>
										</Show>
										<div class="properties-dialog__index-footer">
											<Show
												when={anyIndexDirty()}
												fallback={
													<span>All indexes up to date</span>
												}
											>
												<Button
													variant="primary"
													onClick={startRebuild}
													disabled={rebuilding()}
												>
													{rebuilding() ? progressLabel() : "Rebuild indexes"}
												</Button>
											</Show>
										</div>
									</section>
								</div>
							</Show>
						</>
					)}
				</Show>
			</div>
			<DialogFooter>
				<Button variant="cancel" onClick={() => dispatch("dialog.cancel")}>
					Close
				</Button>
			</DialogFooter>
		</Modal>
	);
}
