import { For } from "solid-js";
import type { FsEntry } from "../types";
import { EntryRow } from "./EntryRow";
import { EmptyState } from "./ui/EmptyState";
import "./EntryList.css";

interface EntryListProps {
	entries: FsEntry[];
	selectedIndex: number | null;
	activePath?: string | null;
	onSelect: (index: number) => void;
	onActivate: (entry: FsEntry) => void;
	onOpenInWindow?: (entry: FsEntry) => void;
	onClearSelection: () => void;
	onContextMenu?: (entry: FsEntry, e: MouseEvent) => void;
	onEmptyContextMenu?: (e: MouseEvent) => void;
	onMultiSelect?: (index: number) => void;
	onRangeSelect?: (index: number) => void;
	multiSelected?: (index: number) => boolean;
	onDragStart?: (entry: FsEntry, e: DragEvent) => void;
	onDragOver?: (entry: FsEntry, e: DragEvent) => void;
	onDragEnter?: (entry: FsEntry, e: DragEvent) => void;
	onDragLeave?: (entry: FsEntry, e: DragEvent) => void;
	onDrop?: (entry: FsEntry, e: DragEvent) => void;
	dragOverPath?: string | null;
	draggingPath?: string | null;
	onDragEnd?: (entry: FsEntry, e: DragEvent) => void;
	onContainerRef?: (element: HTMLDivElement) => void;
	/** Entries with an active background task. */
	busyPaths?: string[];
}

export function EntryList(props: EntryListProps) {
	const handleContainerClick = (e: MouseEvent) => {
		if (e.target === e.currentTarget) {
			props.onClearSelection();
		}
	};

	const handleContainerContextMenu = (e: MouseEvent) => {
		if (!(e.target as HTMLElement).closest(".list-row")) {
			props.onEmptyContextMenu?.(e);
		}
	};

	return (
		<div
			class="entry-list"
			ref={props.onContainerRef}
			// biome-ignore lint/a11y/noNoninteractiveTabindex: focusable list container so keyboard users can reach rows and open the context menu
			tabIndex={0}
			onClick={handleContainerClick}
			onContextMenu={handleContainerContextMenu}
		>
			<For each={props.entries}>
				{(entry, index) => (
					<EntryRow
						entry={entry}
						selected={props.selectedIndex === index()}
						active={entry.path === props.activePath}
						busy={props.busyPaths?.includes(entry.path) ?? false}
						multiSelected={props.multiSelected?.(index())}
						dragOver={props.dragOverPath === entry.path}
						dragging={props.draggingPath === entry.path}
						onSelect={() => props.onSelect(index())}
						onActivate={() => props.onActivate(entry)}
						onOpenInWindow={
							props.onOpenInWindow
								? () => props.onOpenInWindow!(entry)
								: undefined
						}
						onContextMenu={(e: MouseEvent) => props.onContextMenu?.(entry, e)}
						onMultiSelect={() => props.onMultiSelect?.(index())}
						onRangeSelect={() => props.onRangeSelect?.(index())}
						onDragStart={props.onDragStart}
						onDragEnd={props.onDragEnd}
						onDragOver={props.onDragOver}
						onDragEnter={props.onDragEnter}
						onDragLeave={props.onDragLeave}
						onDrop={props.onDrop}
					/>
				)}
			</For>
			{props.entries.length === 0 && (
				<EmptyState message="This directory is empty" />
			)}
		</div>
	);
}
