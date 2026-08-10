import { For } from 'solid-js';
import './DatabaseTabs.css';

export type DatabaseTab = 'games' | 'players' | 'events';

interface DatabaseTabsProps {
  value: DatabaseTab;
  onChange: (tab: DatabaseTab) => void;
  availableTabs?: DatabaseTab[];
}

const TABS: { id: DatabaseTab; label: string }[] = [
  { id: 'games', label: 'Games' },
  { id: 'players', label: 'Players' },
  { id: 'events', label: 'Events' },
];

export function DatabaseTabs(props: DatabaseTabsProps) {
  const tabs = () => {
    const available = props.availableTabs ?? null;
    return available ? TABS.filter((t) => available.includes(t.id)) : TABS;
  };
  return (
    <div class="database-tabs" role="tablist">
      <For each={tabs()}>
        {(tab) => (
          <button
            type="button"
            role="tab"
            class="database-tabs__trigger"
            classList={{ 'database-tabs__trigger--active': props.value === tab.id }}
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
