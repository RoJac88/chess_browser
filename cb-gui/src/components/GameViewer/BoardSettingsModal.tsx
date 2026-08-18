import { createSignal, onMount, Show } from "solid-js";
import { getConfig, getStyleCatalog } from "../../commands";
import type { Config, StyleCatalog } from "../../types";
import { BoardStylesSection } from "../BoardStylesSection";
import { DialogHeader } from "../ui/DialogHeader";
import { LoadingState } from "../ui/LoadingState";
import { Modal } from "../ui/Modal";
import { StatusMessage } from "../ui/StatusMessage";
import "../SettingsModal.css";

interface BoardSettingsModalProps {
	onClose: () => void;
	onConfigChange?: (config: Config) => void;
}

export function BoardSettingsModal(props: BoardSettingsModalProps) {
	const [config, setConfig] = createSignal<Config | null>(null);
	const [catalog, setCatalog] = createSignal<StyleCatalog>({
		pieceSets: [],
		boardStyles: [],
	});
	const [loading, setLoading] = createSignal(true);
	const [error, setError] = createSignal<string | null>(null);

	onMount(async () => {
		try {
			const [nextConfig, nextCatalog] = await Promise.all([
				getConfig(),
				getStyleCatalog(),
			]);
			setConfig(nextConfig);
			setCatalog(nextCatalog);
		} catch (reason) {
			setError(reason instanceof Error ? reason.message : String(reason));
		} finally {
			setLoading(false);
		}
	});

	return (
		<Modal
			onClose={props.onClose}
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
			<Show when={!loading() && !error() && config()}>
				<div class="settings-modal__content">
					<BoardStylesSection
						config={config()}
						catalog={catalog()}
						onConfigChange={(next) => {
							setConfig(next);
							props.onConfigChange?.(next);
						}}
					/>
				</div>
			</Show>
		</Modal>
	);
}
