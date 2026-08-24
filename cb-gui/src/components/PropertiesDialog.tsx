import { createSignal, For, onMount, Show } from "solid-js";
import { useAction, useDispatch } from "../actions";
import {
	compactDatabase,
	extractError,
	getFileProperties,
	migrateDatabase,
	reindexDatabase,
	vacuumDatabase,
	verifyDatabase,
} from "../commands";
import { useTauriEvent } from "../lib/composables";
import { showSuccess } from "../notify";
import type { FileProperties, VerifyReport } from "../types";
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
	const [busy, setBusy] = createSignal<string | null>(null);
	const [actionError, setActionError] = createSignal<string | null>(null);
	const [notice, setNotice] = createSignal<string | null>(null);
	const [verifyResult, setVerifyResult] = createSignal<VerifyReport | null>(
		null,
	);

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
					showSuccess("Indexes rebuilt", `Rebuilt ${rebuilt.join(", ")}`);
				}
				await refresh();
			})
			.catch((e) => setRebuildError(extractError(e).message))
			.finally(() => {
				setRebuilding(false);
				setProgress(null);
			});
	};

	const withBusy = async (label: string, run: () => Promise<string | null>) => {
		setBusy(label);
		setActionError(null);
		setNotice(null);
		setVerifyResult(null);
		try {
			const message = await run();
			if (message) setNotice(message);
			await refresh();
		} catch (e) {
			setActionError(extractError(e).message);
		} finally {
			setBusy(null);
		}
	};

	const startMigrate = () =>
		withBusy("migrate", async () => {
			const result = await migrateDatabase(props.path);
			return result.migrated
				? `Migrated format v${result.fromVersion} to the current version.`
				: "Database is already at the current format.";
		});

	const startVerify = (deep: boolean) =>
		withBusy(deep ? "verify-deep" : "verify", async () => {
			const report = await verifyDatabase(props.path, deep);
			setVerifyResult(report);
			const broken = report.files.filter((f) => !f.ok);
			if (broken.length > 0) {
				setActionError(
					`${broken.length} file(s) failed verification — see details below.`,
				);
				return null;
			}
			return deep
				? `All checks passed (${report.recordsChecked.toLocaleString()} records decoded).`
				: "Structure checks passed.";
		});

	const startCompact = () =>
		withBusy("compact", async () => {
			const result = await compactDatabase(props.path);
			const merged = result.indexes.filter((i) => i.merged);
			if (merged.length === 0) return "Nothing to merge.";
			return `Merged ${merged
				.map((i) => `${i.name} (${i.segmentsBefore} → ${i.segmentsAfter})`)
				.join(", ")}.`;
		});

	const startVacuum = () =>
		withBusy("vacuum", async () => {
			const reclaimed = await vacuumDatabase(props.path);
			return `Reclaimed ${formatBytes(reclaimed)} from metadata.db.`;
		});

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

	const progressLabel = () => {
		const p = progress();
		if (!p || p.total === 0) return "Rebuilding…";
		return `Rebuilding… ${Math.min(p.done, p.total).toLocaleString()}/${p.total.toLocaleString()} games`;
	};

	const filterNote = (indexName: string) => {
		const coverage = data()?.filters.find((f) => f.index === indexName);
		if (!coverage || coverage.totalSegments === 0) return null;
		if (coverage.segmentsWithFilter === coverage.totalSegments) return null;
		return `${coverage.segmentsWithFilter}/${coverage.totalSegments} filtered`;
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
								<Show
									when={
										p().entryType === "database" && p().components.length > 0
									}
								>
									<div class="properties-dialog__row">
										<span class="properties-dialog__row-label">Components</span>
										<span class="properties-dialog__row-value">
											{p()
												.components.map(
													(component) =>
														`${component.name} v${component.version}`,
												)
												.join(" · ")}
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
								<Show when={p().storage.length > 0}>
									<div class="properties-dialog__row">
										<span class="properties-dialog__row-label">
											Storage breakdown
										</span>
										<span class="properties-dialog__row-value">
											{p()
												.storage.map(
													(entry) =>
														`${entry.name} ${formatBytes(entry.sizeBytes)}`,
												)
												.join(" · ")}
										</span>
									</div>
								</Show>
								<Show
									when={
										p().compression !== null &&
										p().compression!.records > 0 &&
										p().entryType === "database"
									}
								>
									<div class="properties-dialog__row">
										<span class="properties-dialog__row-label">
											Compression
										</span>
										<span class="properties-dialog__row-value">
											{p()!.compression!.compressedRecords.toLocaleString()}/
											{p()!.compression!.records.toLocaleString()} records ·{" "}
											{formatBytes(p()!.compression!.savedBytes)} saved (
											{p()!.compression!.ratioPercent}%)
										</span>
									</div>
								</Show>
								<Show
									when={p().entryType === "database" && p().pendingEdits > 0}
								>
									<div class="properties-dialog__row">
										<span class="properties-dialog__row-label">
											Pending updates
										</span>
										<span class="properties-dialog__row-value">
											{p().pendingEdits.toLocaleString()} edited game(s) will be
											re-indexed on the next board search
										</span>
									</div>
								</Show>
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
																<Show when={filterNote(i.name)}>
																	{" · "}
																	{filterNote(i.name)}
																</Show>
															</span>
															<Show
																when={i.dirty}
																fallback={
																	<Show
																		when={
																			p().pendingEdits > 0 &&
																			p().entryType === "database"
																		}
																		fallback={
																			<span class="properties-dialog__badge properties-dialog__badge--ok">
																				Up to date
																			</span>
																		}
																	>
																		<span class="properties-dialog__badge properties-dialog__badge--warn">
																			Updates pending
																		</span>
																	</Show>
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
												fallback={<span>All indexes up to date</span>}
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

									<section class="properties-dialog__collection">
										<div class="properties-dialog__collection-header">
											<div>
												<h3>Maintenance</h3>
												<p>Integrity checks and optimization</p>
											</div>
											<FileEntryIcon type="database" />
										</div>
										<Show when={actionError()}>
											<StatusMessage
												variant="danger"
												class="status-message--inline"
											>
												{actionError()}
											</StatusMessage>
										</Show>
										<Show when={notice()}>
											<StatusMessage
												variant="success"
												class="status-message--inline"
											>
												{notice()}
											</StatusMessage>
										</Show>
										<Show when={verifyResult()}>
											{(vr) => (
												<Show when={vr().files.some((f) => !f.ok)}>
													<div class="properties-dialog__table">
														<For each={vr().files.filter((f) => !f.ok)}>
															{(file) => (
																<div class="properties-dialog__table-row">
																	<span class="properties-dialog__table-name">
																		{file.path}
																	</span>
																	<span class="properties-dialog__table-size">
																		{file.problem ?? "failed"}
																	</span>
																</div>
															)}
														</For>
													</div>
												</Show>
											)}
										</Show>
										<div class="properties-dialog__index-footer">
											<Button
												onClick={() => void startVerify(false)}
												disabled={busy() !== null}
											>
												{busy() === "verify" ? "Verifying…" : "Verify"}
											</Button>
											<Button
												onClick={() => void startVerify(true)}
												disabled={busy() !== null}
												title="Reads every game record; may take a while on large databases"
											>
												{busy() === "verify-deep"
													? "Deep verifying…"
													: "Verify (deep)"}
											</Button>
											<Button
												onClick={() => void startCompact()}
												disabled={busy() !== null || !canCompact()}
												title={
													canCompact()
														? undefined
														: "Available when updates are pending or indexes span many segments"
												}
											>
												{busy() === "compact" ? "Compacting…" : "Compact"}
											</Button>
											<Button
												onClick={() => void startVacuum()}
												disabled={busy() !== null}
											>
												{busy() === "vacuum" ? "Vacuuming…" : "Vacuum"}
											</Button>
											<Show when={!p().formatCurrent}>
												<Button
													variant="primary"
													onClick={() => void startMigrate()}
													disabled={busy() !== null}
												>
													{busy() === "migrate"
														? "Upgrading format…"
														: "Upgrade format"}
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
