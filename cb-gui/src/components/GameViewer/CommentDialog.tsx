import { createSignal, onMount, onCleanup, Show } from 'solid-js';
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
    if (e.key === 'Escape') {
      e.preventDefault();
      props.onCancel();
    } else if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) {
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
    <div class="comment-dialog__overlay" onClick={props.onCancel}>
      <div class="comment-dialog" onClick={(e) => e.stopPropagation()}>
        <div class="comment-dialog__title">Comment on {props.moveLabel}</div>
        <textarea
          class="comment-dialog__input"
          value={text()}
          onInput={(e) => setText(e.currentTarget.value)}
          autofocus
          placeholder="Add a comment..."
        />
        <div class="comment-dialog__actions">
          <button class="comment-dialog__button comment-dialog__button--primary" onClick={save}>
            Save
          </button>
          <button class="comment-dialog__button" onClick={props.onCancel}>
            Cancel
          </button>
        </div>
        <Show when={text().trim() === '' && props.initialComment !== ''}>
          <div class="comment-dialog__hint">Clearing the text removes the comment.</div>
        </Show>
      </div>
    </div>
  );
}
