import { EditIcon } from "../icons";
import { ContextMenu } from "../ui/ContextMenu";

interface InitialCommentContextMenuProps {
	x: number;
	y: number;
	onEdit: () => void;
	onClose: () => void;
}

/** Right-click menu on the initial comment block. */
export function InitialCommentContextMenu(
	props: InitialCommentContextMenuProps,
) {
	return (
		<ContextMenu
			x={props.x}
			y={props.y}
			onClose={props.onClose}
			class="game-viewer__context-menu"
		>
			<div
				class="game-viewer__context-menu-item"
				onClick={(e) => {
					e.stopPropagation();
					props.onEdit();
					props.onClose();
				}}
			>
				<span class="game-viewer__context-menu-icon">
					<EditIcon size={14} />
				</span>
				Edit initial comment...
			</div>
		</ContextMenu>
	);
}
