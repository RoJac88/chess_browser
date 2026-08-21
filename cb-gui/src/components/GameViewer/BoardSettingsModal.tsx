import { createSignal, onMount, Show } from "solid-js";
import { useAction, useDispatch } from "../../actions";
import { getStyleCatalog } from "../../commands";
import type { StyleCatalog } from "../../types";
import { useConfig } from "../../stores/configStore";
import { BoardStylesSection } from "../BoardStylesSection";
import { DialogHeader } from "../ui/DialogHeader";
import { LoadingState } from "../ui/LoadingState";
import { Modal } from "../ui/Modal";
import { StatusMessage } from "../ui/StatusMessage";
import "../SettingsModal.css";

interface BoardSettingsModalProps {
	onClose: () => void;
}

export function BoardSettingsModal(props: BoardSettingsModalProps) {
	const dispatch = useDispatch();
	useAction({ id: "dialog.cancel", run: props.onClose });
	const configStore = useConfig();
	const [catalog, setCatalog] = createSignal<StyleCatalog>({
		pieceSets: [],
		boardStyles: [],
	});
	const [loading, setLoading] = createSignal(true);
	const [error, setError] = createSignal<string | null>(null);

	onMount(async () => {
		try {
			const nextCatalog = await getStyleCatalog();
			setCatalog(nextCatalog);
		} catch (reason) {
			setError(reason instanceof Error ? reason.message : String(reason));
		} finally {
			setLoading(false);
		}
	});

	return (
		<Modal
			onClose={() => dispatch("dialog.cancel")}
			wide
			class="settings-modal"
			ariaLabel="Board and pieces settings"
		>
			<DialogHeader title="Board & Pieces" close={props.onClose} />
			<Show when={loading()}>
				<LoadingState label="Loading board settings..." />
			</Show>
			<Show when={error()}>
				<StatusMessage variant="danger">{error()}</StatusMessage>
			</Show>
			<Show when={!loading() && !error() && configStore.config()}>
				<div class="settings-modal__content">
					<BoardStylesSection
						config={configStore.config()}
						catalog={catalog()}
						onConfigChange={(next) => {
							configStore.update(() => next);
						}}
					/>
				</div>
			</Show>
		</Modal>
	);
}
