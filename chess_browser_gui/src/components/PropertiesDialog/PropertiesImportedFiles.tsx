import { For, Show } from "solid-js";
import type { ImportedFileInfo } from "../../commands";
import { sourceEntryType } from "../../lib/path";
import { pluralize } from "../../utils";
import { FileEntryIcon } from "../FileEntryIcon";
import { StatusIcon } from "../ui/StatusIcon";
import { presenceVerdict } from "./importedFileStatus";

export function PropertiesImportedFiles(props: {
	importedFiles: ImportedFileInfo[];
}) {
	return (
		<section class="properties-dialog__collection">
			<div
				class="properties-dialog__collection-header"
				data-entry-type="pgn_file"
			>
				<div>
					<h3>Imported files</h3>
					<p>Sources used to build this database</p>
				</div>
				<FileEntryIcon type="pgn_file" />
			</div>
			<div class="properties-dialog__table">
				<For each={props.importedFiles}>
					{(f) => {
						const verdict = () => presenceVerdict(f.presence);
						const tracked = () => {
							const v = verdict();
							return v.kind === "neutral" ? undefined : v;
						};
						return (
							<div class="properties-dialog__table-row">
								<span class="properties-dialog__table-name" title={f.path}>
									<span
										class="properties-dialog__table-icon"
										data-entry-type={sourceEntryType(f.path)}
									>
										<FileEntryIcon type={sourceEntryType(f.path)} />
									</span>
									<span>{f.name}</span>
								</span>
								<span
									class="properties-dialog__table-status"
									title={verdict().tooltip}
								>
									<Show
										when={tracked()}
										fallback={
											<span class="properties-dialog__badge properties-dialog__badge--neutral">
												not tracked
											</span>
										}
									>
										{(v) => (
											<span
												class={`properties-dialog__badge properties-dialog__badge--${v().kind}`}
											>
												<StatusIcon kind={v().kind} />
												{v().label}
											</span>
										)}
									</Show>
								</span>
							</div>
						);
					}}
				</For>
			</div>
			<div class="properties-dialog__collection-footer">
				{props.importedFiles.length.toLocaleString()}{" "}
				{pluralize(props.importedFiles.length, "file")}
			</div>
		</section>
	);
}
