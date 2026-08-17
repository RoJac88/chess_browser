import type { FsEntry } from "../types";
import { FileEntryIcon } from "./FileEntryIcon";
import { ListRow } from "./ui/ListRow";

interface EntryRowProps {
	entry: FsEntry;
	selected: boolean;
	active?: boolean;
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
			if (
				props.entry.entry_type === "database" ||
				props.entry.entry_type === "pgn_file"
			) {
				props.onMultiSelect?.();
			}
			return;
		}
		if (e.shiftKey) {
			if (
				props.entry.entry_type === "database" ||
				props.entry.entry_type === "pgn_file"
			) {
				props.onRangeSelect?.();
			}
			return;
		}
		props.onSelect();
		if (
			props.entry.entry_type === "database" ||
			props.entry.entry_type === "pgn_file"
		) {
			props.onActivate();
		}
	};

	const handleDragOver = (e: DragEvent) => {
		if (props.entry.entry_type === "database") {
			e.preventDefault();
			e.dataTransfer!.dropEffect = "copy";
			props.onDragOver?.(props.entry, e);
		}
	};

	const handleDrop = (e: DragEvent) => {
		if (props.entry.entry_type === "database") {
			e.preventDefault();
			props.onDrop?.(props.entry, e);
		}
	};

	const common = {
		dataEntryType: props.entry.entry_type,
		leading: <FileEntryIcon type={props.entry.entry_type} />,
		name: props.entry.name,
		onClick: handleClick,
		onDblClick:
			props.entry.entry_type === "database"
				? () => props.onOpenInWindow?.()
				: props.onActivate,
		onContextMenu: props.onContextMenu,
		onDragOver: handleDragOver,
		onDragEnter: props.onDragEnter
			? (e: DragEvent) => props.onDragEnter!(props.entry, e)
			: undefined,
		onDragLeave: props.onDragLeave
			? (e: DragEvent) => props.onDragLeave!(props.entry, e)
			: undefined,
		onDrop: handleDrop,
		onDragStart:
			props.entry.entry_type === "database"
				? (e: DragEvent) => props.onDragStart?.(props.entry, e)
				: undefined,
		onDragEnd:
			props.entry.entry_type === "database"
				? (e: DragEvent) => props.onDragEnd?.(props.entry, e)
				: undefined,
	};

	if (props.entry.entry_type === "pgn_file") {
		return (
			<ListRow
				{...common}
				selected={props.selected}
				active={props.active}
				multiSelected={props.multiSelected}
				dragOver={props.dragOver}
				dragging={props.dragging}
				element="div"
				draggable
				onDblClick={() => props.onOpenInWindow?.()}
				onDragStart={(e: DragEvent) => props.onDragStart?.(props.entry, e)}
				onDragEnd={(e: DragEvent) => props.onDragEnd?.(props.entry, e)}
			/>
		);
	}

	return (
		<ListRow
			{...common}
			selected={props.selected}
			active={props.active}
			multiSelected={props.multiSelected}
			dragOver={props.dragOver}
			dragging={props.dragging}
			draggable={props.entry.entry_type === "database"}
		/>
	);
}
