import { For } from "solid-js";
import type { FileSizeEntry } from "../../commands";
import { formatBytes } from "../../utils";
import { FileEntryIcon } from "../FileEntryIcon";

export function PropertiesAssociatedFiles(props: {
	associatedFiles: FileSizeEntry[];
	associatedPath: (f: FileSizeEntry) => string;
}) {
	return (
		<section class="properties-dialog__collection properties-dialog__collection--full">
			<div class="properties-dialog__collection-header">
				<div>
					<h3>Associated files</h3>
					<p>
						Files that make up this ChessBase database — the total above is
						their combined size
					</p>
				</div>
				<FileEntryIcon type="chessbase" />
			</div>
			<div class="properties-dialog__table">
				<For each={props.associatedFiles}>
					{(f) => (
						<div class="properties-dialog__table-row">
							<span
								class="properties-dialog__table-name"
								title={props.associatedPath(f)}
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
				{props.associatedFiles.length.toLocaleString()}{" "}
				{props.associatedFiles.length === 1 ? "file" : "files"} {" · "}
				{formatBytes(
					props.associatedFiles.reduce((total, f) => total + f.sizeBytes, 0),
				)}{" "}
				{" total"}
			</div>
		</section>
	);
}
