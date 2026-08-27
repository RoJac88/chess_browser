import type { JSX } from "solid-js";
import { Show, splitProps } from "solid-js";
import { useDispatch } from "../../actions";
import { CloseIcon } from "../icons";
import { IconButton } from "./IconButton";
import "./DialogHeader.css";

interface DialogHeaderProps {
	title: JSX.Element;
	subtitle?: JSX.Element;
	close?: () => void;
	stacked?: boolean;
	class?: string;
	classList?: Record<string, boolean>;
	children?: JSX.Element;
}

export function DialogHeader(props: DialogHeaderProps) {
	const dispatch = useDispatch();
	const [local, others] = splitProps(props, [
		"title",
		"subtitle",
		"close",
		"stacked",
		"class",
		"classList",
		"children",
	]);

	return (
		<div
			class={`dialog-header ${local.stacked ? "dialog-header--stacked" : ""} ${local.class ?? ""}`.trim()}
			classList={local.classList}
			{...others}
		>
			<h2 class="dialog__title">{local.title}</h2>
			<Show when={local.subtitle}>
				<p class="dialog-header__subtitle">{local.subtitle}</p>
			</Show>
			{local.children}
			<Show when={local.close}>
				<IconButton
					type="button"
					title="Close"
					aria-label="Close"
					onClick={() => dispatch("dialog.cancel")}
				>
					<CloseIcon size={14} />
				</IconButton>
			</Show>
		</div>
	);
}
