import type { JSX } from "solid-js";
import type { FsEntry } from "../commands";
import { toolbarIconSize } from "../uiPreferences";
import {
	ChessbaseIcon,
	DatabaseIcon,
	DirectoryIcon,
	ExecutableIcon,
	PgnFileIcon,
} from "./icons";

interface FileEntryIconProps {
	type: FsEntry["entry_type"];
}

export function FileEntryIcon(props: FileEntryIconProps): JSX.Element {
	switch (props.type) {
		case "database":
			return <DatabaseIcon size={toolbarIconSize(14)} />;
		case "chessbase":
			return <ChessbaseIcon size={toolbarIconSize(14)} />;
		case "directory":
			return <DirectoryIcon size={toolbarIconSize(14)} />;
		case "pgn_file":
			return <PgnFileIcon size={toolbarIconSize(14)} />;
		case "executable":
			return <ExecutableIcon size={toolbarIconSize(14)} />;
	}
}
