import { Show } from "solid-js";
import type { ActionId } from "../../actions";
import type { FsEntry } from "../../commands";
import {
	DatabaseIcon,
	DeleteIcon,
	EditIcon,
	EraserIcon,
	ExternalLinkIcon,
	InfoIcon,
	PinIcon,
	StarIcon,
} from "../icons";
import { ContextMenu } from "../ui/ContextMenu";

function favoriteLabel(
	targets: FsEntry[],
	isFavorite: (path: string) => boolean,
): string {
	if (targets.length <= 1) {
		return isFavorite(targets[0]?.path)
			? "Remove from favorites"
			: "Add to favorites";
	}
	const favCount = targets.filter((e) => isFavorite(e.path)).length;
	const nonFavCount = targets.length - favCount;
	if (favCount === 0) return `Add to favorites (${targets.length})`;
	if (nonFavCount === 0) return `Remove from favorites (${targets.length})`;
	return `Add to favorites (${nonFavCount})`;
}

/** Context menu of an explorer or favorites entry. `targets` is what
 * batch items act on: the multi-selection when it includes the entry. */
export function ExplorerEntryContextMenu(props: {
	x: number;
	y: number;
	entry: FsEntry;
	targets: FsEntry[];
	isFavorite: (path: string) => boolean;
	isPinned: (path: string) => boolean;
	/** Pinned folder that is missing or inaccessible: only Unpin works. */
	pinUnavailable: boolean;
	referenceDatabase: string | null | undefined;
	onSetReferenceDatabase: (path: string) => void;
	dispatch: (id: ActionId, context?: unknown) => void;
	onClose: () => void;
}) {
	const isReference = () => props.referenceDatabase === props.entry.path;

	return (
		<ContextMenu x={props.x} y={props.y} onClose={props.onClose}>
			<Show
				when={
					props.entry.entry_type === "database" ||
					props.entry.entry_type === "pgn_file"
				}
			>
				<button
					type="button"
					class="context-menu__item"
					onClick={() =>
						props.dispatch("explorer.open-new-window", props.entry)
					}
				>
					<span class="context-menu__item-icon">
						<ExternalLinkIcon size={14} />
					</span>
					<span class="context-menu__item-label">Open in new window</span>
				</button>
			</Show>
			<Show when={props.entry.entry_type === "database"}>
				<button
					type="button"
					class="context-menu__item"
					onClick={() => props.dispatch("explorer.purge-deleted", props.entry)}
				>
					<span class="context-menu__item-icon">
						<EraserIcon size={14} />
					</span>
					<span class="context-menu__item-label">Remove deleted games</span>
				</button>
				<button
					type="button"
					class="context-menu__item"
					disabled={isReference()}
					onClick={() => props.onSetReferenceDatabase(props.entry.path)}
				>
					<span class="context-menu__item-icon">
						<DatabaseIcon size={14} />
					</span>
					<span class="context-menu__item-label">
						{isReference()
							? "Current reference database"
							: "Set as reference database"}
					</span>
				</button>
			</Show>
			<Show
				when={props.entry.entry_type === "directory"}
				fallback={
					<button
						type="button"
						class="context-menu__item"
						onClick={() =>
							props.dispatch("explorer.toggle-favorite", props.targets)
						}
					>
						<span class="context-menu__item-icon">
							<StarIcon size={14} />
						</span>
						<span class="context-menu__item-label">
							{favoriteLabel(props.targets, props.isFavorite)}
						</span>
					</button>
				}
			>
				<button
					type="button"
					class="context-menu__item"
					onClick={() =>
						props.dispatch(
							props.isPinned(props.entry.path)
								? "explorer.unpin-folder"
								: "explorer.pin-folder",
							props.entry,
						)
					}
				>
					<span class="context-menu__item-icon">
						<PinIcon size={14} />
					</span>
					<span class="context-menu__item-label">
						{props.isPinned(props.entry.path) ? "Unpin" : "Pin"}
					</span>
				</button>
			</Show>
			<Show
				when={
					props.targets.length === 1 && props.entry.entry_type !== "chessbase"
				}
			>
				<button
					type="button"
					class="context-menu__item"
					disabled={props.pinUnavailable}
					onClick={() => props.dispatch("explorer.rename", [props.entry])}
				>
					<span class="context-menu__item-icon">
						<EditIcon size={14} />
					</span>
					<span class="context-menu__item-label">Rename…</span>
				</button>
			</Show>
			<button
				type="button"
				class="context-menu__item"
				disabled={props.pinUnavailable}
				onClick={() => props.dispatch("explorer.delete", props.targets)}
			>
				<span class="context-menu__item-icon">
					<DeleteIcon size={14} />
				</span>
				<span class="context-menu__item-label">
					{props.targets.length > 1
						? `Delete (${props.targets.length})`
						: "Delete"}
				</span>
			</button>
			<Show
				when={
					props.entry.entry_type === "database" ||
					props.entry.entry_type === "pgn_file" ||
					props.entry.entry_type === "chessbase"
				}
			>
				<button
					type="button"
					class="context-menu__item"
					onClick={() =>
						props.dispatch("explorer.open-properties", props.entry)
					}
				>
					<span class="context-menu__item-icon">
						<InfoIcon size={14} />
					</span>
					<span class="context-menu__item-label">Properties</span>
				</button>
			</Show>
		</ContextMenu>
	);
}
