import { createMemo, Show } from "solid-js";
import {
	nagQuality,
	nagSymbolStr,
	primaryNagQuality,
} from "../../lib/nagRegistry";
import { plyToMoveNumber } from "../../lib/ply";
import { formatSan } from "../../lib/sanFormat";
import { useGameStore } from "../../stores/gameStore";
import { useGameViewerConfig } from "../../stores/gameViewerConfigStore";
import "./TrainingTab.css";

export function TrainingTab() {
	const store = useGameStore();
	const gvConfig = useGameViewerConfig();

	const atStart = createMemo(() => store.currentPath().length === 0);
	const node = createMemo(() => store.currentNode());
	const atEnd = createMemo(() => (node()?.children.length ?? 0) === 0);

	const moveNumber = createMemo(() => {
		const ply = store.currentPath().length;
		return plyToMoveNumber(ply);
	});
	const isWhite = createMemo(() => store.currentPath().length % 2 !== 0);

	const sanQuality = createMemo(() => {
		const nags = node()?.nags ?? [];
		return nags.length > 0 ? (primaryNagQuality(nags) ?? "other") : undefined;
	});

	return (
		<div class="training-tab">
			<Show when={atStart()}>
				<Show when={store.gameData()?.initial_comment}>
					{(comment) => (
						<div class="training-tab__initial-comment">{comment()}</div>
					)}
				</Show>
			</Show>
			<Show when={!atStart() && node()}>
				{(current) => (
					<div class="training-tab__move">
						<span class="move-entry__number">
							{isWhite() ? `${moveNumber()}.` : `${moveNumber()}...`}
						</span>
						<span
							class="move-entry__san"
							classList={{
								[`move-entry__san--${sanQuality()}`]:
									sanQuality() !== undefined,
							}}
						>
							{formatSan(current().san, gvConfig.notationStyle())}
						</span>
						<Show when={current().nags.length > 0}>
							<span class="move-entry__nags">
								{current().nags.map((nag) => (
									<span
										class={`move-entry__nag move-entry__nag--${nagQuality(nag)}`}
									>
										{nagSymbolStr(nag)}
									</span>
								))}
							</span>
						</Show>
						<Show when={current().comment}>
							{(comment) => (
								<span class="move-entry__comment">{` ${comment()}`}</span>
							)}
						</Show>
					</div>
				)}
			</Show>
			<Show when={atEnd() && store.currentVariationDepth() === 0}>
				<div class="training-tab__result">{store.gameData()?.tags.result}</div>
			</Show>
		</div>
	);
}
