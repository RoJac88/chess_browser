import { TextField } from "@kobalte/core/text-field";
import { Tooltip } from "@kobalte/core/tooltip";
import { createEffect, createSignal, Show } from "solid-js";
import { useAction } from "../actions";
import { toolbarIconSize } from "../uiPreferences";
import { normalizeExplorerPath } from "../utils";
import { ArrowLeftIcon, ArrowUpIcon, RefreshIcon } from "./icons";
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
				<Tooltip>
					<Tooltip.Trigger
						class="icon-button"
						disabled={props.backDisabled}
						onClick={props.onBack}
						aria-label="Navigate back"
					>
						<ArrowLeftIcon size={toolbarIconSize(14)} />
					</Tooltip.Trigger>
					<Tooltip.Portal>
						<Tooltip.Content class="address-bar__tooltip">
							Navigate back
						</Tooltip.Content>
					</Tooltip.Portal>
				</Tooltip>
				<Tooltip>
					<Tooltip.Trigger
						class="icon-button"
						disabled={props.upDisabled}
						onClick={props.onUp}
						aria-label="Navigate up"
					>
						<ArrowUpIcon size={toolbarIconSize(14)} />
					</Tooltip.Trigger>
					<Tooltip.Portal>
						<Tooltip.Content class="address-bar__tooltip">
							Navigate up
						</Tooltip.Content>
					</Tooltip.Portal>
				</Tooltip>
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
				<Tooltip>
					<Tooltip.Trigger
						class="icon-button"
						onClick={props.onRefresh}
						aria-label="Refresh"
					>
						<RefreshIcon size={toolbarIconSize(14)} />
					</Tooltip.Trigger>
					<Tooltip.Portal>
						<Tooltip.Content class="address-bar__tooltip">
							Refresh
						</Tooltip.Content>
					</Tooltip.Portal>
				</Tooltip>
			</Show>
		</div>
	);
}
