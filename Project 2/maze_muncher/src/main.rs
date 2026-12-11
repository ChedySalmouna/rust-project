//! Maze Muncher - the window (Dioxus GUI). All game rules are in game.rs.
//! You are a hamster 🐹: eat the seeds, open the exit, avoid the spider 🕷️.

mod game;

use std::convert::TryFrom;
use std::rc::Rc;
use std::time::{Duration, Instant};

use dioxus::desktop::{Config, LogicalSize, WindowBuilder};
use dioxus::prelude::*;
use game::{level_names, Dir, Event, Game, HighScores, Item, Level, Mode, Outcome, Pos, LIVES, PERFECT_BONUS, POWER_MS, SPIDER_POINTS};

const SCORES_FILE: &str = "muncher_scores.txt";

/// Opens the game window.
fn main() {
    let window = WindowBuilder::new().with_title("Maze Muncher").with_inner_size(LogicalSize::new(1120.0, 760.0));
    dioxus::LaunchBuilder::desktop().with_cfg(Config::new().with_window(window).with_menu(None)).launch(App);
}

/// Plays a sound from sounds.js (generated with Web Audio, works offline).
fn sound(name: &str) {
    document::eval(&format!("window.sfx && window.sfx('{name}')"));
}

/// Pop-up text, its colour, and the sound for one game event.
fn feedback(e: &Event, g: &Game) -> (Option<String>, &'static str, Option<&'static str>) {
    match e {
        Event::Ate(Item::Cherry) => (Some("🍒 +200".into()), "pink", Some("cherry")),
        Event::Ate(_) => (None, "", Some("chomp")),
        Event::PowerUp => (Some("⭐ POWER! The spider is scared".into()), "gold", Some("star")),
        Event::Combo => (Some("🔥 10 in a row! Combo".into()), "orange", Some("combo")),
        Event::CherryAppeared => (Some("🍒 A cherry appeared!".into()), "pink", Some("appear")),
        Event::ExitOpened => (Some("🔓 The exit is open!".into()), "green", Some("exit")),
        Event::Perfect => (Some(format!("✨ Every seed eaten! +{PERFECT_BONUS}")), "gold", Some("star")),
        Event::TimeAdded => (Some("⏱ +3 s".into()), "green", Some("combo")),
        Event::Hit if g.mode == Mode::Classic => (Some(format!("🕷️ Caught! {} ❤ left", g.lives)), "red", Some("hit")),
        Event::Hit => (Some("🕷️ Caught! −5 s".into()), "red", Some("hit")),
        Event::AteSpider => (Some(format!("😋 Spider eaten! +{SPIDER_POINTS}")), "gold", Some("eat")),
        Event::Finished(s) => (None, "", Some(if s.outcome == Outcome::Cleared { "clear" } else { "over" })),
    }
}

/// The whole window: holds the game and draws the board and the side panel.
#[component]
fn App() -> Element {
    let mut level = use_signal(|| 0usize);
    let mut mode = use_signal(|| Mode::Classic);
    let mut game = use_signal(|| Game::new(Level::load(0), Mode::Classic));
    let names = use_hook(level_names);
    let count = names.len();
    let mut menu_open = use_signal(|| true);
    let mut toast = use_signal(|| None::<(String, &'static str, Instant)>);
    let mut scores = use_signal(|| HighScores::load(SCORES_FILE.as_ref()).unwrap_or_default());
    let mut new_best = use_signal(|| false);
    let mut muted = use_signal(|| false);
    let mut frame = use_signal(|| 0u64);
    let mut root = use_signal(|| None::<Rc<MountedData>>);

    // Puts keyboard focus back on the game (so arrow keys keep working after a click).
    let focus = move || {
        if let Some(el) = root.peek().clone() {
            spawn(async move { let _ = el.set_focus(true).await; });
        }
    };

    // Starts level `i` from scratch in the chosen mode.
    let mut load = move |i: usize| {
        level.set(i);
        game.set(Game::new(Level::load(i), *mode.peek()));
        toast.set(None);
        new_best.set(false);
    };

    // Turns game events into pop-ups and sounds, and saves the score at the end.
    let mut handle = move |events: Vec<Event>| {
        for e in events {
            let (text, colour, sfx) = feedback(&e, &game.peek());
            if let Some(text) = text {
                toast.set(Some((text, colour, Instant::now())));
            }
            if let (Some(name), false) = (sfx, *muted.peek()) {
                sound(name);
            }
            if let Event::Finished(summary) = e {
                let key = { let g = game.peek(); format!("{} {}", g.level.name, g.mode.label()) };
                let best = scores.write().submit(&key, summary.score);
                new_best.set(best);
                if let Err(err) = scores.peek().save(SCORES_FILE.as_ref()) {
                    toast.set(Some((err.to_string(), "red", Instant::now())));
                }
            }
        }
    };

    // Game clock (~16 times a second): spider moves, timers run, pop-ups expire.
    use_future(move || async move {
        let mut last_beep = u64::MAX;
        loop {
            tokio::time::sleep(Duration::from_millis(60)).await;
            frame += 1;
            if toast.peek().as_ref().is_some_and(|t| t.2.elapsed() > Duration::from_millis(1600)) {
                toast.set(None);
            }
            if *menu_open.peek() {
                continue;
            }
            let events = game.write().tick();
            handle(events);
            let seconds_left = { let g = game.peek(); (g.mode == Mode::SpeedRun && g.running()).then(|| g.time_left_ms() / 1000) };
            if let Some(s) = seconds_left.filter(|&s| s < 5 && s != last_beep) {
                last_beep = s;
                if !*muted.peek() { sound("tick"); }
            }
        }
    });

    // Keyboard: Enter on menus, arrow keys / WASD to move.
    let on_key = move |e: KeyboardEvent| {
        let key = e.key().to_string();
        let i = *level.peek(); // copy values out before `load` changes them
        if *menu_open.peek() {
            if key == "Enter" { menu_open.set(false); load(i); }
            return;
        }
        let finished = game.peek().finished;
        if let (Some(s), "Enter") = (finished, key.as_str()) {
            load(if s.outcome == Outcome::Cleared { (i + 1) % count } else { i });
        } else if let Ok(dir) = Dir::try_from(key.as_str()) {
            e.prevent_default();
            let events = game.write().step(dir);
            handle(events);
        }
    };

    // ---------------- what to draw ----------------
    let _ = frame(); // redraw on every clock tick
    let g = game.read();
    let maze = &g.level.maze;
    let (w, h) = (maze.width(), maze.height());
    let tile = (640 / w.max(h)).min(54);
    let power_ms = g.power_left_ms();
    let classic = g.mode == Mode::Classic;

    // (tile class, inner class, inner text) for every tile
    let mut tiles: Vec<(&str, String, &str)> = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let p = Pos { x, y };
            let spider = g.spider.as_ref().filter(|s| s.pos == p);
            tiles.push(if p == g.player {
                let base = if power_ms > 0 { "t floor glow" } else { "t floor" };
                (base, format!("hero{}", if g.invulnerable() { " blink" } else { "" }), "🐹")
            } else if let Some(s) = spider {
                let asleep = s.asleep_until.is_some();
                let mood = if asleep { " sleep" } else if power_ms > 1500 { " scared" } else if power_ms > 0 { " scared flash" } else { "" };
                ("t floor", format!("spider{mood}"), "🕷️")
            } else if classic && p == maze.exit() {
                ("t floor", if g.exit_open { "door open".into() } else { "door".into() }, if g.exit_open { "🚪" } else { "🔒" })
            } else if !maze.is_open(p) {
                ("t wall", String::new(), "")
            } else {
                match g.level.items.get(&p) {
                    Some(Item::Seed) => ("t floor", "seed".into(), ""),
                    Some(Item::Star) => ("t floor", "star".into(), "⭐"),
                    Some(Item::Cherry) => ("t floor", "fruit".into(), "🍒"),
                    None => ("t floor", String::new(), ""),
                }
            });
        }
    }

    let level_name = g.level.name.clone();
    let best = scores.read().best(&format!("{level_name} {}", g.mode.label()));
    let (score, eaten, total, lives, finished, started) = (g.score, g.eaten, g.total, g.lives, g.finished, g.running() || g.finished.is_some());
    let to_go = g.needed().saturating_sub(eaten);
    let (time_left, elapsed, par, label) = (g.time_left_ms(), g.elapsed_ms(), g.level.par, g.mode.label());
    drop(g);
    let current = *level.read();
    let secs = |ms: u64| format!("{:.1}", ms as f64 / 1000.0);

    rsx! {
        style { {include_str!("style.css")} }
        div {
            class: "root",
            tabindex: "0",
            onkeydown: on_key,
            onmounted: move |e| {
                document::eval(include_str!("sounds.js"));
                root.set(Some(e.data()));
                focus();
            },

            // ================= the board =================
            section { class: "stage",
                div { class: "board-wrap",
                    div {
                        class: if power_ms > 0 { "board powered" } else { "board" },
                        style: "grid-template-columns:repeat({w},{tile}px);grid-auto-rows:{tile}px;font-size:{tile * 6 / 10}px;",
                        for (base, inner, text) in tiles {
                            div { class: base, if !inner.is_empty() { span { class: "{inner}", "{text}" } } }
                        }
                    }
                    if let Some((text, colour, _)) = toast.read().clone() {
                        div { class: "toast {colour}", "{text}" }
                    }
                    if !started && !*menu_open.read() {
                        div { class: "ready", "Press an arrow key to start" }
                    }

                    // start menu: pick a mode
                    if *menu_open.read() {
                        div { class: "overlay",
                            div { class: "card",
                                h2 { "Maze Muncher" }
                                p { class: "dim", "🐹 You    🕷️ Avoid it" }
                                div { class: "modes",
                                    for m in Mode::ALL {
                                        button {
                                            class: "mode",
                                            onclick: move |_| { mode.set(m); menu_open.set(false); load(current); focus(); },
                                            b { "{m.label()}" }
                                            p { "{m.about()}" }
                                        }
                                    }
                                }
                                p { class: "hint", "Move with the arrow keys or WASD" }
                            }
                        }
                    }

                    // end of level
                    if let Some(s) = finished {
                        div { class: "overlay",
                            div { class: "card",
                                h2 { class: if s.outcome == Outcome::Cleared { "good" } else { "bad" },
                                    match s.outcome {
                                        Outcome::Cleared => "Level clear! 🎉",
                                        Outcome::OutOfLives => "The spider got you! 🕷️",
                                        Outcome::TimeUp => "Time's up! ⏰",
                                    }
                                }
                                p { class: "dim", "{level_name} · {label}" }
                                div { class: "breakdown",
                                    span { "Time" } b { if classic { "{s.seconds}s (par {par}s)" } else { "{s.seconds}s" } }
                                    span { "Seeds" } b { "{eaten}/{total}" }
                                    span { "Time bonus" } b { "+{s.time_bonus}" }
                                    span { "Score" } b { class: "big", "{s.score}" }
                                }
                                if *new_best.read() { p { class: "best", "🏆 New high score!" } }
                                div { class: "row center",
                                    if s.outcome == Outcome::Cleared {
                                        button { class: "primary", onclick: move |_| { load((current + 1) % count); focus(); }, "Next level ▶" }
                                    }
                                    button { class: "ghost", onclick: move |_| { load(current); focus(); }, "↺ Try again" }
                                }
                                p { class: "hint", "Press Enter to continue" }
                            }
                        }
                    }
                }
            }

            // ================= the side panel =================
            aside { class: "panel",
                h1 { "Maze Muncher" }
                p { class: "dim", "{label}" }
                div { class: "row",
                    for (i, name) in names.iter().enumerate() {
                        button { class: if current == i { "pill active" } else { "pill" }, onclick: move |_| { load(i); focus(); }, "{i + 1} · {name}" }
                    }
                }
                div { class: "score-card",
                    div { span { class: "k", "Score" } span { class: "score", "{score}" } }
                    if classic {
                        div { span { class: "k", "Lives" }
                            span { class: "lives", for i in 0..LIVES { span { class: if i < lives { "heart" } else { "heart lost" }, "❤" } } }
                        }
                    } else {
                        div { span { class: "k", "Time left" } span { class: if time_left < 5000 { "clock danger" } else { "clock" }, "{secs(time_left)}" } }
                    }
                }
                div { class: "stats",
                    div { span { class: "k", "Best" } span { class: "v", {best.map_or("–".to_string(), |b| b.to_string())} } }
                    div { span { class: "k", "Time" } span { class: "v", "{secs(elapsed)}" } }
                    div { span { class: "k", "Seeds" } span { class: "v", "{eaten}/{total}" } }
                }
                div { class: "progress", div { class: "fill", style: "width:{eaten * 100 / total.max(1)}%" } }
                if classic {
                    p { class: "dim", if to_go > 0 { "🔒 {to_go} to go" } else { "🚪 Exit open!" } }
                }
                if power_ms > 0 {
                    div { class: "power-box", "⭐ POWER {secs(power_ms)}s"
                        div { class: "progress", div { class: "fill gold", style: "width:{power_ms * 100 / POWER_MS}%" } }
                    }
                }
                p { class: "legend", "• 10   ⭐ 50 + x2   🍒 200   🕷️ {SPIDER_POINTS} when powered" }
                div { class: "row",
                    button { class: "ghost", onclick: move |_| { load(current); focus(); }, "↺ Restart" }
                    button { class: "ghost", onclick: move |_| { menu_open.set(true); focus(); }, "🏠 Mode" }
                    button { class: "ghost", onclick: move |_| { let m = !*muted.peek(); muted.set(m); focus(); },
                        if *muted.read() { "🔇" } else { "🔊" }
                    }
                }
            }
        }
    }
}
