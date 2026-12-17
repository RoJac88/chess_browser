import { Button } from "@kobalte/core/button";
import { Show } from "solid-js";
import type { FsEntry } from "../commands";
import { FILE_MOVE_MIME, GAME_TRANSFER_MIME } from "../gameTransfer";
import { formatMtime } from "../lib/explorer";
import { toolbarIconSize } from "../uiPreferences";
import { formatBytes } from "../utils";
import { FileEntryIcon } from "./FileEntryIcon";
import { PinIcon } from "./icons";

interface EntryRowProps {
	entry: FsEntry;
	selected: boolean;
	active?: boolean;
	/** A background task is currently targeting this entry. */
	busy?: boolean;
	multiSelected?: boolean;
	dragOver?: boolean;
	dragging?: boolean;
	/** Rendered in the pinned top section: shows a pin glyph and a single
	 * click navigates instead of selecting. */
	pinned?: boolean;
	/** Dimmed error styling for missing or inaccessible pinned folders. */
	unavailable?: boolean;
	unavailableReason?: string | null;
	onSelect: () => void;
	onActivate: () => void;
	onOpenInWindow?: () => void;
	onContextMenu?: (e: MouseEvent) => void;
	onMultiSelect?: () => void;
	onRangeSelect?: () => void;
	onDragStart?: (entry: FsEntry, e: DragEvent) => void;
	onDragEnd?: (entry: FsEntry, e: DragEvent) => void;
	onDragOver?: (entry: FsEntry, e: DragEvent) => void;
	onDragEnter?: (entry: FsEntry, e: DragEvent) => void;
	onDragLeave?: (entry: FsEntry, e: DragEvent) => void;
	onDrop?: (entry: FsEntry, e: DragEvent) => void;
}

export function EntryRow(props: EntryRowProps) {
	const handleClick = (e: MouseEvent) => {
		// Pinned folders navigate on a single click.
		if (props.pinned) {
			if (!props.unavailable) props.onActivate();
			return;
		}
		if (e.ctrlKey || e.metaKey) {
			if (props.entry.entry_type !== "directory") props.onMultiSelect?.();
			return;
		}
		if (e.shiftKey) {
			if (props.entry.entry_type !== "directory") props.onRangeSelect?.();
			return;
		}
		props.onSelect();
		if (props.entry.entry_type !== "directory") props.onActivate();
	};

	const acceptsDrop = (e: DragEvent) => {
		if (props.entry.entry_type === "database") return true;
		// OS file drags carry no app MIME types — accept them for the same
		// targets that take game imports or file moves.
		const externalFiles = (e.dataTransfer?.files.length ?? 0) > 0;
		if (props.entry.entry_type === "pgn_file") {
			return (
				externalFiles ||
				(e.dataTransfer?.types.includes(GAME_TRANSFER_MIME) ?? false)
			);
		}
		return (
			props.entry.entry_type === "directory" &&
			(externalFiles ||
				(e.dataTransfer?.types.includes(FILE_MOVE_MIME) ?? false))
		);
	};

	const handleDragOver = (e: DragEvent) => {
		if (!acceptsDrop(e)) return;
		e.preventDefault();
		if (e.dataTransfer) {
			e.dataTransfer.dropEffect =
				props.entry.entry_type === "directory" ? "move" : "copy";
		}
		props.onDragOver?.(props.entry, e);
	};

	const handleDrop = (e: DragEvent) => {
		if (!acceptsDrop(e)) return;
		e.preventDefault();
		props.onDrop?.(props.entry, e);
	};

	const handleDoubleClick = () => {
		if (props.entry.entry_type === "directory") props.onActivate();
		else props.onOpenInWindow?.();
	};

	const sizeLabel = () => {
		const v = props.entry.size_bytes;
		if (v == null) return "—";
		return formatBytes(v);
	};

	const mtimeLabel = () => formatMtime(props.entry.modifiedMs);

	const rowTitle = () => {
		const parts = [props.entry.path];
		const size = props.entry.size_bytes;
		if (size != null) parts.push(formatBytes(size));
		const m = props.entry.modifiedMs;
		if (m != null) parts.push(formatMtime(m));
		if (props.unavailable && props.unavailableReason)
			parts.push(props.unavailableReason);
		return parts.join(" · ");
	};

	const content = (
		<>
			<span
				class="list-row__icon"
				classList={{ "list-row__icon--pinned": props.pinned }}
			>
				<Show when={props.pinned}>
					<span class="list-row__pin" title="Pinned folder">
						<PinIcon size={toolbarIconSize(12)} />
					</span>
				</Show>
				<FileEntryIcon type={props.entry.entry_type} />
			</span>
			<span class="list-row__name">{props.entry.name}</span>
			<Show when={props.busy}>
				<span
					class="list-row__busy"
					title="A background task is running on this database"
				/>
			</Show>
			<span class="list-row__meta">
				<span class="list-row__size" title={sizeLabel()}>
					{sizeLabel()}
				</span>
				<span class="list-row__mtime" title={mtimeLabel()}>
					{mtimeLabel()}
				</span>
			</span>
		</>
	);

	const title = rowTitle();

	const common = {
		title,
		"data-entry-type": props.entry.entry_type,
		"data-pinned": props.pinned ? "true" : undefined,
		onContextMenu: props.onContextMenu,
		onDragOver: handleDragOver,
		onDragEnter: props.onDragEnter
			? (e: DragEvent) => props.onDragEnter!(props.entry, e)
			: undefined,
		onDragLeave: props.onDragLeave
			? (e: DragEvent) => props.onDragLeave!(props.entry, e)
			: undefined,
		onDrop: handleDrop,
	};

	if (props.entry.entry_type === "pgn_file") {
		return (
			<div
				{...common}
				data-selected={props.selected ? "true" : undefined}
				data-active={props.active ? "true" : undefined}
				data-multi-selected={props.multiSelected ? "true" : undefined}
				data-drag-over={props.dragOver ? "true" : undefined}
				data-dragging={props.dragging ? "true" : undefined}
				onClick={handleClick}
				classList={{
					"list-row": true,
					"list-row--selected": props.selected,
					"list-row--active": props.active,
					"list-row--multi-selected": props.multiSelected,
					"list-row--drag-over": props.dragOver,
					"list-row--dragging": props.dragging,
					"list-row--unavailable": props.unavailable,
				}}
				draggable
				onDblClick={handleDoubleClick}
				onDragStart={(e: DragEvent) => props.onDragStart?.(props.entry, e)}
				onDragEnd={(e: DragEvent) => props.onDragEnd?.(props.entry, e)}
			>
				{content}
			</div>
		);
	}

	return (
		<Button
			{...common}
			data-selected={props.selected ? "true" : undefined}
			data-active={props.active ? "true" : undefined}
			data-multi-selected={props.multiSelected ? "true" : undefined}
			data-drag-over={props.dragOver ? "true" : undefined}
			data-dragging={props.dragging ? "true" : undefined}
			onClick={handleClick}
			classList={{
				"list-row": true,
				"list-row--selected": props.selected,
				"list-row--active": props.active,
				"list-row--multi-selected": props.multiSelected,
				"list-row--drag-over": props.dragOver,
				"list-row--dragging": props.dragging,
				"list-row--unavailable": props.unavailable,
			}}
			onDblClick={handleDoubleClick}
			draggable={
				props.entry.entry_type === "database" ||
				props.entry.entry_type === "directory"
			}
			onDragStart={(e: DragEvent) => props.onDragStart?.(props.entry, e)}
			onDragEnd={(e: DragEvent) => props.onDragEnd?.(props.entry, e)}
		>
			{content}
		</Button>
	);
}
