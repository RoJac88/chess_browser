import { For, Show } from "solid-js";
import type { FsEntry, PinnedFolderEntry } from "../commands";
import { EntryRow } from "./EntryRow";
import { EmptyState } from "./ui/EmptyState";
import "./EntryList.css";

interface EntryListProps {
	entries: FsEntry[];
	selectedIndex: number | null;
	activePath?: string | null;
	/** Pinned folders, already sorted: rendered as the top rows. */
	pinnedEntries?: PinnedFolderEntry[];
	/** Current explorer directory: a pin matching it gets the active indicator. */
	currentPath?: string | null;
	onPinnedActivate?: (entry: PinnedFolderEntry) => void;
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
			<Show when={(props.pinnedEntries ?? []).length > 0}>
				<div class="entry-list__pinned">
					<For each={props.pinnedEntries ?? []}>
						{(pin) => (
							<EntryRow
								entry={pin}
								pinned
								selected={false}
								active={pin.path === props.currentPath}
								unavailable={pin.status !== "available"}
								unavailableReason={pin.error}
								dragOver={props.dragOverPath === pin.path}
								dragging={props.draggingPath === pin.path}
								onSelect={() => {}}
								onActivate={() => props.onPinnedActivate?.(pin)}
								onOpenInWindow={undefined}
								onContextMenu={(e: MouseEvent) => props.onContextMenu?.(pin, e)}
								onDragStart={props.onDragStart}
								onDragEnd={props.onDragEnd}
								onDragOver={props.onDragOver}
								onDragEnter={props.onDragEnter}
								onDragLeave={props.onDragLeave}
								onDrop={props.onDrop}
							/>
						)}
					</For>
				</div>
				<div class="entry-list__pinned-separator" aria-hidden="true" />
			</Show>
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
