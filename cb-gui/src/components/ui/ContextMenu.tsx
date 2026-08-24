import type { JSX } from "solid-js";
import { onCleanup, onMount } from "solid-js";
import { useAction } from "../../actions";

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

		document.addEventListener("pointerdown", handlePointerDown);
		onCleanup(() => {
			document.removeEventListener("pointerdown", handlePointerDown);
		});
	});

	useAction({
		id: "context-menu.dismiss",
		run: props.onClose,
		preventDefault: false,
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
