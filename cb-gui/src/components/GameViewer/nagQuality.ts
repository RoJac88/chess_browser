export type NagQuality =
  | 'blunder'
  | 'mistake'
  | 'inaccuracy'
  | 'interesting'
  | 'good'
  | 'brilliant'
  | 'other';

// Maps each move-assessment NAG to its visual quality category.
// Positional-eval, time-trouble, and unknown NAGs fall back to 'other'.
export function nagQuality(nag: number): NagQuality {
  switch (nag) {
    case 4:
      return 'blunder';
    case 2:
      return 'mistake';
    case 6:
      return 'inaccuracy';
    case 5:
      return 'interesting';
    case 1:
      return 'good';
    case 3:
      return 'brilliant';
    default:
      return 'other';
  }
}

const qualityPriority: Record<NagQuality, number> = {
  blunder: 6,
  mistake: 5,
  inaccuracy: 4,
  brilliant: 3,
  interesting: 2,
  good: 1,
  other: 0,
};

// Picks the strongest assessment among a move's nags. Returns undefined when
// the move has no meaningful quality NAG (e.g. only time-trouble/unknown NAGs).
export function primaryNagQuality(nags: number[]): NagQuality | undefined {
  let best: NagQuality | undefined;
  let bestPriority = 0;
  for (const nag of nags) {
    const quality = nagQuality(nag);
    const priority = qualityPriority[quality];
    if (priority > bestPriority) {
      best = quality;
      bestPriority = priority;
    }
  }
  return best !== undefined && best !== 'other' ? best : undefined;
}
