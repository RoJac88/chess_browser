import { TextField } from "@kobalte/core/text-field";
import { createEffect, createSignal, Show } from "solid-js";
import { useAction } from "../actions";
import { normalizeExplorerPath } from "../utils";
import { ArrowLeftIcon, ArrowUpIcon, RefreshIcon } from "./icons";
import { IconTooltipButton } from "./ui/IconTooltipButton";
import "./AddressBar.css";

interface AddressBarProps {
	path: string;
	error: string | null;
	/** Bumped whenever a listing fails so the input reverts to `path`. */
	revertToken: number;
	onNavigate: (path: string) => void;
	onBack: () => void;
	backDisabled: boolean;
	onUp: () => void;
	upDisabled: boolean;
	onRefresh?: () => void;
}

export function AddressBar(props: AddressBarProps) {
	const [inputValue, setInputValue] = createSignal(props.path);
	let inputRef: HTMLInputElement | undefined;

	createEffect(() => {
		// A failed listing leaves `props.path` (the current directory)
		// unchanged, so the revert token triggers the reset instead.
		void props.revertToken;
		setInputValue(props.path);
	});

	useAction({
		id: "address.navigate",
		when: (e) =>
			(e.target as HTMLElement | null)?.classList.contains(
				"address-bar__input",
			) ?? false,
		run: () => props.onNavigate(normalizeExplorerPath(inputValue())),
		preventDefault: false,
		allowInEditable: true,
	});
	useAction({
		id: "explorer.focus-address",
		run: () => {
			inputRef?.focus();
			inputRef?.select();
		},
	});

	return (
		<div class="address-bar">
			<div class="address-bar__toolbar">
				<IconTooltipButton
					icon={ArrowLeftIcon}
					label="Navigate back"
					disabled={props.backDisabled}
					onClick={props.onBack}
				/>
				<IconTooltipButton
					icon={ArrowUpIcon}
					label="Navigate up"
					disabled={props.upDisabled}
					onClick={props.onUp}
				/>
			</div>
			<TextField
				value={inputValue()}
				onChange={setInputValue}
				class="address-bar__field"
			>
				<TextField.Input
					ref={inputRef}
					class="address-bar__input"
					placeholder="Enter a path..."
				/>
			</TextField>
			<Show when={props.onRefresh}>
				<IconTooltipButton
					icon={RefreshIcon}
					label="Refresh"
					onClick={props.onRefresh}
				/>
			</Show>
		</div>
	);
}
