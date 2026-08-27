import { For, Show } from "solid-js";
import type { IngestReport } from "../commands";
import { StatusMessage } from "./ui/StatusMessage";
import "./ImportResult.css";

interface ImportResultProps {
	result?: IngestReport[];
	error?: string;
}

export function ImportResult(props: ImportResultProps) {
	return (
		<>
			<Show when={props.error}>
				<StatusMessage variant="danger" class="status-message--inline">
					{props.error}
				</StatusMessage>
			</Show>
			<Show when={!props.error && props.result}>
				<For each={props.result}>
					{(r) => (
						<div class="import-result__item">
							<div class="import-result__file">{r.file}</div>
							<Show
								when={r.error}
								fallback={
									<div class="import-result__stats">
										<span class="import-result__stat import-result__stat--added">
											+{r.gamesAdded} added
										</span>
										<Show when={r.gamesRestored > 0}>
											<span class="import-result__stat import-result__stat--added">
												{r.gamesRestored} restored
											</span>
										</Show>
										<Show when={r.gamesSkipped > 0}>
											<span class="import-result__stat import-result__stat--skipped">
												{r.gamesSkipped} skipped
											</span>
										</Show>
										<Show when={r.errors.length > 0}>
											<span class="import-result__stat import-result__stat--errors">
												{r.errors.length} error(s)
											</span>
										</Show>
									</div>
								}
							>
								<StatusMessage variant="danger" class="status-message--inline">
									{r.error}
								</StatusMessage>
							</Show>
							<Show when={!r.error && r.errors.length > 0}>
								<ul class="import-result__error-list">
									<For each={r.errors}>
										{(err) => (
											<li class="import-result__error-item">
												Game {err[0]}: {err[1]}
											</li>
										)}
									</For>
								</ul>
							</Show>
						</div>
					)}
				</For>
			</Show>
		</>
	);
}
