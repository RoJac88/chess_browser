import { createSignal, createEffect } from 'solid-js';
import { TextField } from '@kobalte/core/text-field';
import { Tooltip } from '@kobalte/core/tooltip';
import { ArrowUpIcon } from './icons';
import { toolbarIconSize } from '../uiPreferences';
import './AddressBar.css';

interface AddressBarProps {
  path: string;
  error: string | null;
  onNavigate: (path: string) => void;
  onUp: () => void;
  upDisabled: boolean;
}

export function AddressBar(props: AddressBarProps) {
  const [inputValue, setInputValue] = createSignal(props.path);

  createEffect(() => {
    setInputValue(props.path);
  });

  const handleKeyDown = (e: KeyboardEvent) => {
    if (e.key === 'Enter') {
      props.onNavigate(inputValue());
    }
  };

  return (
    <div class="address-bar">
      <Tooltip>
        <Tooltip.Trigger
          class="address-bar__up-button"
          disabled={props.upDisabled}
          onClick={props.onUp}
          aria-label="Navigate up"
        >
          <ArrowUpIcon size={toolbarIconSize(14)} />
        </Tooltip.Trigger>
        <Tooltip.Portal>
          <Tooltip.Content class="address-bar__tooltip">
            Navigate up
          </Tooltip.Content>
        </Tooltip.Portal>
      </Tooltip>
      <TextField
        value={inputValue()}
        onChange={setInputValue}
        class="address-bar__field"
      >
        <TextField.Input
          class="address-bar__input"
          placeholder="Enter a path..."
          onKeyDown={handleKeyDown}
        />
      </TextField>
    </div>
  );
}
