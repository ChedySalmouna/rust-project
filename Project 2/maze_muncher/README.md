# Maze Muncher

A small maze game in Rust with a **Dioxus** GUI. You are a hamster 🐹: eat the seeds,
open the exit, and avoid the spider 🕷️. Fully offline. Rust practical assignment 2.

```
cargo run     # play (the first build takes a few minutes)
```

**Modes:** 🏁 Classic (3 lives, eat 60% to open the exit) · ⏱ Speed Run (beat the clock, seeds add time).
**Food:** seed 10 · ⭐ star 50 + double points for 6 s (the spider becomes edible, +400) · 🍒 cherry 200.
**Eat X and something happens:** 25% → cherry · 60% → exit opens (Speed Run: 50% → +3 s) · 75% → cherry · 100% → +500.
10 seeds in a row → combo bonus.

## Files

| File | What |
|---|---|
| `src/game.rs` | the game rules - **all 8 techniques are here** |
| `src/main.rs` | the window: board, side panel, menus, keys, sounds |
| `src/levels.txt` | the 3 level maps (`#` wall, `.` seed, `o` star, `S` start, `E` exit) |
| `src/style.css`, `src/sounds.js` | look and sound effects |

## Where the required techniques are (`src/game.rs`)

Each one sits between a `START OF TECHNIQUE n` line and an `END OF TECHNIQUE n` line. Press Ctrl+F and search "START OF" to jump between them. The line numbers below are where each START line is.

| # | Technique | Line | What it does |
|---|---|---|---|
| 1 | Phantom types | 68 | `Maze<Building>` can get floor added, `Maze<Ready>` can be walked on; `finish()` turns one into the other. |
| 2 | macro_rules! | 144 | `define_items!` writes the `Item` enum (seed, star, cherry) and its functions from one line per item. |
| 3 | TryFrom | 49, 202 | Key name → `Dir`; level map character → `Cell`. |
| 4 | Error handling | 169, 236, 287 | Own `GameError` type; `Level::parse` and `HighScores::load` return `Result` and use `?`. |
| 5 | while let | 123 | `distances()`: `while let Some(p) = queue.pop_front()` (breadth-first search). |
| 6 | Closures | 362, 476 | Milestone conditions like `\|e, t\| e * 4 >= t`; `award` doubles points while powered. |
| 7 | Higher-order functions | 352, 508, 563 | `milestone()` takes a function; `filter`/`map`/`filter_map`; spider uses `min_by_key`/`max_by_key`. |
| 8 | Arc | 307 | `PowerTimer`: a thread counts the power-up down, sharing the counter with the game through `Arc`. |
