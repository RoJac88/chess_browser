export type NagCategoryId = 'move_assessment' | 'positional_eval' | 'time_trouble' | 'other';
export type NagGroupKind = 'single' | 'multi';

export interface NagOption {
  nag: number;
  label: string;
  symbol?: string;
}

export interface NagCategory {
  id: NagCategoryId;
  title: string;
  conflictNoun: string;
  kind: NagGroupKind;
  options: NagOption[];
}

export const NAG_CATEGORIES: NagCategory[] = [
  {
    id: 'move_assessment',
    title: 'Move assessment',
    conflictNoun: 'move-assessment',
    kind: 'single',
    options: [
      { nag: 1, symbol: '!', label: 'good move' },
      { nag: 2, symbol: '?', label: 'mistake' },
      { nag: 3, symbol: '!!', label: 'very good move' },
      { nag: 4, symbol: '??', label: 'blunder' },
      { nag: 5, symbol: '!?', label: 'interesting move' },
      { nag: 6, symbol: '?!', label: 'dubious move' },
      { nag: 7, symbol: '\u25A1', label: 'forced move' },
      { nag: 8, label: 'singular move' },
      { nag: 9, label: 'worst move' },
    ],
  },
  {
    id: 'positional_eval',
    title: 'Position evaluation',
    conflictNoun: 'position-evaluation',
    kind: 'single',
    options: [
      { nag: 10, symbol: '=', label: 'drawish position' },
      { nag: 11, label: 'equal chances, quiet' },
      { nag: 12, label: 'equal chances, active' },
      { nag: 13, symbol: '\u221E', label: 'unclear position' },
      { nag: 14, symbol: '\u2A72', label: 'White slightly better' },
      { nag: 15, symbol: '\u2A71', label: 'Black slightly better' },
      { nag: 16, symbol: '\u00B1', label: 'White is better' },
      { nag: 17, symbol: '\u2213', label: 'Black is better' },
      { nag: 18, symbol: '+\u2212', label: 'White has a decisive advantage' },
      { nag: 19, symbol: '\u2212+', label: 'Black has a decisive advantage' },
      { nag: 20, label: 'White has a crushing advantage' },
      { nag: 21, label: 'Black has a crushing advantage' },
    ],
  },
  {
    id: 'time_trouble',
    title: 'Time trouble',
    conflictNoun: 'time-trouble',
    kind: 'multi',
    options: [
      { nag: 136, label: 'White in time trouble' },
      { nag: 137, label: 'Black in time trouble' },
      { nag: 138, label: 'White in serious time trouble' },
      { nag: 139, label: 'Black in serious time trouble' },
    ],
  },
  {
    id: 'other',
    title: 'Other',
    conflictNoun: 'other',
    kind: 'multi',
    options: [
      { nag: 22, label: 'White zugzwang' },
      { nag: 23, label: 'Black zugzwang' },
      { nag: 36, label: 'White has the initiative' },
      { nag: 37, label: 'Black has the initiative' },
      { nag: 40, label: 'White has the attack' },
      { nag: 41, label: 'Black has the attack' },
      { nag: 42, label: 'White has compensation' },
      { nag: 43, label: 'Black has compensation' },
      { nag: 140, label: 'White has an idea' },
      { nag: 141, label: 'Black has an idea' },
      { nag: 146, label: 'novelty' },
    ],
  },
];

export function nagCategoryId(nag: number): NagCategoryId {
  if (nag >= 1 && nag <= 9) return 'move_assessment';
  if (nag >= 10 && nag <= 21) return 'positional_eval';
  if (nag >= 136 && nag <= 139) return 'time_trouble';
  return 'other';
}

export function categoryById(id: NagCategoryId): NagCategory {
  return NAG_CATEGORIES.find((c) => c.id === id)!;
}

export function categoryMembers(
  category: NagCategory,
  nags: Iterable<number>
): number[] {
  const result: number[] = [];
  for (const nag of nags) {
    if (nagCategoryId(nag) === category.id) result.push(nag);
  }
  return result;
}

export function optionsForCategory(
  category: NagCategory,
  presentNags: number[]
): NagOption[] {
  if (category.id !== 'other') return category.options;
  const curated = new Set(category.options.map((o) => o.nag));
  const extras: NagOption[] = [];
  for (const nag of presentNags) {
    if (nagCategoryId(nag) !== 'other') continue;
    if (curated.has(nag)) continue;
    extras.push({ nag, label: `NAG ${nag}` });
  }
  return [...category.options, ...extras];
}
