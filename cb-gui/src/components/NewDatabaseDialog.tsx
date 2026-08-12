import { createSignal, Show, onMount, onCleanup } from 'solid-js';
import { TextField } from '@kobalte/core/text-field';
import { extractError } from '../commands';
import { StatusMessage } from './ui/StatusMessage';
import './NewDatabaseDialog.css';

interface NewDatabaseDialogProps {
  path: string;
  onCreate: (name: string) => Promise<void>;
  onClose: () => void;
}

export function NewDatabaseDialog(props: NewDatabaseDialogProps) {
  const [name, setName] = createSignal('');
  const [creating, setCreating] = createSignal(false);
  const [error, setError] = createSignal<string | null>(null);

  onMount(() => {
    const keyHandler = (e: KeyboardEvent) => {
      if (e.key === 'Escape') props.onClose();
    };
    window.addEventListener('keydown', keyHandler);
    onCleanup(() => window.removeEventListener('keydown', keyHandler));
  });

  const submit = async () => {
    const trimmed = name().trim();
    if (!trimmed || creating()) return;
    setCreating(true);
    setError(null);
    try {
      await props.onCreate(trimmed);
    } catch (e) {
      setError(extractError(e).message);
      setCreating(false);
    }
  };

  return (
    <div class="new-db-dialog__overlay" onClick={props.onClose}>
      <div class="new-db-dialog" onClick={(e) => e.stopPropagation()}>
        <div class="new-db-dialog__body">
          <h2 class="new-db-dialog__title">New database</h2>
          <p class="new-db-dialog__path">Create in: {props.path}</p>
          <TextField
            class="new-db-dialog__field"
            value={name()}
            onChange={setName}
            disabled={creating()}
          >
            <TextField.Label class="new-db-dialog__label">Name</TextField.Label>
            <TextField.Input
              class="new-db-dialog__input"
              placeholder="database name"
              ref={(el: HTMLInputElement) => el?.focus()}
              onKeyDown={(e: KeyboardEvent) => {
                if (e.key === 'Enter') submit();
              }}
            />
          </TextField>
          <Show when={error()}>
            <StatusMessage variant="danger" class="status-message--inline">{error()}</StatusMessage>
          </Show>
        </div>
        <div class="new-db-dialog__footer">
          <button class="new-db-dialog__button new-db-dialog__button--cancel" onClick={props.onClose} disabled={creating()}>
            Cancel
          </button>
          <button
            class="new-db-dialog__button new-db-dialog__button--confirm"
            onClick={submit}
            disabled={creating() || !name().trim()}
          >
            {creating() ? 'Creating...' : 'Create'}
          </button>
        </div>
      </div>
    </div>
  );
}
