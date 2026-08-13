import { createSignal, Show } from 'solid-js';
import { TextField } from '@kobalte/core/text-field';
import { extractError } from '../commands';
import { Modal } from './ui/Modal';
import { Button } from './ui/Button';
import { StatusMessage } from './ui/StatusMessage';

interface NameInputDialogProps {
  title: string;
  submitLabel: string;
  submittingLabel: string;
  placeholder: string;
  path: string;
  onCreate: (name: string) => Promise<void>;
  onClose: () => void;
}

export function NameInputDialog(props: NameInputDialogProps) {
  const [name, setName] = createSignal('');
  const [creating, setCreating] = createSignal(false);
  const [error, setError] = createSignal<string | null>(null);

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
    <Modal onClose={props.onClose} busy={creating()}>
      <div class="dialog__body">
        <h2 class="dialog__title">{props.title}</h2>
        <p class="dialog__path">Create in: {props.path}</p>
        <TextField class="form-field" value={name()} onChange={setName} disabled={creating()}>
          <TextField.Label class="form-field__label">Name</TextField.Label>
          <TextField.Input
            class="text-input"
            placeholder={props.placeholder}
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
      <div class="dialog__footer">
        <Button variant="cancel" onClick={props.onClose} disabled={creating()}>
          Cancel
        </Button>
        <Button variant="primary" onClick={submit} disabled={creating() || !name().trim()}>
          {creating() ? props.submittingLabel : props.submitLabel}
        </Button>
      </div>
    </Modal>
  );
}
