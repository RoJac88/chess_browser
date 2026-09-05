import { ClockIcon, EyeSlashIcon } from "../icons";
import { ContextMenu } from "../ui/ContextMenu";

interface ClockContextMenuProps {
	x: number;
	y: number;
	clocksHidden: boolean;
	clocksShowSeconds: boolean;
	clocksShowFractional: boolean;
	onToggleHidden: () => void;
	onToggleSeconds: () => void;
	onToggleFractional: () => void;
	onClose: () => void;
}

/** Right-click menu on the clocks pane. */
export function ClockContextMenu(props: ClockContextMenuProps) {
	return (
		<ContextMenu
			x={props.x}
			y={props.y}
			onClose={props.onClose}
			class="game-viewer__context-menu game-viewer__clock-context-menu"
		>
			<label class="game-viewer__context-menu-item clocks__menu-item">
				<input
					type="checkbox"
					class="clocks__menu-checkbox"
					checked={props.clocksHidden}
					onChange={() => {
						props.onToggleHidden();
						props.onClose();
					}}
				/>
				<span class="game-viewer__context-menu-icon">
					<EyeSlashIcon size={14} />
				</span>
				<span>Hide clocks</span>
			</label>
			<label class="game-viewer__context-menu-item clocks__menu-item">
				<input
					type="checkbox"
					class="clocks__menu-checkbox"
					checked={props.clocksShowSeconds}
					onChange={() => {
						props.onToggleSeconds();
						props.onClose();
					}}
				/>
				<span class="game-viewer__context-menu-icon">
					<ClockIcon size={14} />
				</span>
				<span>Show seconds</span>
			</label>
			<label class="game-viewer__context-menu-item clocks__menu-item">
				<input
					type="checkbox"
					class="clocks__menu-checkbox"
					checked={props.clocksShowFractional}
					onChange={() => {
						props.onToggleFractional();
						props.onClose();
					}}
				/>
				<span class="game-viewer__context-menu-icon">
					<ClockIcon size={14} />
				</span>
				<span>Show fractional seconds</span>
			</label>
		</ContextMenu>
	);
}
