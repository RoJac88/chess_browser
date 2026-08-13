import { createSignal, onMount, onCleanup, Show } from 'solid-js';
import { Modal } from '../ui/Modal';
import { Button } from '../ui/Button';
import './CommentDialog.css';

interface CommentDialogProps {
  moveLabel: string;
  initialComment: string;
  onSave: (text: string) => void;
  onCancel: () => void;
}

export function CommentDialog(props: CommentDialogProps) {
  const [text, setText] = createSignal(props.initialComment);

  function handleKeyDown(e: KeyboardEvent) {
    if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) {
      e.preventDefault();
      save();
    }
  }

  function save() {
    props.onSave(text());
  }

  onMount(() => {
    window.addEventListener('keydown', handleKeyDown);
    onCleanup(() => window.removeEventListener('keydown', handleKeyDown));
  });

  return (
    <Modal onClose={props.onCancel} class="comment-dialog" ariaLabel={`Comment on ${props.moveLabel}`}>
      <div class="comment-dialog__title">Comment on {props.moveLabel}</div>
      <textarea
        class="comment-dialog__input"
        value={text()}
        onInput={(e) => setText(e.currentTarget.value)}
        autofocus
        placeholder="Add a comment..."
      />
      <div class="comment-dialog__actions">
        <Button variant="primary" onClick={save}>
          Save
        </Button>
        <Button variant="cancel" onClick={props.onCancel}>
          Cancel
        </Button>
      </div>
      <Show when={text().trim() === '' && props.initialComment !== ''}>
        <div class="comment-dialog__hint">Clearing the text removes the comment.</div>
      </Show>
    </Modal>
  );
}
