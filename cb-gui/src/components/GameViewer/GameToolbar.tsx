import { FaSolidFloppyDisk } from 'solid-icons/fa';
import { FaRegularCopy } from 'solid-icons/fa';
import { FaSolidPaste } from 'solid-icons/fa';
import { FaSolidEraser } from 'solid-icons/fa';
import './GameToolbar.css';

interface GameToolbarProps {
  onSave: () => void;
}

export function GameToolbar(props: GameToolbarProps) {
  return (
    <div class="game-toolbar">
      <button class="game-toolbar__button" title="Save game" onClick={props.onSave}>
        <FaSolidFloppyDisk size={20} />
      </button>
      <button class="game-toolbar__button game-toolbar__button--disabled" title="Copy annotations" disabled>
        <FaRegularCopy size={20} />
      </button>
      <button class="game-toolbar__button game-toolbar__button--disabled" title="Paste annotations" disabled>
        <FaSolidPaste size={20} />
      </button>
      <button class="game-toolbar__button game-toolbar__button--disabled" title="Clear annotations" disabled>
        <FaSolidEraser size={20} />
      </button>
    </div>
  );
}
