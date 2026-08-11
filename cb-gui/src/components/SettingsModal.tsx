import { onMount, onCleanup } from 'solid-js';
import { CloseIcon } from './icons';
import './SettingsModal.css';

interface SettingsModalProps {
  onClose: () => void;
}

export function SettingsModal(props: SettingsModalProps) {
  onMount(() => {
    const keyHandler = (e: KeyboardEvent) => {
      if (e.key === 'Escape') props.onClose();
    };
    window.addEventListener('keydown', keyHandler);
    onCleanup(() => window.removeEventListener('keydown', keyHandler));
  });

  return (
    <div class="settings-modal__overlay" onClick={props.onClose}>
      <div class="settings-modal" onClick={(e) => e.stopPropagation()}>
        <div class="settings-modal__header">
          <h2 class="settings-modal__title">Settings</h2>
          <button
            class="settings-modal__close"
            type="button"
            onClick={props.onClose}
            title="Close"
          >
            <CloseIcon size={14} />
          </button>
        </div>
        <div class="settings-modal__body">
          <p class="settings-modal__placeholder">Settings will appear here.</p>
        </div>
      </div>
    </div>
  );
}
