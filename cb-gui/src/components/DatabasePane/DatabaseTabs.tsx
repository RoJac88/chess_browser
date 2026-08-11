import { TabsBar } from '../ui/TabsBar';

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
    <TabsBar
      value={props.value}
      onChange={(tab) => props.onChange(tab as DatabaseTab)}
      tabs={tabs()}
    />
  );
}
