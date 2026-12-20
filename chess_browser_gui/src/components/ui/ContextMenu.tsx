import { Popper } from "@kobalte/core/popper";
import type { JSX } from "solid-js";
import { createMemo, createSignal, onCleanup, onMount } from "solid-js";
import { useAction } from "../../actions";

interface ContextMenuProps {
	x: number;
	y: number;
	onClose: () => void;
	class?: string;
	onClick?: (event: MouseEvent) => void;
	children?: JSX.Element;
}

/**
 * Menu opened at a pointer position. Kobalte's Popper anchors it to a
 * zero-size rect at (x, y) and keeps it inside the viewport: it opens
 * below-right of the cursor, flips above when there is no room below and
 * slides left near the right edge.
 */
export function ContextMenu(props: ContextMenuProps) {
	const [menuElement, setMenuElement] = createSignal<HTMLDivElement>();

	onMount(() => {
		const handlePointerDown = (event: PointerEvent) => {
			if (!menuElement()?.contains(event.target as Node)) props.onClose();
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

	// A new function per position, so the Popper re-anchors when a still-open
	// menu is reopened at another point.
	const getAnchorRect = createMemo(() => {
		const rect = { x: props.x, y: props.y, width: 0, height: 0 };
		return () => rect;
	});

	return (
		<Popper
			anchorRef={() => undefined}
			contentRef={menuElement}
			getAnchorRect={getAnchorRect()}
			placement="bottom-start"
		>
			{/* Fixed, not Kobalte's default absolute, so the menu is not clipped by
			    a scrolling ancestor; floating-ui still resolves the containing
			    block (e.g. a transformed dialog) for the coordinates. */}
			<Popper.Positioner style={{ position: "fixed" }}>
				<div
					ref={setMenuElement}
					class={`context-menu ${props.class ?? ""}`.trim()}
					onClick={props.onClick}
				>
					{props.children}
				</div>
			</Popper.Positioner>
		</Popper>
	);
}
