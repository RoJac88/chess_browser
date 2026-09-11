import { commands as gen } from "../bindings";
import { fromRaw, fromResult } from "./error";
import type {
	Tracker,
	TrackerCapabilities,
	TrackerInput,
	TrackerProvider,
	TrackerResourceType,
} from "./types";

export function listTrackers(): Promise<Tracker[]> {
	return fromResult(gen.listTrackers());
}

export function createTracker(input: TrackerInput): Promise<Tracker> {
	return fromResult(gen.createTracker(input));
}

export function updateTracker(
	id: number,
	input: TrackerInput,
): Promise<Tracker> {
	return fromResult(gen.updateTracker(id, input));
}

export function deleteTracker(id: number): Promise<void> {
	return fromResult(gen.deleteTracker(id)).then(() => {});
}

export function associateTracker(id: number, dbPath: string): Promise<void> {
	return fromResult(gen.associateTracker(id, dbPath)).then(() => {});
}

export function disassociateTracker(id: number, dbPath: string): Promise<void> {
	return fromResult(gen.disassociateTracker(id, dbPath)).then(() => {});
}

export function getTrackerCapabilities(
	provider: TrackerProvider,
	resource: TrackerResourceType,
): Promise<TrackerCapabilities> {
	return fromRaw(gen.getTrackerCapabilities(provider, resource));
}
