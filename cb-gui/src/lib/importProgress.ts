import type { ImportProgressDto } from "../commands";

const phaseOrder: Record<ImportProgressDto["phase"], number> = {
	opening: 0,
	parsing: 1,
	persisting: 2,
	completed: 3,
};

export function acceptImportProgress(
	current: ImportProgressDto | null | undefined,
	next: ImportProgressDto,
): ImportProgressDto {
	if (!current) return next;
	if (next.completedWork < current.completedWork) return current;
	if (
		next.completedWork === current.completedWork &&
		phaseOrder[next.phase] < phaseOrder[current.phase]
	) {
		return current;
	}
	return next;
}
