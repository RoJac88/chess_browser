import type { IconProps } from "solid-icons";
import {
	FaRegularCopy,
	FaSolidAnglesLeft,
	FaSolidAnglesRight,
	FaSolidArrowDown,
	FaSolidArrowLeft,
	FaSolidArrowRightArrowLeft,
	FaSolidArrowRotateLeft,
	FaSolidArrowRotateRight,
	FaSolidArrowUp,
	FaSolidArrowUpRightFromSquare,
	FaSolidBackward,
	FaSolidBackwardStep,
	FaSolidChessBoard,
	FaSolidChessKnight,
	FaSolidChevronDown,
	FaSolidChevronLeft,
	FaSolidChevronRight,
	FaSolidCircleExclamation,
	FaSolidCircleInfo,
	FaSolidClipboard,
	FaSolidClock,
	FaSolidCode,
	FaSolidDatabase,
	FaSolidDrawPolygon,
	FaSolidEraser,
	FaSolidEyeSlash,
	FaSolidFileLines,
	FaSolidFilter,
	FaSolidFilterCircleXmark,
	FaSolidFloppyDisk,
	FaSolidFolder,
	FaSolidForward,
	FaSolidForwardStep,
	FaSolidGear,
	FaSolidHandPointer,
	FaSolidKeyboard,
	FaSolidListCheck,
	FaSolidLock,
	FaSolidMagnifyingGlass,
	FaSolidMagnifyingGlassChart,
	FaSolidMicrochip,
	FaSolidPalette,
	FaSolidPaste,
	FaSolidPause,
	FaSolidPenToSquare,
	FaSolidPlay,
	FaSolidPlus,
	FaSolidSliders,
	FaSolidSort,
	FaSolidStar,
	FaSolidTable,
	FaSolidTowerBroadcast,
	FaSolidTrash,
	FaSolidTriangleExclamation,
	FaSolidWrench,
	FaSolidXmark,
} from "solid-icons/fa";
import { TiPin } from "solid-icons/ti";

export function FilterIcon(props: IconProps) {
	return <FaSolidFilter {...props} />;
}

export function ClearFilterIcon(props: IconProps) {
	return <FaSolidFilterCircleXmark {...props} />;
}

export function NewGameIcon(props: IconProps) {
	return <FaSolidPlus {...props} />;
}

export function OpenGameIcon(props: IconProps) {
	return <FaSolidChessKnight {...props} />;
}

export function CopyIcon(props: IconProps) {
	return <FaRegularCopy {...props} />;
}

export function PasteIcon(props: IconProps) {
	return <FaSolidPaste {...props} />;
}

export function DeleteIcon(props: IconProps) {
	return <FaSolidTrash {...props} />;
}

export function SearchIcon(props: IconProps) {
	return <FaSolidMagnifyingGlass {...props} />;
}

export function ChevronDownIcon(props: IconProps) {
	return <FaSolidChevronDown {...props} />;
}

export function ChevronLeftIcon(props: IconProps) {
	return <FaSolidChevronLeft {...props} />;
}

export function ChevronRightIcon(props: IconProps) {
	return <FaSolidChevronRight {...props} />;
}

export function TasksIcon(props: IconProps) {
	return <FaSolidListCheck {...props} />;
}

export function CloseIcon(props: IconProps) {
	return <FaSolidXmark {...props} />;
}

export function CodeIcon(props: IconProps) {
	return <FaSolidCode {...props} />;
}

export function EditIcon(props: IconProps) {
	return <FaSolidPenToSquare {...props} />;
}

export function LockIcon(props: IconProps) {
	return <FaSolidLock {...props} />;
}

export function ErrorIcon(props: IconProps) {
	return <FaSolidCircleExclamation {...props} />;
}

export function SaveIcon(props: IconProps) {
	return <FaSolidFloppyDisk {...props} />;
}

export function UndoIcon(props: IconProps) {
	return <FaSolidArrowRotateLeft {...props} />;
}

export function RedoIcon(props: IconProps) {
	return <FaSolidArrowRotateRight {...props} />;
}

export function RefreshIcon(props: IconProps) {
	return <FaSolidArrowRotateRight {...props} />;
}

export function EraserIcon(props: IconProps) {
	return <FaSolidEraser {...props} />;
}

export function ArrowUpIcon(props: IconProps) {
	return <FaSolidArrowUp {...props} />;
}

export function ArrowDownIcon(props: IconProps) {
	return <FaSolidArrowDown {...props} />;
}

export function ArrowLeftIcon(props: IconProps) {
	return <FaSolidArrowLeft {...props} />;
}

export function ExternalLinkIcon(props: IconProps) {
	return <FaSolidArrowUpRightFromSquare {...props} />;
}

export function EyeSlashIcon(props: IconProps) {
	return <FaSolidEyeSlash {...props} />;
}

export function ClockIcon(props: IconProps) {
	return <FaSolidClock {...props} />;
}

export function InfoIcon(props: IconProps) {
	return <FaSolidCircleInfo {...props} />;
}

export function SortIcon(props: IconProps) {
	return <FaSolidSort {...props} />;
}

export function ChessIcon(props: IconProps) {
	return <FaSolidChessKnight {...props} />;
}

export function DatabaseIcon(props: IconProps) {
	return <FaSolidDatabase {...props} />;
}

export function ChessbaseIcon(props: IconProps) {
	const size = () => (typeof props.size === "number" ? props.size : 16);
	return (
		<img
			src="/icons/chessbase.svg"
			width={size()}
			height={size()}
			alt=""
			draggable={false}
		/>
	);
}

export function DrawingIcon(props: IconProps) {
	return <FaSolidDrawPolygon {...props} />;
}

export function DirectoryIcon(props: IconProps) {
	return <FaSolidFolder {...props} />;
}

export function PgnFileIcon(props: IconProps) {
	return <FaSolidFileLines {...props} />;
}

export function ExecutableIcon(props: IconProps) {
	return <FaSolidCode {...props} />;
}

export function StarIcon(props: IconProps) {
	return <FaSolidStar {...props} />;
}

export function PinIcon(props: IconProps) {
	return <TiPin {...props} />;
}

export function ClipboardIcon(props: IconProps) {
	return <FaSolidClipboard {...props} />;
}

export function ClipboardPlusIcon(props: IconProps) {
	const size = () => (typeof props.size === "number" ? props.size : 16);
	return (
		<span
			style={{
				position: "relative",
				display: "inline-flex",
				width: `${size()}px`,
				height: `${size()}px`,
			}}
		>
			<FaSolidClipboard {...props} />
			<span
				style={{
					position: "absolute",
					right: "-2px",
					bottom: "-2px",
					display: "inline-flex",
				}}
			>
				<FaSolidPlus size={Math.max(8, size() * 0.5)} color="currentColor" />
			</span>
		</span>
	);
}

function databaseBadgeIcon(
	props: IconProps,
	BadgeIcon: (p: IconProps) => import("solid-js").JSX.Element,
) {
	const size = typeof props.size === "number" ? props.size : 20;
	const badgeSize = Math.round(size * 0.55);
	return (
		<span
			style={{
				position: "relative",
				display: "inline-flex",
				width: `${size}px`,
				height: `${size}px`,
				"align-items": "center",
				"justify-content": "center",
			}}
		>
			<FaSolidDatabase size={size} color="currentColor" />
			<span
				style={{
					position: "absolute",
					right: "-4px",
					bottom: "-4px",
					display: "inline-flex",
					"align-items": "center",
					"justify-content": "center",
					width: `${badgeSize + 4}px`,
					height: `${badgeSize + 4}px`,
					"border-radius": "50%",
					background: "var(--color-bg-secondary)",
					border: "1px solid var(--color-border)",
				}}
			>
				<BadgeIcon size={badgeSize} color="currentColor" />
			</span>
		</span>
	);
}

export function DatabaseImportIcon(props: IconProps) {
	return databaseBadgeIcon(props, FaSolidArrowDown);
}

export function DatabaseExportIcon(props: IconProps) {
	return databaseBadgeIcon(props, FaSolidArrowUp);
}

export function GearIcon(props: IconProps) {
	return <FaSolidGear {...props} />;
}

export function PauseIcon(props: IconProps) {
	return <FaSolidPause {...props} />;
}

export function PlayIcon(props: IconProps) {
	return <FaSolidPlay {...props} />;
}

export function PaletteIcon(props: IconProps) {
	return <FaSolidPalette {...props} />;
}

export function SlidersIcon(props: IconProps) {
	return <FaSolidSliders {...props} />;
}

export function WrenchIcon(props: IconProps) {
	return <FaSolidWrench {...props} />;
}

export function MoveIcon(props: IconProps) {
	return <FaSolidArrowRightArrowLeft {...props} />;
}

export function AnalyzeIcon(props: IconProps) {
	return <FaSolidMagnifyingGlassChart {...props} />;
}

export function EngineIcon(props: IconProps) {
	return <FaSolidMicrochip {...props} />;
}

export function TrackersIcon(props: IconProps) {
	return <FaSolidTowerBroadcast {...props} />;
}

export function BackwardStepIcon(props: IconProps) {
	return <FaSolidBackwardStep {...props} />;
}

export function BackwardIcon(props: IconProps) {
	return <FaSolidBackward {...props} />;
}

export function ForwardIcon(props: IconProps) {
	return <FaSolidForward {...props} />;
}

export function ForwardStepIcon(props: IconProps) {
	return <FaSolidForwardStep {...props} />;
}

/** Playlist navigation (previous/next game in list): double chevrons to
 * distinguish from the single-step move navigation icons. */
export function PrevGameIcon(props: IconProps) {
	return <FaSolidAnglesLeft {...props} />;
}

export function NextGameIcon(props: IconProps) {
	return <FaSolidAnglesRight {...props} />;
}

export function HandIcon(props: IconProps) {
	return <FaSolidHandPointer {...props} />;
}

export function BoardEditorIcon(props: IconProps) {
	return <FaSolidChessBoard {...props} />;
}

export function KeyboardIcon(props: IconProps) {
	return <FaSolidKeyboard {...props} />;
}

export function AddIcon(props: IconProps) {
	return <FaSolidPlus {...props} />;
}

export function WarningIcon(props: IconProps) {
	return <FaSolidTriangleExclamation {...props} />;
}

export function CrosstableIcon(props: IconProps) {
	return <FaSolidTable {...props} />;
}
