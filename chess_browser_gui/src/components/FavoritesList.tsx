import { For, Show } from "solid-js";
import { useDispatch } from "../actions";
import type { FavoriteEntry } from "../types";
import { FileEntryIcon } from "./FileEntryIcon";
import { ErrorIcon, StarIcon } from "./icons";
import { EmptyState } from "./ui/EmptyState";
import { ListRow } from "./ui/ListRow";
import "./FavoritesList.css";

interface FavoritesListProps {
	favorites: FavoriteEntry[];
	selectedPath?: string | null;
	activePath?: string | null;
	dragOverPath?: string | null;
	onActivate: (entry: FavoriteEntry) => void;
	onOpenInWindow?: (entry: FavoriteEntry) => void;
	onContextMenu: (entry: FavoriteEntry, e: MouseEvent) => void;
	onDragOver?: (entry: FavoriteEntry, e: DragEvent) => void;
	onDragEnter?: (entry: FavoriteEntry, e: DragEvent) => void;
	onDragLeave?: (entry: FavoriteEntry, e: DragEvent) => void;
	onDrop?: (entry: FavoriteEntry, e: DragEvent) => void;
	onDragStart?: (entry: FavoriteEntry, e: DragEvent) => void;
	onDragEnd?: (entry: FavoriteEntry, e: DragEvent) => void;
	draggingPath?: string | null;
	onContainerRef?: (element: HTMLDivElement) => void;
}

export function FavoritesList(props: FavoritesListProps) {
	const dispatch = useDispatch();
	const handleDragOver = (entry: FavoriteEntry, e: DragEvent) => {
		if (entry.entry_type === "database") {
			e.preventDefault();
			e.dataTransfer!.dropEffect = "copy";
			props.onDragOver?.(entry, e);
		}
	};

	const handleDrop = (entry: FavoriteEntry, e: DragEvent) => {
		if (entry.entry_type === "database") {
			e.preventDefault();
			props.onDrop?.(entry, e);
		}
	};

	return (
		<div
			class="favorites-list"
			ref={props.onContainerRef}
			// biome-ignore lint/a11y/noNoninteractiveTabindex: focusable list container so keyboard users can reach favorites
			tabIndex={0}
		>
			<div class="favorites-list__header">
				<StarIcon size={12} /> Favorites
			</div>
			<For each={props.favorites}>
				{(entry) => {
					const row = (
						<ListRow
							dataEntryType={entry.entry_type}
							selected={entry.path === props.selectedPath}
							active={entry.path === props.activePath}
							dragOver={props.dragOverPath === entry.path}
							dragging={props.draggingPath === entry.path}
							unavailable={entry.status !== "available"}
							leading={<FileEntryIcon type={entry.entry_type} />}
							trailing={
								<Show when={entry.status !== "available"}>
									<span
										role="img"
										class="favorites-list__warning"
										title={entry.error ?? "Favorite is unavailable"}
										aria-label={entry.error ?? "Favorite is unavailable"}
									>
										<ErrorIcon size={12} />
									</span>
								</Show>
							}
							name={entry.name}
							onClick={() => dispatch("explorer.activate", entry)}
							onDblClick={
								entry.entry_type === "database" ||
								entry.entry_type === "pgn_file"
									? () => dispatch("explorer.open-new-window", entry)
									: undefined
							}
							onContextMenu={(e) => props.onContextMenu(entry, e)}
							draggable={entry.entry_type === "database"}
							onDragStart={
								entry.entry_type === "database"
									? (e) => props.onDragStart?.(entry, e)
									: undefined
							}
							onDragEnd={
								entry.entry_type === "database"
									? (e) => props.onDragEnd?.(entry, e)
									: undefined
							}
						/>
					);

					if (entry.entry_type === "database") {
						return (
							<div
								class="favorites-list__drop-wrapper"
								onDragOver={(e: DragEvent) => handleDragOver(entry, e)}
								onDragEnter={
									props.onDragEnter
										? (e: DragEvent) => {
												props.onDragEnter!(entry, e);
											}
										: undefined
								}
								onDragLeave={
									props.onDragLeave
										? (e: DragEvent) => {
												props.onDragLeave!(entry, e);
											}
										: undefined
								}
								onDrop={(e: DragEvent) => handleDrop(entry, e)}
							>
								{row}
							</div>
						);
					}

					return row;
				}}
			</For>
			<Show when={props.favorites.length === 0}>
				<EmptyState variant="padded" message="No favorites" />
			</Show>
		</div>
	);
}
