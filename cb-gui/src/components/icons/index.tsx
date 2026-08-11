import {
  FaSolidArrowRotateLeft,
  FaSolidArrowRotateRight,
  FaSolidArrowRightArrowLeft,
  FaSolidArrowUp,
  FaSolidChessKnight,
  FaSolidClipboard,
  FaSolidDatabase,
  FaSolidEraser,
  FaSolidFileLines,
  FaSolidFilter,
  FaSolidFilterCircleXmark,
  FaSolidFloppyDisk,
  FaSolidFolder,
  FaSolidGear,
  FaSolidMagnifyingGlass,
  FaSolidPaste,
  FaSolidPlus,
  FaSolidStar,
  FaSolidTrash,
  FaSolidXmark,
  FaRegularCopy,
} from 'solid-icons/fa';
import type { IconProps } from 'solid-icons';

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

export function CloseIcon(props: IconProps) {
  return <FaSolidXmark {...props} />;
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

export function EraserIcon(props: IconProps) {
  return <FaSolidEraser {...props} />;
}

export function ArrowUpIcon(props: IconProps) {
  return <FaSolidArrowUp {...props} />;
}

export function ChessIcon(props: IconProps) {
  return <FaSolidChessKnight {...props} />;
}

export function DatabaseIcon(props: IconProps) {
  return <FaSolidDatabase {...props} />;
}

export function DirectoryIcon(props: IconProps) {
  return <FaSolidFolder {...props} />;
}

export function PgnFileIcon(props: IconProps) {
  return <FaSolidFileLines {...props} />;
}

export function StarIcon(props: IconProps) {
  return <FaSolidStar {...props} />;
}

export function PlusIcon(props: IconProps) {
  return <FaSolidPlus {...props} />;
}

export function ClipboardIcon(props: IconProps) {
  return <FaSolidClipboard {...props} />;
}

export function GearIcon(props: IconProps) {
  return <FaSolidGear {...props} />;
}

export function MoveIcon(props: IconProps) {
  return <FaSolidArrowRightArrowLeft {...props} />;
}
