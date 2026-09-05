import { Show } from "solid-js";
import type { ActionId } from "../../actions";
import { InfoIcon, NewGameIcon, PasteIcon } from "../icons";
import { ContextMenu } from "../ui/ContextMenu";

interface DbEmptyContextMenuProps {
	menu: { x: number; y: number };
	/** ChessBase panes get no paste/new-game items (read-only source). */
	allowGameItems: boolean;
	dispatch: (id: ActionId) => void;
	onProperties: () => void;
	onClose: () => void;
}

/** Right-click menu on the empty table area. */
export function DbEmptyContextMenu(props: DbEmptyContextMenuProps) {
	return (
		<ContextMenu x={props.menu.x} y={props.menu.y} onClose={props.onClose}>
			<Show when={props.allowGameItems}>
				<button
					type="button"
					class="context-menu__item"
					onClick={() => {
						props.onClose();
						props.dispatch("game.new-game");
					}}
				>
					<span class="context-menu__item-icon">
						<NewGameIcon size={14} />
					</span>
					<span class="context-menu__item-label">New game</span>
				</button>
				<button
					type="button"
					class="context-menu__item"
					onClick={() => {
						props.onClose();
						props.dispatch("table.paste");
					}}
				>
					<span class="context-menu__item-icon">
						<PasteIcon size={14} />
					</span>
					<span class="context-menu__item-label">
						Paste from system clipboard
					</span>
				</button>
			</Show>
			<button
				type="button"
				class="context-menu__item"
				onClick={() => {
					props.onClose();
					props.onProperties();
				}}
			>
				<span class="context-menu__item-icon">
					<InfoIcon size={14} />
				</span>
				<span class="context-menu__item-label">Database properties</span>
			</button>
		</ContextMenu>
	);
}
