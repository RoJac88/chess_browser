import { createEffect, createSignal, onCleanup, Show } from "solid-js";
import { getFileProperties } from "../../commands";
import { loadLastOpenedDir } from "../../utils";
import { FilePickerDialog } from "../FilePickerDialog";
import { Button } from "../ui/Button";
import { FormField } from "../ui/FormField";
import { Section } from "../ui/Section";

export function DatabasesTab(props: {
	referenceDatabase: string | null;
	onChange: (path: string | null) => void;
}) {
	const [status, setStatus] = createSignal<
		"checking" | "ok" | "missing" | "unset"
	>("unset");
	const [pickerOpen, setPickerOpen] = createSignal(false);

	createEffect(() => {
		const path = props.referenceDatabase;
		if (!path) {
			setStatus("unset");
			return;
		}
		setStatus("checking");
		let cancelled = false;
		getFileProperties(path)
			.then((properties) => {
				if (!cancelled) {
					setStatus(properties.entryType === "database" ? "ok" : "missing");
				}
			})
			.catch(() => {
				if (!cancelled) setStatus("missing");
			});
		onCleanup(() => {
			cancelled = true;
		});
	});

	const handlePick = (path: string) => {
		setPickerOpen(false);
		props.onChange(path);
	};

	return (
		<div>
			<Section
				title="Databases"
				description="Used for the Book tab (opening explorer)."
			>
				<FormField label="Reference database">
					<div class="settings-databases__row">
						<button
							type="button"
							class="settings-databases__input"
							title={props.referenceDatabase ?? "Click to browse"}
							aria-label="Reference database, click to browse"
							onClick={() => setPickerOpen(true)}
						>
							<Show
								when={props.referenceDatabase}
								fallback={
									<span class="settings-databases__placeholder">
										Not set — the Book tab will be unavailable
									</span>
								}
							>
								{(path) => (
									<>
										<span class="settings-databases__path" title={path()}>
											{path()}
										</span>
										<span
											class="settings-databases__status"
											classList={{
												"settings-databases__status--ok": status() === "ok",
												"settings-databases__status--missing":
													status() === "missing",
											}}
										>
											{status() === "ok"
												? "OK"
												: status() === "missing"
													? "Not found"
													: "Checking…"}
										</span>
									</>
								)}
							</Show>
						</button>
						<Button
							class="settings-databases__browse"
							onClick={() => setPickerOpen(true)}
						>
							Browse…
						</Button>
						<Show when={props.referenceDatabase}>
							<Button
								variant="cancel"
								class="settings-databases__clear"
								onClick={() => props.onChange(null)}
							>
								Clear
							</Button>
						</Show>
					</div>
				</FormField>
			</Section>
			<Show when={pickerOpen()}>
				<FilePickerDialog
					mode="database"
					initialPath={props.referenceDatabase}
					fallbackPath={loadLastOpenedDir()}
					onSelect={handlePick}
					onClose={() => setPickerOpen(false)}
				/>
			</Show>
		</div>
	);
}
