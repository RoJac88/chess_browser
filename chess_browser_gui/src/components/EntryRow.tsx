import { Button } from "@kobalte/core/button";
import { Show } from "solid-js";
import { FILE_MOVE_MIME, GAME_TRANSFER_MIME } from "../gameTransfer";
import type { FsEntry } from "../types";
import { FileEntryIcon } from "./FileEntryIcon";

interface EntryRowProps {
	entry: FsEntry;
	selected: boolean;
	active?: boolean;
	/** A background task is currently targeting this entry. */
	busy?: boolean;
	multiSelected?: boolean;
	dragOver?: boolean;
	dragging?: boolean;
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
		if (props.entry.entry_type === "pgn_file") {
			return e.dataTransfer?.types.includes(GAME_TRANSFER_MIME) ?? false;
		}
		return (
			props.entry.entry_type === "directory" &&
			(e.dataTransfer?.types.includes(FILE_MOVE_MIME) ?? false)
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

	const content = (
		<>
			<span class="list-row__icon">
				<FileEntryIcon type={props.entry.entry_type} />
			</span>
			<span class="list-row__name">{props.entry.name}</span>
			<Show when={props.busy}>
				<span
					class="list-row__busy"
					title="A background task is running on this database"
				/>
			</Show>
		</>
	);

	const common = {
		"data-entry-type": props.entry.entry_type,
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
