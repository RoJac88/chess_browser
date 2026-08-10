import type { GameRecord } from '../types';

function createRng(seed: number) {
  let s = seed | 0;
  return () => {
    s = (s * 1664525 + 1013904223) | 0;
    return (s >>> 0) / 4294967296;
  };
}

function randInt(rng: () => number, min: number, max: number): number {
  return Math.floor(rng() * (max - min + 1)) + min;
}

function pick<T>(rng: () => number, arr: T[]): T {
  return arr[Math.floor(rng() * arr.length)];
}

const PLAYERS = [
  'Carlsen, Magnus', 'Ding, Liren', 'Nakamura, Hikaru', 'Caruana, Fabiano',
  'Nepomniachtchi, Ian', 'So, Wesley', 'Giri, Anish', 'Firouzja, Alireza',
  'Aronian, Levon', 'Radjabov, Teimour', 'Mamedyarov, Shakhriyar',
  'Grischuk, Alexander', 'Vachier-Lagrave, Maxime', 'Kramnik, Vladimir',
  'Topalov, Veselin', 'Anand, Viswanathan', 'Ivanchuk, Vassily',
  'Svidler, Peter', 'Karjakin, Sergey', 'Dominguez, Leinier',
];

const EVENTS = [
  'Tata Steel Chess', 'Norway Chess', 'Sinquefield Cup',
  'Grenke Chess Classic', 'Shamkir Chess', 'London Chess Classic',
  'FIDE Candidates', 'World Blitz Championship', 'US Chess Championship',
  'European Individual Championship',
];

const SITES = [
  'Wijk aan Zee NED', 'Stavanger NOR', 'St. Louis USA',
  'Karlsruhe GER', 'Shamkir AZE', 'London ENG',
  'Madrid ESP', 'Moscow RUS', 'Saint Louis USA',
  'Yerevan ARM',
];

const RESULTS = ['1-0', '0-1', '1/2-1/2', '*'] as const;
const RESULT_WEIGHTS = [0.34, 0.29, 0.32, 0.05];

function weightedResult(rng: () => number): '1-0' | '0-1' | '1/2-1/2' | '*' {
  const r = rng();
  let acc = 0;
  for (let i = 0; i < RESULT_WEIGHTS.length; i++) {
    acc += RESULT_WEIGHTS[i];
    if (r < acc) return RESULTS[i];
  }
  return '*';
}

function formatDate(year: number, month: number | null, day: number | null): string {
  const m = month != null ? String(month).padStart(2, '0') : '??';
  const d = day != null ? String(day).padStart(2, '0') : '??';
  return `${year}.${m}.${d}`;
}

const TOTAL = 50_000;
const rng = createRng(42);

export const MOCK_GAMES: GameRecord[] = Array.from({ length: TOTAL }, (_, i) => {
  const year = randInt(rng, 1990, 2024);
  const hasMonth = rng() > 0.05;
  const month = hasMonth ? randInt(rng, 1, 12) : null;
  const hasDay = hasMonth && rng() > 0.1;
  const day = hasDay ? randInt(rng, 1, 28) : null;
  const result = weightedResult(rng);
  const whiteElo = randInt(rng, 1800, 2850);
  const blackElo = randInt(rng, 1800, 2850);

  return {
    id: i,
    white: pick(rng, PLAYERS),
    black: pick(rng, PLAYERS),
    white_elo: whiteElo,
    black_elo: blackElo,
    event: pick(rng, EVENTS),
    site: pick(rng, SITES),
    date: formatDate(year, month, day),
    date_year: year,
    date_month: month,
    date_day: day,
    round: String(randInt(rng, 1, 12)),
    result,
    moves: randInt(rng, 20, 120),
    deleted: false,
  };
});
