import { For, Show } from "solid-js";
import type { DeepChecks, ImportedFileInfo } from "../../dto";
import { formatBytes } from "../../utils";
import { FileEntryIcon } from "../FileEntryIcon";
import { Skeleton } from "../ui/Skeleton";
import { StatusIcon } from "../ui/StatusIcon";

export function PropertiesImportedFiles(props: {
	importedFiles: ImportedFileInfo[];
	deep: DeepChecks | null;
}) {
	const sourceStat = (fileHash: string) =>
		props.deep?.sources.find((stat) => stat.fileHash === fileHash);

	const importedRowExists = (file: ImportedFileInfo): boolean | null =>
		sourceStat(file.fileHash)?.exists ?? file.exists;

	const importedRowSize = (file: ImportedFileInfo): number | null =>
		sourceStat(file.fileHash)?.sizeBytes ?? file.sizeBytes;

	const importedSizeLabel = (file: ImportedFileInfo): string | null => {
		const exists = importedRowExists(file);
		if (exists === null) return null;
		if (!exists) return "missing";
		const size = importedRowSize(file);
		return size !== null ? formatBytes(size) : "";
	};

	const statModified = (fileHash: string): boolean =>
		sourceStat(fileHash)?.modifiedSinceImport === true;

	const importedFileStatus = (file: ImportedFileInfo) => {
		const presence = file.presence;
		if (!presence || presence.expected === null) return null;
		if (presence.restorable === 0 && presence.missing === 0)
			return { kind: "success" as const };
		return { kind: "warning" as const };
	};

	const importedFileStatusDetail = (file: ImportedFileInfo) => {
		const presence = file.presence;
		if (!presence || presence.expected === null) {
			return "Presence not tracked — reimport this file to start tracking its games";
		}
		const expected = presence.expected;
		if (presence.restorable === 0 && presence.missing === 0) {
			return `All ${expected.toLocaleString()} ${expected === 1 ? "game" : "games"} present`;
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

	return (
		<section class="properties-dialog__collection">
			<div class="properties-dialog__collection-header">
				<div>
					<h3>Imported files</h3>
					<p>PGN sources used to build this database</p>
				</div>
				<FileEntryIcon type="pgn_file" />
			</div>
			<div class="properties-dialog__table">
				<For each={props.importedFiles}>
					{(f) => {
						const status = () => importedFileStatus(f);
						return (
							<div class="properties-dialog__table-row">
								<span class="properties-dialog__table-name" title={f.path}>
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
				{props.importedFiles.length.toLocaleString()}{" "}
				{props.importedFiles.length === 1 ? "file" : "files"}
			</div>
		</section>
	);
}
