import { createSignal, For, onMount, Show } from "solid-js";
import { useAction, useDispatch } from "../actions";
import {
	analyzeImportedFiles,
	createMaintenanceTask,
	extractError,
	getFileProperties,
	type MaintenanceTaskKind,
	type Task,
} from "../commands";
import { useTauriEvent } from "../lib/composables";
import { showError } from "../notify";
import { isActiveStatus, openTasksTab, useTasks } from "../stores/tasksStore";
import type { FileProperties, ImportedFileAnalysis } from "../types";
import { formatBytes } from "../utils";
import { CacheSection } from "./CacheSection";
import { FileEntryIcon } from "./FileEntryIcon";
import { StorageBreakdown } from "./StorageBreakdown";
import { Button } from "./ui/Button";
import { DialogFooter } from "./ui/DialogFooter";
import { Modal } from "./ui/Modal";
import { StatusMessage } from "./ui/StatusMessage";
import "./PropertiesDialog.css";

interface PropertiesDialogProps {
	path: string;
	onClose: () => void;
}

function formatDate(unixSecs: number): string {
	return new Date(unixSecs * 1000).toLocaleString();
}

export function PropertiesDialog(props: PropertiesDialogProps) {
	const dispatch = useDispatch();
	useAction({ id: "dialog.cancel", run: props.onClose });
	const tasks = useTasks();
	const [data, setData] = createSignal<FileProperties | null>(null);
	const [error, setError] = createSignal<string | null>(null);
	/**
	 * Per-source game presence, keyed by the source's import-time file hash.
	 * Null while the check is running (or has not run for a non-database).
	 */
	const [analyses, setAnalyses] = createSignal<Map<
		string,
		ImportedFileAnalysis
	> | null>(null);
	let analysisGeneration = 0;

	/**
	 * Tasks currently targeting this database. The dialog stays fully usable
	 * while they run; buttons are disabled per operation and closing the
	 * dialog never interrupts anything.
	 */
	const pathTasks = () =>
		tasks
			.tasks()
			.filter((t) => t.targetPath === props.path && isActiveStatus(t.status));
	const hasActiveTask = (kind: MaintenanceTaskKind) =>
		pathTasks().some((t) => t.kind === kind);
	const busy = () => pathTasks().length > 0;
	const activeLabel = () => {
		const current = pathTasks()[0];
		return current ? `${current.title}…` : null;
	};

	/**
	 * Presence check for every imported source (slow: re-parses each source
	 * file). Runs after the snapshot loads; imported-file rows show a
	 * spinner until it resolves, then their per-file status.
	 */
	const analyze = () => {
		const generation = ++analysisGeneration;
		analyzeImportedFiles(props.path)
			.then((results) => {
				if (generation !== analysisGeneration) return;
				setAnalyses(new Map(results.map((a) => [a.fileHash, a])));
			})
			.catch(() => {
				if (generation !== analysisGeneration) return;
				setAnalyses(new Map());
			});
	};

	const refresh = () => {
		return getFileProperties(props.path)
			.then((properties) => {
				setData(properties);
				// Re-check presence whenever the snapshot changes, so
				// deletions and reimports are reflected immediately.
				if (properties.entryType === "database") {
					analyze();
				}
			})
			.catch((e) => setError(extractError(e).message));
	};

	onMount(() => {
		void refresh();
	});

	// Refresh the property snapshot whenever a task for this database
	// finishes, so counts/index badges stay accurate.
	const maybeRefresh = (task: Task) => {
		if (
			task.targetPath === props.path &&
			task.status != null &&
			!isActiveStatus(task.status)
		) {
			void refresh();
		}
	};
	useTauriEvent<Task>("task-updated", maybeRefresh);

	const startTask = (kind: MaintenanceTaskKind) => {
		createMaintenanceTask(kind, props.path)
			.then(() => openTasksTab())
			.catch((e) =>
				showError("Could not start operation", extractError(e).message),
			);
	};

	const analysisModified = (fileHash: string) =>
		analyses()?.get(fileHash)?.modifiedSinceImport ?? false;

	/**
	 * Badge for one imported file: complete, or how many of its games were
	 * deleted (soft-deleted games are restored by a reimport, missing ones
	 * re-added). Null while no analysis result exists for the file.
	 */
	const importedFileStatus = (fileHash: string) => {
		const analysis = analyses()?.get(fileHash);
		if (!analysis) return null;
		const presence = analysis.presence;
		if (!analysis.exists) {
			return { tone: "warn" as const, text: "source missing — unknown" };
		}
		if (!presence) {
			return { tone: "warn" as const, text: "unreadable — unknown" };
		}
		if (presence.restorable === 0 && presence.missing === 0) {
			const games = presence.sourceGames.toLocaleString();
			return {
				tone: "ok" as const,
				text: `complete · ${games} ${presence.sourceGames === 1 ? "game" : "games"}`,
			};
		}
		const parts = [
			presence.restorable > 0
				? `${presence.restorable.toLocaleString()} deleted`
				: null,
			presence.missing > 0
				? `${presence.missing.toLocaleString()} missing`
				: null,
		]
			.filter(Boolean)
			.join(", ");
		return {
			tone: "warn" as const,
			text: `${presence.live.toLocaleString()}/${presence.sourceGames.toLocaleString()} present · ${parts} — reimport to restore`,
		};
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

	const hasPendingWork = () =>
		(data()?.pendingEdits ?? 0) > 0 || (data()?.tombstones ?? 0) > 0;

	const segmentBudgetReached = () =>
		data()?.indexes.some((i) => i.segmentCount >= 8) ?? false;

	const canCompact = () => hasPendingWork() || segmentBudgetReached();

	const filterNote = (indexName: string) => {
		const coverage = data()?.filters.find((f) => f.index === indexName);
		if (!coverage || coverage.totalSegments === 0) return null;
		if (coverage.segmentsWithFilter === coverage.totalSegments) return null;
		return `${coverage.segmentsWithFilter}/${coverage.totalSegments} filtered`;
	};

	const pendingWorkLabel = () => {
		const d = data();
		if (!d) return null;
		const parts: string[] = [];
		if (d.pendingEdits > 0) {
			parts.push(
				`${d.pendingEdits.toLocaleString()} edited ${
					d.pendingEdits === 1 ? "game" : "games"
				} will be re-indexed on the next board search`,
			);
		}
		if (d.tombstones > 0) {
			parts.push(
				`${d.tombstones.toLocaleString()} soft-deleted ${
					d.tombstones === 1 ? "game" : "games"
				} awaiting cleanup`,
			);
		}
		return parts.length > 0 ? parts.join(" · ") : null;
	};

	const indexStatus = (
		p: FileProperties,
		index: FileProperties["indexes"][number],
	) => {
		if (index.dirty) {
			return (
				<span class="properties-dialog__badge properties-dialog__badge--warn">
					Needs rebuild
				</span>
			);
		}
		if (p.pendingEdits > 0) {
			return (
				<span class="properties-dialog__badge properties-dialog__badge--warn">
					Updates pending
				</span>
			);
		}
		return (
			<span class="properties-dialog__badge properties-dialog__badge--ok">
				Up to date
			</span>
		);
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
							<div class="properties-dialog__overview">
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
										<Show
											when={
												p().entryType === "database" && p().deletedGames > 0
											}
										>
											{" "}
											<span
												class="properties-dialog__badge properties-dialog__badge--warn"
												title="Soft-deleted games; purge removes them permanently"
											>
												{p().deletedGames.toLocaleString()} deleted
											</span>
										</Show>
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
														Migration available below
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
								<Show when={p().journalPendingOp !== null}>
									<StatusMessage
										variant="warning"
										class="status-message--inline"
									>
										An interrupted {p().journalPendingOp} operation was found.
										It will be resolved automatically the next time this
										database is opened.
									</StatusMessage>
								</Show>
								<Show when={!p().formatCurrent}>
									<StatusMessage
										variant="warning"
										class="status-message--inline"
									>
										This database uses an older format. Upgrade it below to
										enable all v4 features.
									</StatusMessage>
								</Show>
								<Show when={p().integrityProblems.length > 0}>
									<StatusMessage
										variant="danger"
										class="status-message--inline"
									>
										Integrity problems detected:{" "}
										{p()
											.integrityProblems.map(
												(problem) => `${problem.file}: ${problem.problem}`,
											)
											.join("; ")}
									</StatusMessage>
								</Show>

								<div class="properties-dialog__sections">
									<Show when={p().storage.length > 0}>
										<section class="properties-dialog__collection properties-dialog__collection--full">
											<div class="properties-dialog__collection-header">
												<div>
													<h3>Storage</h3>
													<p>
														How this database uses disk space and how much
														compression saves
													</p>
												</div>
												<FileEntryIcon type="database" />
											</div>
											<div class="properties-dialog__collection-body">
												<StorageBreakdown
													entries={p().storage}
													compression={
														p().compression !== null &&
														p().compression!.records > 0
															? p().compression
															: null
													}
												/>
											</div>
											<Show when={p().components.length > 0}>
												<div class="properties-dialog__collection-footer">
													Components:{" "}
													{p()
														.components.map(
															(component) =>
																`${component.name} v${component.version}`,
														)
														.join(" · ")}
												</div>
											</Show>
										</section>
									</Show>

									<div class="properties-dialog__split">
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
													{(f) => {
														const status = () => importedFileStatus(f.fileHash);
														return (
															<div class="properties-dialog__table-row">
																<span
																	class="properties-dialog__table-name"
																	title={f.path}
																>
																	<FileEntryIcon type="pgn_file" />
																	<span>{f.name}</span>
																</span>
																<span
																	class="properties-dialog__table-status"
																	title={status()?.text}
																>
																	<Show
																		when={
																			analyses() !== null &&
																			analysisModified(f.fileHash)
																		}
																	>
																		<span
																			class="properties-dialog__badge properties-dialog__badge--warn"
																			title="This file changed on disk after it was imported"
																		>
																			modified
																		</span>
																	</Show>
																	<Show
																		when={analyses() !== null}
																		fallback={
																			<div
																				class="spinner spinner--mini"
																				aria-hidden="true"
																			/>
																		}
																	>
																		<Show when={status()}>
																			{(s) => (
																				<span
																					class={`properties-dialog__table-note properties-dialog__table-note--${s().tone}`}
																				>
																					{s().text}
																				</span>
																			)}
																		</Show>
																	</Show>
																</span>
																<span class="properties-dialog__table-size">
																	{f.exists && f.sizeBytes !== null
																		? formatBytes(f.sizeBytes)
																		: "missing"}
																</span>
															</div>
														);
													}}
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
															<div class="properties-dialog__index-row">
																<div class="properties-dialog__index-main">
																	<span
																		class="properties-dialog__index-name"
																		title={i.name}
																	>
																		{i.name}
																	</span>
																	{indexStatus(p(), i)}
																	<span class="properties-dialog__table-size">
																		{formatBytes(i.sizeBytes)}
																	</span>
																</div>
																<div class="properties-dialog__index-meta">
																	{i.segmentCount}{" "}
																	{i.segmentCount === 1
																		? "segment"
																		: "segments"}
																	<Show when={filterNote(i.name)}>
																		{" · "}
																		{filterNote(i.name)}
																	</Show>
																</div>
															</div>
														)}
													</For>
												</div>
											</Show>
											<div class="properties-dialog__collection-footer properties-dialog__actions">
												<Show
													when={anyIndexDirty()}
													fallback={<span>All indexes up to date</span>}
												>
													<Button
														variant="primary"
														onClick={() => startTask("reindex")}
														disabled={busy()}
														title={
															busy()
																? (activeLabel() ?? undefined)
																: "Runs in the background with progress and cancel support"
														}
													>
														{hasActiveTask("reindex")
															? "Rebuilding… see Tasks"
															: "Rebuild indexes"}
													</Button>
												</Show>
											</div>
										</section>
									</div>

									<section class="properties-dialog__collection properties-dialog__collection--full">
										<div class="properties-dialog__collection-header">
											<div>
												<h3>Maintenance</h3>
												<p>
													Integrity checks and optimization — each runs in the
													background
												</p>
											</div>
											<FileEntryIcon type="database" />
										</div>
										<Show when={busy()}>
											<StatusMessage
												variant="info"
												class="status-message--inline"
											>
												{activeLabel()} Progress and results are in the{" "}
												<button
													type="button"
													class="link-button"
													onClick={openTasksTab}
												>
													Tasks tab
												</button>
												. It is safe to close this dialog.
											</StatusMessage>
										</Show>
										<Show when={pendingWorkLabel()}>
											{(label) => (
												<p class="properties-dialog__maintenance-note">
													{label()}
												</p>
											)}
										</Show>
										<div class="properties-dialog__collection-footer properties-dialog__actions">
											<Button
												onClick={() => startTask("verify")}
												disabled={busy()}
											>
												{hasActiveTask("verify") ? "Verifying…" : "Verify"}
											</Button>
											<Button
												onClick={() => startTask("verify-deep")}
												disabled={busy()}
												title="Reads every game record; may take a while on large databases"
											>
												{hasActiveTask("verify-deep")
													? "Deep verifying…"
													: "Verify (deep)"}
											</Button>
											<Button
												onClick={() => startTask("compact")}
												disabled={busy() || !canCompact()}
												title={
													busy()
														? undefined
														: canCompact()
															? undefined
															: "Available when updates are pending or indexes span many segments"
												}
											>
												{hasActiveTask("compact") ? "Compacting…" : "Compact"}
											</Button>
											<Button
												onClick={() => startTask("vacuum")}
												disabled={busy()}
											>
												{hasActiveTask("vacuum") ? "Vacuuming…" : "Vacuum"}
											</Button>
											<Show when={!p().formatCurrent}>
												<Button
													variant="primary"
													onClick={() => startTask("migrate")}
													disabled={busy()}
												>
													{hasActiveTask("migrate")
														? "Upgrading format…"
														: "Upgrade format"}
												</Button>
											</Show>
										</div>
									</section>
								</div>
							</Show>

							{/* Cache applies to both kinds; the section adapts its rows. */}
							<div class="properties-dialog__sections">
								<CacheSection
									path={p().path}
									isDatabase={p().entryType === "database"}
								/>
							</div>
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
