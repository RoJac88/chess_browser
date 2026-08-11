import { For } from 'solid-js';
import './TabsBar.css';

export interface TabsBarTab {
  id: string;
  label: string;
}

interface TabsBarProps {
  value: string;
  onChange: (tab: string) => void;
  tabs: TabsBarTab[];
}

export function TabsBar(props: TabsBarProps) {
  return (
    <div class="tabs-bar" role="tablist">
      <For each={props.tabs}>
        {(tab) => (
          <button
            type="button"
            role="tab"
            class="tabs-bar__trigger"
            classList={{ 'tabs-bar__trigger--active': props.value === tab.id }}
            aria-selected={props.value === tab.id}
            onClick={() => props.onChange(tab.id)}
          >
            {tab.label}
          </button>
        )}
      </For>
    </div>
  );
}
