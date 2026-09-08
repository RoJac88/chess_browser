import { createSignal, For, onMount, Show } from "solid-js";
import { useAction, useDispatch } from "../actions";
import { events } from "../bindings";
import type { DeepChecks, FileProperties, FileSizeEntry } from "../commands";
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
import { CacheSection } from "./CacheSection";
import { FileEntryIcon } from "./FileEntryIcon";
import { Button } from "./ui/Button";
import { DialogFooter } from "./ui/DialogFooter";
import { Modal } from "./ui/Modal";
import { Skeleton, SkeletonText } from "./ui/Skeleton";
import { StatusMessage } from "./ui/StatusMessage";
import "./ui/Slider.css";
import "./PropertiesDialog.css";
import { PropertiesAssociatedFiles } from "./PropertiesDialog/PropertiesAssociatedFiles";
import { PropertiesCompression } from "./PropertiesDialog/PropertiesCompression";
import { PropertiesImportedFiles } from "./PropertiesDialog/PropertiesImportedFiles";
import { PropertiesIndexes } from "./PropertiesDialog/PropertiesIndexes";
import { PropertiesMaintenance } from "./PropertiesDialog/PropertiesMaintenance";
import { PropertiesOverview } from "./PropertiesDialog/PropertiesOverview";
import { PropertiesStorageSection } from "./PropertiesDialog/PropertiesStorage";

interface PropertiesDialogProps {
	path: string;
	onClose: () => void;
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
	useTauriEvent(events.taskUpdated, maybeRefresh);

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

	/** Full path of one associated file, derived from the `.cbh`'s path. */
	const associatedPath = (f: FileSizeEntry) =>
		props.path.replace(/[^/\\]+$/, "") + f.name;

	const hasPendingWork = () =>
		(data()?.pendingEdits ?? 0) > 0 || (data()?.tombstones ?? 0) > 0;

	const segmentBudgetReached = () =>
		data()?.indexes.some((i) => i.segmentCount >= 8) ?? false;

	const canCompact = () => hasPendingWork() || segmentBudgetReached();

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
							<div
								class="properties-dialog__file-icon"
								data-entry-type={p().entryType}
							>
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
								<PropertiesOverview p={p()} />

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
										<PropertiesStorageSection
											p={p()}
											deep={deep()}
											deepCompression={deepCompression()}
										/>

										<div class="properties-dialog__split">
											<PropertiesImportedFiles
												importedFiles={p().importedFiles}
											/>

											<PropertiesIndexes
												p={p()}
												busy={busy()}
												activeLabel={activeLabel()}
												hasActiveTask={hasActiveTask}
												startTask={startTask}
											/>
										</div>

										<Show when={p().entryType === "database"}>
											<PropertiesCompression
												storedLevel={storedLevel()}
												sliderLevel={sliderLevel()}
												levelSaving={levelSaving()}
												setStoredLevel={setStoredLevel}
												changeCompressionLevel={changeCompressionLevel}
												resetCompressionLevel={resetCompressionLevel}
											/>
										</Show>

										<PropertiesMaintenance
											p={p()}
											busy={busy()}
											activeLabel={activeLabel()}
											hasActiveTask={hasActiveTask}
											startTask={startTask}
											pendingWorkLabel={pendingWorkLabel()}
											canCompact={canCompact()}
										/>
									</div>
								</Show>

								<Show when={p().entryType === "chessbase"}>
									<div class="properties-dialog__sections">
										<PropertiesAssociatedFiles
											associatedFiles={p().associatedFiles}
											associatedPath={associatedPath}
										/>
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
