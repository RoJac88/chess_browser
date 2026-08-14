import { onCleanup, onMount } from "solid-js";
import type { JSX } from "solid-js";

interface ContextMenuProps {
	x: number;
	y: number;
	onClose: () => void;
	class?: string;
	onClick?: (event: MouseEvent) => void;
	children?: JSX.Element;
}

export function ContextMenu(props: ContextMenuProps) {
	let menuElement: HTMLDivElement | undefined;

	onMount(() => {
		const handlePointerDown = (event: PointerEvent) => {
			if (!menuElement?.contains(event.target as Node)) props.onClose();
		};
		const handleKeyDown = (event: KeyboardEvent) => {
			if (event.key === "Escape") props.onClose();
		};

		document.addEventListener("pointerdown", handlePointerDown);
		document.addEventListener("keydown", handleKeyDown);
		onCleanup(() => {
			document.removeEventListener("pointerdown", handlePointerDown);
			document.removeEventListener("keydown", handleKeyDown);
		});
	});

	return (
		<div
			ref={(element) => (menuElement = element)}
			class={`context-menu ${props.class ?? ""}`.trim()}
			style={{ left: `${props.x}px`, top: `${props.y}px` }}
			onClick={props.onClick}
		>
			{props.children}
		</div>
	);
}
