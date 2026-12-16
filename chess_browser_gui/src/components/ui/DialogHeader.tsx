import type { JSX } from "solid-js";
import { Show, splitProps } from "solid-js";
import { CloseIcon } from "../icons";
import { IconButton } from "./IconButton";
import "./DialogHeader.css";

interface DialogHeaderProps {
	title: JSX.Element;
	/** One line under the title saying what the dialog is for. */
	subtitle?: JSX.Element;
	close?: () => void;
	class?: string;
	classList?: Record<string, boolean>;
	/** Extra header content, rendered under the title and subtitle. */
	children?: JSX.Element;
}

export function DialogHeader(props: DialogHeaderProps) {
	const [local, others] = splitProps(props, [
		"title",
		"subtitle",
		"close",
		"class",
		"classList",
		"children",
	]);

	return (
		<div
			class={`dialog-header ${local.class ?? ""}`.trim()}
			classList={local.classList}
			{...others}
		>
			<div class="dialog-header__text">
				<h2 class="dialog__title">{local.title}</h2>
				<Show when={local.subtitle}>
					<p class="dialog-header__subtitle">{local.subtitle}</p>
				</Show>
				{local.children}
			</div>
			<Show when={local.close}>
				<IconButton
					type="button"
					class="dialog-header__close"
					title="Close"
					aria-label="Close"
					onClick={() => local.close?.()}
				>
					<CloseIcon size={14} />
				</IconButton>
			</Show>
		</div>
	);
}
