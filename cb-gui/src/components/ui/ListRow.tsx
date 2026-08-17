import { Button } from "@kobalte/core/button";
import type { JSX } from "solid-js";
import { Show } from "solid-js";
import "./ListRow.css";

interface ListRowProps {
	element?: "button" | "div";
	dataEntryType?: string;
	selected?: boolean;
	active?: boolean;
	multiSelected?: boolean;
	dragOver?: boolean;
	dragging?: boolean;
	unavailable?: boolean;
	leading?: JSX.Element;
	trailing?: JSX.Element;
	name: JSX.Element;
	onClick?: (event: MouseEvent) => void;
	onDblClick?: (event: MouseEvent) => void;
	onContextMenu?: (event: MouseEvent) => void;
	onDragStart?: (event: DragEvent) => void;
	onDragEnd?: (event: DragEvent) => void;
	onDragOver?: (event: DragEvent) => void;
	onDragEnter?: (event: DragEvent) => void;
	onDragLeave?: (event: DragEvent) => void;
	onDrop?: (event: DragEvent) => void;
	draggable?: boolean;
	class?: string;
}

function rowClass(props: ListRowProps): string {
	return `list-row ${props.class ?? ""}`.trim();
}

function RowContent(props: ListRowProps) {
	return (
		<>
			<Show when={props.leading}>
				<span class="list-row__icon">{props.leading}</span>
			</Show>
			{props.trailing}
			<span class="list-row__name">{props.name}</span>
		</>
	);
}

export function ListRow(props: ListRowProps) {
	const common = {
		class: rowClass(props),
		"data-entry-type": props.dataEntryType,
		onClick: props.onClick,
		onDblClick: props.onDblClick,
		onContextMenu: props.onContextMenu,
		onDragStart: props.onDragStart,
		onDragEnd: props.onDragEnd,
		onDragOver: props.onDragOver,
		onDragEnter: props.onDragEnter,
		onDragLeave: props.onDragLeave,
		onDrop: props.onDrop,
		draggable: props.draggable,
	};

	if (props.element === "div") {
		return (
			<div {...common} classList={{
				get "list-row--selected"() { return props.selected; },
				get "list-row--active"() { return props.active; },
				get "list-row--multi-selected"() { return props.multiSelected; },
				get "list-row--drag-over"() { return props.dragOver; },
				get "list-row--dragging"() { return props.dragging; },
				get "list-row--unavailable"() { return props.unavailable; },
			}}>
				<RowContent {...props} />
			</div>
		);
	}

	return (
		<Button {...common} classList={{
			get "list-row--selected"() { return props.selected; },
			get "list-row--active"() { return props.active; },
			get "list-row--multi-selected"() { return props.multiSelected; },
			get "list-row--drag-over"() { return props.dragOver; },
			get "list-row--dragging"() { return props.dragging; },
			get "list-row--unavailable"() { return props.unavailable; },
		}}>
			<RowContent {...props} />
		</Button>
	);
}
