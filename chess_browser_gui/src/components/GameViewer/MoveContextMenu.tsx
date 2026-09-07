import { Show } from "solid-js";
import type { useDispatch } from "../../actions";
import type { MoveEntry } from "../../commands";
import { ArrowUpIcon, DeleteIcon, EditIcon, EraserIcon } from "../icons";
import { ContextMenu } from "../ui/ContextMenu";
import type { ViewerContextMenuState } from "./hooks/useViewerMenus";

interface MoveContextMenuProps {
	menu: ViewerContextMenuState;
	dispatch: ReturnType<typeof useDispatch>;
	/** Label of the initial-comment item (add vs edit). */
	initialCommentLabel: string;
	isFirstWhiteMove: (entry: MoveEntry) => boolean;
	onClose: () => void;
}

/** The move-list right-click menu. Items dispatch the game.* actions with
 * the menu's entry as context, exactly like the keyboard paths do. */
export function MoveContextMenu(props: MoveContextMenuProps) {
	const entry = () => props.menu.entry;
	const dispatchAndClose = (action: Parameters<typeof props.dispatch>[0]) => {
		props.dispatch(action, entry());
		props.onClose();
	};

	return (
		<ContextMenu
			x={props.menu.x}
			y={props.menu.y}
			onClose={props.onClose}
			class="game-viewer__context-menu"
		>
			<Show when={props.menu.drawingsOnly}>
				<div
					class="game-viewer__context-menu-item"
					onClick={(e) => {
						e.stopPropagation();
						dispatchAndClose("game.remove-drawings");
					}}
				>
					<span class="game-viewer__context-menu-icon">
						<EraserIcon size={14} />
					</span>
					Remove all drawings
				</div>
			</Show>
			<Show when={!props.menu.drawingsOnly}>
				<div
					class="game-viewer__context-menu-item"
					onClick={(e) => {
						e.stopPropagation();
						dispatchAndClose("game.edit-comment");
					}}
				>
					<span class="game-viewer__context-menu-icon">
						<EditIcon size={14} />
					</span>
					Edit comment...
				</div>
				<Show when={props.isFirstWhiteMove(entry())}>
					<div
						class="game-viewer__context-menu-item"
						onClick={(e) => {
							e.stopPropagation();
							props.dispatch("game.edit-initial-comment");
							props.onClose();
						}}
					>
						<span class="game-viewer__context-menu-icon">
							<EditIcon size={14} />
						</span>
						{props.initialCommentLabel}
					</div>
				</Show>
				<div
					class="game-viewer__context-menu-item"
					classList={{
						"game-viewer__context-menu-item--disabled": entry().comment == null,
					}}
					title={
						entry().comment == null ? "No comment on this move" : undefined
					}
					onClick={(e) => {
						if (entry().comment == null) return;
						e.stopPropagation();
						dispatchAndClose("game.remove-comment");
					}}
				>
					<span class="game-viewer__context-menu-icon">
						<DeleteIcon size={14} />
					</span>
					Remove comment
				</div>
				<div
					class="game-viewer__context-menu-item"
					onClick={(e) => {
						e.stopPropagation();
						dispatchAndClose("game.edit-annotations");
					}}
				>
					<span class="game-viewer__context-menu-icon">
						<EditIcon size={14} />
					</span>
					Edit annotations...
				</div>
				<div
					class="game-viewer__context-menu-item"
					classList={{
						"game-viewer__context-menu-item--disabled": !entry().is_variation,
					}}
					title={
						entry().is_variation ? undefined : "Not available on the main line"
					}
					onClick={(e) => {
						if (!entry().is_variation) return;
						e.stopPropagation();
						dispatchAndClose("game.delete-variation");
					}}
				>
					<span class="game-viewer__context-menu-icon">
						<DeleteIcon size={14} />
					</span>
					Delete variation
				</div>
				<div
					class="game-viewer__context-menu-item"
					classList={{
						"game-viewer__context-menu-item--disabled": !entry().is_variation,
					}}
					title={
						entry().is_variation ? undefined : "Not available on the main line"
					}
					onClick={(e) => {
						if (!entry().is_variation) return;
						e.stopPropagation();
						dispatchAndClose("game.promote-variation");
					}}
				>
					<span class="game-viewer__context-menu-icon">
						<ArrowUpIcon size={14} />
					</span>
					Promote variation
				</div>
				<div
					class="game-viewer__context-menu-item"
					onClick={(e) => {
						e.stopPropagation();
						dispatchAndClose("game.delete-from-here");
					}}
				>
					<span class="game-viewer__context-menu-icon">
						<DeleteIcon size={14} />
					</span>
					Delete from here
				</div>
			</Show>
		</ContextMenu>
	);
}
