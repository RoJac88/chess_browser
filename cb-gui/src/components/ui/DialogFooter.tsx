import type { JSX } from "solid-js";

interface DialogFooterProps {
	class?: string;
	children?: JSX.Element;
}

export function DialogFooter(props: DialogFooterProps) {
	return (
		<div class={`dialog__footer ${props.class ?? ""}`.trim()}>
			{props.children}
		</div>
	);
}
