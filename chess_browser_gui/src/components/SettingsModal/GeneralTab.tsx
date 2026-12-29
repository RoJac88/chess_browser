import { getVersion } from "@tauri-apps/api/app";
import { createResource, createSignal } from "solid-js";
import { extractError } from "../../commands";
import { checkForUpdateNow } from "../../stores/updates";
import { Button } from "../ui/Button";
import { CheckboxRow } from "../ui/CheckboxRow";
import { FormField } from "../ui/FormField";
import { Section } from "../ui/Section";

export function GeneralTab(props: {
	checkForUpdates: boolean;
	onCheckForUpdatesChange: (checked: boolean) => void;
}) {
	const [version] = createResource(() => getVersion().catch(() => null));
	const [checking, setChecking] = createSignal(false);
	const [result, setResult] = createSignal<{
		failed: boolean;
		message: string;
	} | null>(null);

	const checkNow = async () => {
		setResult(null);
		setChecking(true);
		try {
			// A newer version opens the update dialog.
			const update = await checkForUpdateNow();
			setResult({
				failed: false,
				message: update
					? `Version ${update.version} is available.`
					: "You have the latest version.",
			});
		} catch (e) {
			setResult({ failed: true, message: extractError(e).message });
		} finally {
			setChecking(false);
		}
	};

	return (
		<div>
			<Section
				title="Updates"
				description="New versions come from the project's GitHub releases. Nothing is downloaded or installed until you accept it."
			>
				<CheckboxRow
					checked={props.checkForUpdates}
					onChange={props.onCheckForUpdatesChange}
					label="Check for updates on startup"
				/>
				<FormField
					label="Installed version"
					hint={result()?.failed ? undefined : result()?.message}
					error={result()?.failed ? result()?.message : undefined}
				>
					<span class="settings-general__version-number">
						{version() ?? "Unknown"}
					</span>
					<Button disabled={checking()} onClick={() => void checkNow()}>
						{checking() ? "Checking…" : "Check now"}
					</Button>
				</FormField>
			</Section>
		</div>
	);
}
