import { SaveIcon, UndoIcon, RedoIcon, CopyIcon, PasteIcon, EraserIcon } from '../icons';
import { toolbarIconSize } from '../../uiPreferences';
import './GameToolbar.css';

interface GameToolbarProps {
  onSave: () => void;
  onUndo: () => void;
  onRedo: () => void;
  canUndo: boolean;
  canRedo: boolean;
  onCopyGame: () => void;
  onPasteGame: () => void;
  onClearAnnotations: () => void;
}

export function GameToolbar(props: GameToolbarProps) {
  return (
    <div class="game-toolbar">
      <button class="game-toolbar__button" title="Save game" onClick={props.onSave}>
        <SaveIcon size={toolbarIconSize(20)} />
      </button>
      <button
        class="game-toolbar__button"
        classList={{ 'game-toolbar__button--disabled': !props.canUndo }}
        title="Undo (Ctrl+Z)"
        onClick={props.onUndo}
        disabled={!props.canUndo}
      >
        <UndoIcon size={toolbarIconSize(20)} />
      </button>
      <button
        class="game-toolbar__button"
        classList={{ 'game-toolbar__button--disabled': !props.canRedo }}
        title="Redo (Ctrl+Shift+Z)"
        onClick={props.onRedo}
        disabled={!props.canRedo}
      >
        <RedoIcon size={toolbarIconSize(20)} />
      </button>
      <button class="game-toolbar__button" title="Copy game (Ctrl+C)" onClick={props.onCopyGame}>
        <CopyIcon size={toolbarIconSize(20)} />
      </button>
      <button class="game-toolbar__button" title="Paste game (Ctrl+V)" onClick={props.onPasteGame}>
        <PasteIcon size={toolbarIconSize(20)} />
      </button>
      <button class="game-toolbar__button" title="Clear annotations" onClick={props.onClearAnnotations}>
        <EraserIcon size={toolbarIconSize(20)} />
      </button>
    </div>
  );
}
