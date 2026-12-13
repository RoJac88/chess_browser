import { createSignal, Show } from "solid-js";
import { showError } from "../../notify";
import { toolbarIconSize } from "../../uiPreferences";
import { openOrFocusWindow } from "../../webview";
import { ClipboardIcon, ExternalLinkIcon } from "../icons";
import { ContextMenu } from "../ui/ContextMenu";

export function openClipboardWindow() {
	openOrFocusWindow({
		label: "clipboard-db",
		url: "/index.html?format=clipboard",
		title: "Clipboard",
		context: "openClipboardWindow",
		onError: (message) => showError("Failed to open window", message),
	});
}

/** The Clipboard entry above the favorites: click opens it in the main
 * pane, double-click or its context menu opens it in its own window. */
export function ExplorerClipboardButton(props: {
	active?: boolean;
	onOpen?: () => void;
}) {
	const [menu, setMenu] = createSignal<{ x: number; y: number } | null>(null);
	const closeMenu = () => setMenu(null);

	return (
		<>
			<button
				type="button"
				class="file-explorer__clipboard"
				classList={{
					"file-explorer__clipboard--active": props.active,
				}}
				onClick={() => props.onOpen?.()}
				onDblClick={openClipboardWindow}
				onContextMenu={(e) => {
					e.preventDefault();
					setMenu({ x: e.clientX, y: e.clientY });
				}}
				title="Open the clipboard database"
			>
				<span class="file-explorer__clipboard-icon">
					<ClipboardIcon size={toolbarIconSize(14)} />
				</span>
				<span class="file-explorer__clipboard-name">Clipboard</span>
			</button>
			<Show when={menu()}>
				{(position) => (
					<ContextMenu
						x={position().x}
						y={position().y}
						onClose={closeMenu}
						class="clipboard-context-menu"
					>
						<button
							type="button"
							class="context-menu__item"
							onClick={() => {
								closeMenu();
								openClipboardWindow();
							}}
						>
							<span class="context-menu__item-icon">
								<ExternalLinkIcon size={14} />
							</span>
							<span class="context-menu__item-label">Open in new window</span>
						</button>
					</ContextMenu>
				)}
			</Show>
		</>
	);
}
