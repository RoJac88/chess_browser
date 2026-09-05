import { Slider } from "@kobalte/core/slider";
import type { GameViewerConfig } from "../../commands";
import { CheckboxRow } from "../ui/CheckboxRow";
import { Field } from "../ui/Field";
import { NumberInput } from "../ui/NumberInput";
import { Section } from "../ui/Section";
import { SelectField } from "../ui/SelectField";

export function GameViewerTab(props: {
	config: GameViewerConfig;
	onChange: (patch: Partial<GameViewerConfig>, persist?: boolean) => void;
}) {
	const mouseWheelOptions: GameViewerConfig["mouseWheel"][] = [
		"mainline",
		"prompt",
		"none",
	];
	const boardOrientationOptions: GameViewerConfig["boardOrientation"][] = [
		"white",
		"black",
		"last_used",
	];
	const paneOptions: GameViewerConfig["clockPane"][] = [
		"always",
		"when_available",
		"never",
	];
	const notationStyleOptions: GameViewerConfig["notationStyle"][] = [
		"standard",
		"figurine",
	];
	const moveInputOptions: GameViewerConfig["moveInput"][] = ["cg", "heumas"];

	function paneLabel(opt: GameViewerConfig["clockPane"]): string {
		return opt === "always"
			? "Always"
			: opt === "when_available"
				? "When Available"
				: "Never";
	}

	return (
		<div>
			<Section
				title="Navigation"
				description="Control how the board navigates through moves."
			>
				<Field label="Mouse wheel">
					<SelectField
						options={mouseWheelOptions}
						optionValue={(opt) => opt}
						optionLabel={(opt) =>
							opt === "mainline"
								? "Mainline"
								: opt === "prompt"
									? "Prompt"
									: "None"
						}
						placeholder="Select behavior"
						value={props.config.mouseWheel}
						onChange={(v) => v && props.onChange({ mouseWheel: v })}
						ariaLabel="Select mouse wheel behavior"
					/>
				</Field>

				<Field label="Board orientation">
					<SelectField
						options={boardOrientationOptions}
						optionValue={(opt) => opt}
						optionLabel={(opt) =>
							opt === "white"
								? "White"
								: opt === "black"
									? "Black"
									: "Last Used"
						}
						placeholder="Select orientation"
						value={props.config.boardOrientation}
						onChange={(v) => v && props.onChange({ boardOrientation: v })}
						ariaLabel="Select board orientation"
					/>
				</Field>

				<Field label="Navigation buttons">
					<CheckboxRow
						checked={props.config.showNavigationButtons}
						onChange={(v) => props.onChange({ showNavigationButtons: v })}
						label="Show navigation buttons below the board"
					/>
				</Field>
			</Section>

			<Section
				title="Move input"
				description="How moves are entered on the board."
			>
				<Field
					label="Move input"
					hint="Right-click draws arrows and circles in both modes."
				>
					<SelectField
						options={moveInputOptions}
						optionValue={(opt) => opt}
						optionLabel={(opt) =>
							opt === "cg" ? "Standard (click & drag)" : "Heumas (tap & hold)"
						}
						placeholder="Select move input mode"
						value={props.config.moveInput}
						onChange={(v) => v && props.onChange({ moveInput: v })}
						ariaLabel="Select move input mode"
					/>
				</Field>
			</Section>

			<Section
				title="Move list"
				description="How chess moves are written in the move list."
			>
				<Field label="Notation style">
					<SelectField
						options={notationStyleOptions}
						optionValue={(opt) => opt}
						optionLabel={(opt) =>
							opt === "standard" ? "Standard" : "Figurine"
						}
						placeholder="Select notation style"
						value={props.config.notationStyle}
						onChange={(v) => v && props.onChange({ notationStyle: v })}
						ariaLabel="Select notation style"
					/>
				</Field>
			</Section>

			<Section
				title="Panels"
				description="Control when side panels are displayed."
			>
				<Field label="Clock pane">
					<SelectField
						options={paneOptions}
						optionValue={(opt) => opt}
						optionLabel={paneLabel}
						placeholder="Select visibility"
						value={props.config.clockPane}
						onChange={(v) => v && props.onChange({ clockPane: v })}
						ariaLabel="Select clock pane visibility"
					/>
				</Field>

				<Field label="Engine pane">
					<SelectField
						options={paneOptions}
						optionValue={(opt) => opt}
						optionLabel={paneLabel}
						placeholder="Select visibility"
						value={props.config.enginePane}
						onChange={(v) => v && props.onChange({ enginePane: v })}
						ariaLabel="Select engine pane visibility"
					/>
				</Field>
			</Section>

			<Section
				title="Autoplay"
				description="Interval between moves when using the play button."
			>
				<Field label="Interval (ms)">
					<div class="ui-slider-row">
						<NumberInput
							defaultValue={String(props.config.autoplayIntervalMs)}
							value={String(props.config.autoplayIntervalMs)}
							min={10}
							max={1000}
							step={10}
							ariaLabel="Autoplay interval in milliseconds"
							size="numeric"
							onInput={(v) => {
								const n = Number(v);
								if (!Number.isNaN(n)) {
									props.onChange({ autoplayIntervalMs: n }, false);
								}
							}}
							onBlur={(v) => {
								const n = Number(v);
								if (!Number.isNaN(n)) {
									props.onChange({ autoplayIntervalMs: n });
								}
							}}
						/>
						<Slider
							class="ui-slider"
							minValue={10}
							maxValue={1000}
							step={10}
							value={[props.config.autoplayIntervalMs]}
							onChange={(v) =>
								props.onChange({ autoplayIntervalMs: v[0] }, false)
							}
							onChangeEnd={(v) => props.onChange({ autoplayIntervalMs: v[0] })}
							getValueLabel={(params) => `${params.values[0]}ms`}
						>
							<Slider.Track class="ui-slider__track">
								<Slider.Fill class="ui-slider__fill" />
								<Slider.Thumb class="ui-slider__thumb" />
							</Slider.Track>
						</Slider>
					</div>
				</Field>
			</Section>
		</div>
	);
}
