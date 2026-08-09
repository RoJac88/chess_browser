import { createSignal, For, onMount, onCleanup } from 'solid-js';
import { NagToggleGroup } from './NagToggleGroup';
import {
  NAG_CATEGORIES,
  categoryMembers,
  nagCategoryId,
  optionsForCategory,
  type NagCategory,
  type NagCategoryId,
} from './nagCategories';
import { nagSymbolStr } from './nagSymbols';
import './AnnotationDialog.css';

interface AnnotationDialogProps {
  moveLabel: string;
  initialNags: number[];
  onSave: (nags: number[]) => void;
  onCancel: () => void;
}

function sortedUnique(nags: Iterable<number>): number[] {
  return [...new Set(nags)].sort((a, b) => a - b);
}

function initialCollapsedState(initialNags: number[]): Record<NagCategoryId, boolean> {
  const state: Record<NagCategoryId, boolean> = {
    move_assessment: true,
    positional_eval: true,
    time_trouble: true,
    other: true,
  };
  for (const category of NAG_CATEGORIES) {
    if (category.kind === 'single' && categoryMembers(category, initialNags).length > 1) {
      state[category.id] = false;
    }
  }
  return state;
}

function conflictHint(category: NagCategory, members: number[]): string {
  const glyphs = members.map((n) => nagSymbolStr(n) || `$${n}`).join(', ');
  return `Imported game has multiple ${category.conflictNoun} NAGs (${glyphs}). Click one to keep only it.`;
}

export function AnnotationDialog(props: AnnotationDialogProps) {
  const [workingNags, setWorkingNags] = createSignal<number[]>(
    sortedUnique(props.initialNags)
  );
  const [collapsed, setCollapsed] = createSignal<Record<NagCategoryId, boolean>>(
    initialCollapsedState(props.initialNags)
  );

  function handleOptionClick(category: NagCategory, nag: number) {
    const current = workingNags();

    if (category.kind === 'multi') {
      setWorkingNags(
        current.includes(nag)
          ? current.filter((n) => n !== nag)
          : sortedUnique([...current, nag])
      );
      return;
    }

    // Single-select group: a non-collapsed group holds conflicting NAGs from
    // the import. The first click replaces the whole category with just the
    // clicked NAG and collapses the group to normal single-select behaviour.
    if (!collapsed()[category.id]) {
      setWorkingNags(
        sortedUnique([
          ...current.filter((n) => nagCategoryId(n) !== category.id),
          nag,
        ])
      );
      setCollapsed((prev) => ({ ...prev, [category.id]: true }));
      return;
    }

    // Normal single-select: clicking the active NAG deselects it, clicking
    // another moves the selection (replacing this category's NAGs only).
    if (current.includes(nag)) {
      setWorkingNags(current.filter((n) => n !== nag));
    } else {
      setWorkingNags(
        sortedUnique([
          ...current.filter((n) => nagCategoryId(n) !== category.id),
          nag,
        ])
      );
    }
  }

  function handleKeyDown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      props.onCancel();
    } else if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) {
      e.preventDefault();
      props.onSave(workingNags());
    }
  }

  onMount(() => {
    window.addEventListener('keydown', handleKeyDown);
    onCleanup(() => window.removeEventListener('keydown', handleKeyDown));
  });

  return (
    <div class="annotation-dialog__overlay" onClick={props.onCancel}>
      <div
        class="annotation-dialog"
        onClick={(e) => e.stopPropagation()}
        role="dialog"
        aria-label={`Annotations on ${props.moveLabel}`}
      >
        <div class="annotation-dialog__title">
          Annotations on {props.moveLabel}
        </div>
        <div class="annotation-dialog__body">
          <For each={NAG_CATEGORIES}>
            {(category) => {
              const members = categoryMembers(category, workingNags());
              const conflict = category.kind === 'single' && !collapsed()[category.id];
              const options = optionsForCategory(category, workingNags());
              return (
                <NagToggleGroup
                  category={category}
                  options={options}
                  selected={members}
                  conflict={conflict}
                  conflictHint={conflict ? conflictHint(category, members) : ''}
                  onClick={(nag) => handleOptionClick(category, nag)}
                />
              );
            }}
          </For>
        </div>
        <div class="annotation-dialog__hint">
          NAGs are stored as-is; the checkbox-style groups only shape what you can edit.
        </div>
        <div class="annotation-dialog__actions">
          <button
            class="annotation-dialog__button annotation-dialog__button--danger"
            onClick={() => setWorkingNags([])}
          >
            Remove all
          </button>
          <span class="annotation-dialog__spacer" />
          <button
            class="annotation-dialog__button"
            onClick={props.onCancel}
          >
            Cancel
          </button>
          <button
            class="annotation-dialog__button annotation-dialog__button--primary"
            onClick={() => props.onSave(workingNags())}
          >
            Save
          </button>
        </div>
      </div>
    </div>
  );
}
