import { extractError } from "../commands";
import { showError } from "../notify";

export async function optimisticSave<T>(
	previous: T,
	next: T,
	save: (value: T) => Promise<void>,
	onApply: (value: T) => void,
	errorTitle: string,
): Promise<boolean> {
	onApply(next);
	try {
		await save(next);
		return true;
	} catch (e) {
		onApply(previous);
		showError(errorTitle, extractError(e).message);
		return false;
	}
}
