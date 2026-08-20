import { TextField } from "@kobalte/core/text-field";
import { Tooltip } from "@kobalte/core/tooltip";
import { createEffect, createSignal } from "solid-js";
import { toolbarIconSize } from "../uiPreferences";
import { normalizeExplorerPath } from "../utils";
import { useAction } from "../actions";
import { ArrowUpIcon } from "./icons";
import "./AddressBar.css";

interface AddressBarProps {
	path: string;
	error: string | null;
	onNavigate: (path: string) => void;
	onUp: () => void;
	upDisabled: boolean;
}

export function AddressBar(props: AddressBarProps) {
	const [inputValue, setInputValue] = createSignal(props.path);

	createEffect(() => {
		setInputValue(props.path);
	});

	useAction({
		id: "address.navigate",
		when: (e) => (e.target as HTMLElement | null)?.classList.contains("address-bar__input") ?? false,
		run: () => props.onNavigate(normalizeExplorerPath(inputValue())),
		preventDefault: false,
	});

	return (
		<div class="address-bar">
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
			<TextField
				value={inputValue()}
				onChange={setInputValue}
				class="address-bar__field"
			>
				<TextField.Input
					class="address-bar__input"
					placeholder="Enter a path..."
				/>
			</TextField>
		</div>
	);
}
