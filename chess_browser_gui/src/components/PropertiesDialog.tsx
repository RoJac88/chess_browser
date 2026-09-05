import { Slider } from "@kobalte/core/slider";
import { createSignal, For, onMount, Show } from "solid-js";
import { useAction, useDispatch } from "../actions";
import {
	createMaintenanceTask,
	extractError,
	getCompressionLevel,
	getDbDeepProperties,
	getFileProperties,
	type MaintenanceTaskKind,
	setCompressionLevel,
	type Task,
} from "../commands";
import { useTauriEvent } from "../lib/composables";
import { showError } from "../notify";
import { isActiveStatus, openTasksTab, useTasks } from "../stores/tasksStore";
import type {
	DeepChecks,
	FileProperties,
	FileSizeEntry,
	ImportedFileInfo,
} from "../types";
import { formatBytes } from "../utils";
import { CacheSection } from "./CacheSection";
import { FileEntryIcon } from "./FileEntryIcon";
import { StorageBreakdown } from "./StorageBreakdown";
import { Button } from "./ui/Button";
import { DialogFooter } from "./ui/DialogFooter";
import { Modal } from "./ui/Modal";
import { Skeleton, SkeletonText } from "./ui/Skeleton";
import { StatusIcon } from "./ui/StatusIcon";
import { StatusMessage } from "./ui/StatusMessage";
import "./ui/Slider.css";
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
	 * Per-database default compression level for imports. `null` = not
	 * customized (the built-in default of 3 applies). Unknown while loading.
	 */
	const [storedLevel, setStoredLevel] = createSignal<number | null | undefined>(
		undefined,
	);
	const [levelSaving, setLevelSaving] = createSignal(false);
	/** The level the slider shows: the stored default, else the built-in 3. */
	const sliderLevel = () => storedLevel() ?? 3;
	/**
	 * Deferred heavy checks (exact compression stats, structural integrity,
	 * source-file stats). Null while they run — the instant snapshot renders
	 * without them.
	 */
	const [deep, setDeep] = createSignal<DeepChecks | null>(null);
	let deepGeneration = 0;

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
	 * Deferred heavy checks; fills in the Storage compression bar and the
	 * integrity warning once the scans complete. Per-source file stats
	 * (existence, size, modification) land with them.
	 */
	const loadDeep = () => {
		const generation = ++deepGeneration;
		getDbDeepProperties(props.path)
			.then((checks) => {
				if (generation !== deepGeneration) return;
				setDeep(checks);
			})
			.catch(() => {
				if (generation !== deepGeneration) return;
				setDeep({ compression: null, integrityProblems: [], sources: [] });
			});
	};

	const refresh = async () => {
		try {
			const properties = await getFileProperties(props.path);
			setData(properties);
			// Deferred work for databases: heavy checks, refreshed after any
			// task finishes. Per-source game presence is ledger-derived and
			// arrives with the instant snapshot already.
			if (properties.entryType === "database") {
				loadDeep();
				getCompressionLevel(props.path)
					.then((level) => setStoredLevel(level))
					.catch(() => setStoredLevel(null));
			}
		} catch (e) {
			return setError(extractError(e).message);
		}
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

	/** Persists the slider position; rolls back visually on failure. */
	const changeCompressionLevel = (level: number) => {
		const previous = storedLevel() ?? null;
		setStoredLevel(level);
		setLevelSaving(true);
		setCompressionLevel(props.path, level)
			.then((effective) => setStoredLevel(effective))
			.catch((e) => {
				setStoredLevel(previous);
				showError(
					"Could not change compression level",
					extractError(e).message,
				);
			})
			.finally(() => setLevelSaving(false));
	};

	/** Clears the stored default so the built-in level applies again. */
	const resetCompressionLevel = () => {
		setStoredLevel(null);
		setLevelSaving(true);
		setCompressionLevel(props.path, null)
			.then((level) => setStoredLevel(level))
			.catch((e) => {
				setStoredLevel(3);
				showError("Could not reset compression level", extractError(e).message);
			})
			.finally(() => setLevelSaving(false));
	};

	/** Compression stats for the Storage section, once the deep check lands. */
	const deepCompression = () => {
		const compression = deep()?.compression;
		return compression && compression.records > 0 ? compression : null;
	};

	/**
	 * Instant dialog header: the path's basename, shown before the snapshot
	 * arrives (refined to the backend display name once it does).
	 */
	const headerName = () => {
		const fallback = props.path.split(/[\\/]/).pop() ?? props.path;
		return data()?.name ?? fallback;
	};

	/** Deep-check stat of one source file, keyed by its import-time hash. */
	const sourceStat = (fileHash: string) =>
		deep()?.sources.find((stat) => stat.fileHash === fileHash);

	/**
	 * Tri-state per-row existence: the deferred deep stat wins once it
	 * arrives; until then the quick snapshot's value (null = not checked).
	 */
	const importedRowExists = (file: ImportedFileInfo): boolean | null =>
		sourceStat(file.fileHash)?.exists ?? file.exists;

	const importedRowSize = (file: ImportedFileInfo): number | null =>
		sourceStat(file.fileHash)?.sizeBytes ?? file.sizeBytes;

	/** Size-cell text; null while existence is unknown (skeleton instead). */
	const importedSizeLabel = (file: ImportedFileInfo): string | null => {
		const exists = importedRowExists(file);
		if (exists === null) return null;
		if (!exists) return "missing";
		const size = importedRowSize(file);
		return size !== null ? formatBytes(size) : "";
	};

	const statModified = (fileHash: string): boolean =>
		sourceStat(fileHash)?.modifiedSinceImport === true;

	/**
	 * Status icon for one imported file, from its ledger presence: success
	 * when every contributed game is still live, warning when a reimport
	 * would restore/re-add something. Null when the file is untracked
	 * (registered before attribution existed) and the row falls back to a
	 * neutral badge.
	 */
	const importedFileStatus = (file: ImportedFileInfo) => {
		const presence = file.presence;
		if (!presence || presence.expected === null) return null;
		if (presence.restorable === 0 && presence.missing === 0) {
			return { kind: "success" as const };
		}
		return { kind: "warning" as const };
	};

	/** Tooltip for the badge: the counts behind "OK" / "missing games". */
	const importedFileStatusDetail = (file: ImportedFileInfo) => {
		const presence = file.presence;
		if (!presence || presence.expected === null) {
			return "Presence not tracked — reimport this file to start tracking its games";
		}
		const expected = presence.expected;
		if (presence.restorable === 0 && presence.missing === 0) {
			return `All ${expected.toLocaleString()} ${
				expected === 1 ? "game" : "games"
			} present`;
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
		return `${presence.live.toLocaleString()}/${expected.toLocaleString()} present · ${parts} — reimport to restore`;
	};

	const typeLabel = () => {
		const type = data()?.entryType;
		if (type === "database") return "Chess Browser Database";
		if (type === "chessbase") return "Chessbase cbh Database";
		return "PGN file";
	};

	/** Full path of one associated file, derived from the `.cbh`'s path. */
	const associatedPath = (f: FileSizeEntry) =>
		props.path.replace(/[^/\\]+$/, "") + f.name;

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
				<span class="properties-dialog__badge properties-dialog__badge--warning">
					Needs rebuild
				</span>
			);
		}
		if (p.pendingEdits > 0) {
			return (
				<span class="properties-dialog__badge properties-dialog__badge--warning">
					Updates pending
				</span>
			);
		}
		return (
			<span class="properties-dialog__badge properties-dialog__badge--success">
				Up to date
			</span>
		);
	};

	const indexKindFor = (name: string): MaintenanceTaskKind =>
		name.toLowerCase().includes("mask") ? "build-mask" : "build-positions";

	const indexActionLabel = (i: FileProperties["indexes"][number]) => {
		const kind = indexKindFor(i.name);
		if (hasActiveTask(kind)) return "Building…";
		return i.dirty ? "Rebuild" : "Force rebuild";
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
					<Show
						when={data()}
						fallback={
							<div class="properties-dialog__file-icon">
								<Skeleton class="properties-dialog__icon-skeleton" />
							</div>
						}
					>
						{(p) => (
							<div class="properties-dialog__file-icon">
								<FileEntryIcon type={p().entryType} />
							</div>
						)}
					</Show>
					<div>
						<h2 class="dialog__title">Properties</h2>
						<p class="properties-dialog__subtitle">{headerName()}</p>
					</div>
				</div>
				<Show when={error()}>
					<StatusMessage variant="danger" class="status-message--inline">
						{error()}
					</StatusMessage>
				</Show>
				<Show when={!error()}>
					<Show when={data()} fallback={<PropertiesDialogSkeleton />}>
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
													class="properties-dialog__badge properties-dialog__badge--warning"
													title="Soft-deleted games; purge removes them permanently"
												>
													{p().deletedGames.toLocaleString()} deleted
												</span>
											</Show>
										</span>
									</div>
									<Show when={p().formatVersion !== null}>
										<div class="properties-dialog__row">
											<span class="properties-dialog__row-label">Format</span>
											<span class="properties-dialog__row-value">
												v{p().formatVersion}{" "}
												<Show
													when={p().entryType === "database"}
													fallback={
														<span
															class="properties-dialog__badge properties-dialog__badge--warning"
															title="ChessBase databases cannot be modified"
														>
															read only
														</span>
													}
												>
													<Show
														when={p().formatCurrent}
														fallback={
															<span class="properties-dialog__badge properties-dialog__badge--warning">
																Migration available below
															</span>
														}
													>
														<span class="properties-dialog__badge properties-dialog__badge--success">
															Current
														</span>
													</Show>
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
										<span class="properties-dialog__row-label">
											Size on disk
										</span>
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
									<Show when={deep()}>
										{(d) => (
											<Show when={d().integrityProblems.length > 0}>
												<StatusMessage
													variant="danger"
													class="status-message--inline"
												>
													Integrity problems detected:{" "}
													{d()
														.integrityProblems.map(
															(problem) =>
																`${problem.file}: ${problem.problem}`,
														)
														.join("; ")}
												</StatusMessage>
											</Show>
										)}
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
														compression={deepCompression()}
													/>
													<Show when={deep() === null}>
														<Skeleton
															class="properties-dialog__deep-skeleton"
															title="Measuring compression — scans every game record"
														/>
													</Show>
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
															const status = () => importedFileStatus(f);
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
																		title={importedFileStatusDetail(f)}
																	>
																		<Show when={statModified(f.fileHash)}>
																			<span
																				class="properties-dialog__badge properties-dialog__badge--warning"
																				title="This file changed on disk after it was imported"
																			>
																				modified
																			</span>
																		</Show>
																		<Show
																			when={status()}
																			fallback={
																				<span
																					class="properties-dialog__badge properties-dialog__badge--neutral"
																					title="Presence not tracked"
																				>
																					not tracked
																				</span>
																			}
																		>
																			{(s) => (
																				<span
																					class={`properties-dialog__badge properties-dialog__badge--${s().kind}`}
																				>
																					<StatusIcon kind={s().kind} />
																				</span>
																			)}
																		</Show>
																	</span>
																	<span class="properties-dialog__table-size">
																		<Show
																			when={importedSizeLabel(f) !== null}
																			fallback={
																				<Skeleton class="properties-dialog__size-skeleton" />
																			}
																		>
																			{importedSizeLabel(f)}
																		</Show>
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
															{(i) => {
																const kind = () => indexKindFor(i.name);
																return (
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
																			<Button
																				onClick={() => startTask(kind())}
																				disabled={busy()}
																				title={
																					busy()
																						? (activeLabel() ?? undefined)
																						: i.dirty
																							? `Rebuild the ${i.name} index from scratch`
																							: `Rebuild the ${i.name} index even though it appears up to date`
																				}
																			>
																				{indexActionLabel(i)}
																			</Button>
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
																);
															}}
														</For>
													</div>
												</Show>
												<div class="properties-dialog__collection-footer properties-dialog__actions">
													<Show
														when={anyIndexDirty()}
														fallback={
															<>
																<span>All indexes up to date</span>
																<Button
																	onClick={() => startTask("build-indexes")}
																	disabled={busy()}
																	title={
																		busy()
																			? (activeLabel() ?? undefined)
																			: "Rebuilds both indexes from scratch even though they appear up to date — use when book totals look wrong"
																	}
																>
																	{hasActiveTask("build-indexes")
																		? "Building… see Tasks"
																		: "Force rebuild indexes"}
																</Button>
															</>
														}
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

										<Show when={p().entryType === "database"}>
											<section class="properties-dialog__collection properties-dialog__collection--full">
												<div class="properties-dialog__collection-header">
													<div>
														<h3>Import defaults</h3>
														<p>
															Applied to games imported into this database after
															this change
														</p>
													</div>
													<FileEntryIcon type="database" />
												</div>
												<Show
													when={storedLevel() !== undefined}
													fallback={
														<div class="properties-dialog__collection-body">
															<Skeleton class="properties-dialog__deep-skeleton" />
														</div>
													}
												>
													<div class="properties-dialog__compression">
														<div class="properties-dialog__compression-extremes">
															<span>fast · larger files</span>
															<span>smaller files · slower</span>
														</div>
														<Slider
															class="ui-slider"
															minValue={1}
															maxValue={22}
															step={1}
															value={[sliderLevel()]}
															disabled={levelSaving()}
															onChange={(v) => setStoredLevel(v[0])}
															onChangeEnd={(v) => changeCompressionLevel(v[0])}
															getValueLabel={(params) =>
																`level ${params.values[0]}`
															}
															aria-label="Default compression level for imports"
														>
															<Slider.Track class="ui-slider__track">
																<Slider.Fill class="ui-slider__fill" />
																<Slider.Thumb class="ui-slider__thumb" />
															</Slider.Track>
														</Slider>
														<div class="properties-dialog__compression-ticks">
															<For each={[1, 3, 19]}>
																{(preset) => (
																	<span
																		class="properties-dialog__compression-tick"
																		style={{
																			left: `${((preset - 1) / 21) * 100}%`,
																		}}
																	>
																		{preset}
																	</span>
																)}
															</For>
														</div>
														<div class="properties-dialog__compression-extremes">
															<span>level 1</span>
															<span>level 22</span>
														</div>
													</div>
												</Show>
												<div class="properties-dialog__collection-footer properties-dialog__actions">
													<span>
														<Show
															when={storedLevel() !== null}
															fallback="Level 3 (built-in default) — not customized"
														>
															Level {sliderLevel()} — games imported later use
															this zstd level; existing records are never
															re-encoded
														</Show>
													</span>
													<Button
														onClick={() => resetCompressionLevel()}
														disabled={levelSaving() || storedLevel() === null}
														title="Clear the stored default so the built-in level (3) applies again"
													>
														Reset to default
													</Button>
												</div>
											</section>
										</Show>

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

								<Show when={p().entryType === "chessbase"}>
									<div class="properties-dialog__sections">
										<section class="properties-dialog__collection properties-dialog__collection--full">
											<div class="properties-dialog__collection-header">
												<div>
													<h3>Associated files</h3>
													<p>
														Files that make up this ChessBase database — the
														total above is their combined size
													</p>
												</div>
												<FileEntryIcon type="chessbase" />
											</div>
											<div class="properties-dialog__table">
												<For each={p().associatedFiles}>
													{(f) => (
														<div class="properties-dialog__table-row">
															<span
																class="properties-dialog__table-name"
																title={associatedPath(f)}
															>
																<FileEntryIcon type="chessbase" />
																<span>{f.name}</span>
															</span>
															<span class="properties-dialog__table-size">
																{formatBytes(f.sizeBytes)}
															</span>
														</div>
													)}
												</For>
											</div>
											<div class="properties-dialog__collection-footer">
												{p().associatedFiles.length.toLocaleString()}{" "}
												{p().associatedFiles.length === 1 ? "file" : "files"}
												{" · "}
												{formatBytes(
													p().associatedFiles.reduce(
														(total, f) => total + f.sizeBytes,
														0,
													),
												)}
												{" total"}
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

/**
 * Placeholder layout shown while the quick snapshot loads — mirrors the
 * real section structure (overview rows, a full-width collection and a
 * two-card split) so nothing jumps when the data lands.
 */
function PropertiesDialogSkeleton() {
	return (
		<>
			<div class="properties-dialog__overview">
				<For each={[0, 1, 2, 3, 4, 5]}>
					{() => (
						<div class="properties-dialog__row">
							<Skeleton class="properties-dialog__skeleton-label" />
							<Skeleton class="properties-dialog__skeleton-value" />
						</div>
					)}
				</For>
			</div>
			<div class="properties-dialog__sections">
				<div class="properties-dialog__collection properties-dialog__collection--full">
					<div class="properties-dialog__collection-header">
						<div>
							<Skeleton class="properties-dialog__skeleton-heading" />
							<Skeleton class="properties-dialog__skeleton-subheading" />
						</div>
					</div>
					<div class="properties-dialog__collection-body">
						<SkeletonText lines={4} />
					</div>
				</div>
				<div class="properties-dialog__split">
					<div class="properties-dialog__collection">
						<div class="properties-dialog__collection-header">
							<div>
								<Skeleton class="properties-dialog__skeleton-heading" />
								<Skeleton class="properties-dialog__skeleton-subheading" />
							</div>
						</div>
						<div class="properties-dialog__collection-body">
							<SkeletonText lines={3} />
						</div>
					</div>
					<div class="properties-dialog__collection">
						<div class="properties-dialog__collection-header">
							<div>
								<Skeleton class="properties-dialog__skeleton-heading" />
								<Skeleton class="properties-dialog__skeleton-subheading" />
							</div>
						</div>
						<div class="properties-dialog__collection-body">
							<SkeletonText lines={3} />
						</div>
					</div>
				</div>
			</div>
		</>
	);
}
