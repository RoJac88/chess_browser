# Opening names

`a.tsv` to `e.tsv` are the opening names of the Lichess
[`chess-openings`](https://github.com/lichess-org/chess-openings) data set, copied unchanged
from commit `48a8c0e733facfdc9a3723fe882e51ec28014074` (2026-11-20). Each row is an ECO code,
an English name (`Family: Variation, Subvariation`) and the PGN move line that defines it; the
files follow the five ECO volumes.

`chess_browser_core/src/openings.rs` embeds them at compile time and keys each name by the
position its line reaches, so transpositions get the same name.

## License

The data set is in the public domain: its authors release it under the
[CC0 1.0 Public Domain Dedication](https://creativecommons.org/publicdomain/zero/1.0/).

## Updating

Replace the five files with the ones from a newer upstream commit and update the commit above.
Then run `cargo test -p chess_browser_core openings`: the tests check that every line still
parses and replays, and that every line fits within the classifier's search depth.
