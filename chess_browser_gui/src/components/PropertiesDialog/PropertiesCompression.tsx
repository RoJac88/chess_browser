import { Slider } from "@kobalte/core/slider";
import { For, Show } from "solid-js";
import { FileEntryIcon } from "../FileEntryIcon";
import { Button } from "../ui/Button";
import { Skeleton } from "../ui/Skeleton";

export function PropertiesCompression(props: {
	storedLevel: number | null | undefined;
	sliderLevel: number;
	levelSaving: boolean;
	setStoredLevel: (v: number) => void;
	changeCompressionLevel: (level: number) => void;
	resetCompressionLevel: () => void;
}) {
	return (
		<section class="properties-dialog__collection properties-dialog__collection--full">
			<div
				class="properties-dialog__collection-header"
				data-entry-type="database"
			>
				<div>
					<h3>Import defaults</h3>
					<p>Applied to games imported into this database after this change</p>
				</div>
				<FileEntryIcon type="database" />
			</div>
			<Show
				when={props.storedLevel !== undefined}
				fallback={
					<div class="properties-dialog__collection-body">
						<Skeleton class="properties-dialog__deep-skeleton" />
					</div>
				}
			>
				<div class="properties-dialog__compression">
					<div class="properties-dialog__compression-extremes">
						<span>fast · larger files</span>
						<span>smaller files · slower</span>
					</div>
					<Slider
						class="ui-slider"
						minValue={1}
						maxValue={22}
						step={1}
						value={[props.sliderLevel]}
						disabled={props.levelSaving}
						onChange={(v) => props.setStoredLevel(v[0])}
						onChangeEnd={(v) => props.changeCompressionLevel(v[0])}
						getValueLabel={(params) => `level ${params.values[0]}`}
						aria-label="Default compression level for imports"
					>
						<Slider.Track class="ui-slider__track">
							<Slider.Fill class="ui-slider__fill" />
							<Slider.Thumb class="ui-slider__thumb" />
						</Slider.Track>
					</Slider>
					<div class="properties-dialog__compression-ticks">
						<For each={[1, 3, 19]}>
							{(preset) => (
								<span
									class="properties-dialog__compression-tick"
									style={{ left: `${((preset - 1) / 21) * 100}%` }}
								>
									{preset}
								</span>
							)}
						</For>
					</div>
					<div class="properties-dialog__compression-extremes">
						<span>level 1</span>
						<span>level 22</span>
					</div>
				</div>
			</Show>
			<div class="properties-dialog__collection-footer properties-dialog__actions">
				<span>
					<Show
						when={props.storedLevel !== null}
						fallback="Level 3 (built-in default) — not customized"
					>
						Level {props.sliderLevel} — games imported later use this zstd
						level; existing records are never re-encoded
					</Show>
				</span>
				<Button
					onClick={() => props.resetCompressionLevel()}
					disabled={props.levelSaving || props.storedLevel === null}
					title="Clear the stored default so the built-in level (3) applies again"
				>
					Reset to default
				</Button>
			</div>
		</section>
	);
}
