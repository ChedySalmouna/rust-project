//! Maze Muncher - all the game rules. The window is in main.rs.
//!
//! WHERE THE REQUIRED TECHNIQUES ARE. Each one sits between a
//! "START OF TECHNIQUE n" line and an "END OF TECHNIQUE n" line (Ctrl+F "START OF").
//!   1. Phantom types ........... Maze<Building> / Maze<Ready>
//!   2. macro_rules! ............ define_items!
//!   3. TryFrom ................. Dir::try_from(&str), Cell::try_from(char)
//!   4. Error handling .......... GameError, Level::parse, HighScores::load
//!   5. while let ............... distances()
//!   6. Closures ................ milestones(), `award` in step()
//!   7. Higher-order functions .. milestone(), check_milestones(), move_spider()
//!   8. Arc ..................... PowerTimer

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::convert::TryFrom;
use std::marker::PhantomData;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use std::{error::Error, fmt, fs, io, thread};

pub const LIVES: u32 = 3;
pub const POWER_MS: u64 = 6_000;
pub const SPIDER_POINTS: u32 = 400;
pub const PERFECT_BONUS: u32 = 500;
const SPIDER_STEP_MS: u64 = 380; // bigger = slower spider
const SPEED_START_MS: u64 = 20_000; // Speed Run clock
const LEVEL_FILE: &str = include_str!("levels.txt");

/// A tile position on the board: x = column, y = row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Pos { pub x: usize, pub y: usize }

/// The four directions you (and the spider) can move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir { Up, Right, Down, Left }

/// Helper functions for directions.
impl Dir {
    /// All four directions, in order.
    const ALL: [Dir; 4] = [Dir::Up, Dir::Right, Dir::Down, Dir::Left];
    /// How x and y change when moving this way, e.g. Up = (0, -1).
    fn delta(self) -> (isize, isize) { [(0, -1), (1, 0), (0, 1), (-1, 0)][self as usize] }
    /// The direction pointing back (Up <-> Down, Left <-> Right).
    fn opposite(self) -> Dir { Dir::ALL[(self as usize + 2) % 4] }
}

// ====================== START OF TECHNIQUE 3: TRYFROM ======================
// TryFrom = a conversion that can FAIL, so it returns a Result.
// Here a key name becomes a direction: "ArrowUp" -> Ok(Dir::Up), "Enter" -> Err(()).
// (`From` must always succeed, which is why it isn't used here.)
impl TryFrom<&str> for Dir {
    type Error = ();
    /// "ArrowUp" or "w" -> Ok(Dir::Up); any other key -> Err(()).
    fn try_from(key: &str) -> Result<Self, ()> {
        match key {
            "ArrowUp" | "w" => Ok(Dir::Up),
            "ArrowRight" | "d" => Ok(Dir::Right),
            "ArrowDown" | "s" => Ok(Dir::Down),
            "ArrowLeft" | "a" => Ok(Dir::Left),
            _ => Err(()),
        }
    }
}
// ----------------------- END OF TECHNIQUE 3: TRYFROM -----------------------

// =================== START OF TECHNIQUE 1: PHANTOM TYPES ===================
// `Maze<State>` has a type parameter that is never stored: it only exists for the compiler.
// A Maze<Building> has open() to add floor. finish() consumes it and returns a Maze<Ready>,
// which has step() to walk on. So you can't walk on a half-built maze, or change the walls
// while playing: the COMPILER stops it, not a runtime check.
// PhantomData<State> "uses" the type parameter without storing anything (0 bytes).
// A Maze<Building> can get floor added; finish() turns it into a Maze<Ready> that can be
// walked on. So the game can't use a half-built maze - the compiler checks it.
/// Marker type: the maze is still being built.
pub struct Building;
/// Marker type: the maze is finished and can be played.
pub struct Ready;

/// The grid of walls and floor. `floor[i]` is true where you can walk.
pub struct Maze<State> { width: usize, height: usize, floor: Vec<bool>, start: Pos, exit: Pos, _state: PhantomData<State> }

/// Functions every maze has, whatever its state.
impl<S> Maze<S> {
    /// Number of columns.
    pub fn width(&self) -> usize { self.width }
    /// Number of rows.
    pub fn height(&self) -> usize { self.height }
    /// Where the hamster starts.
    pub fn start(&self) -> Pos { self.start }
    /// Where the exit door is.
    pub fn exit(&self) -> Pos { self.exit }
    /// True if `p` is inside the grid and is floor (not a wall).
    pub fn is_open(&self, p: Pos) -> bool { p.x < self.width && p.y < self.height && self.floor[p.y * self.width + p.x] }
}

/// Functions only a maze that is still being built has.
impl Maze<Building> {
    /// An empty grid, all walls.
    fn new(width: usize, height: usize) -> Self {
        Maze { width, height, floor: vec![false; width * height], start: Pos { x: 0, y: 0 }, exit: Pos { x: 0, y: 0 }, _state: PhantomData }
    }
    /// Turns one wall tile into floor.
    fn open(&mut self, p: Pos) { self.floor[p.y * self.width + p.x] = true; }
    /// Done building: consumes the Building maze and returns a Ready one.
    fn finish(self, start: Pos, exit: Pos) -> Maze<Ready> {
        Maze { width: self.width, height: self.height, floor: self.floor, start, exit, _state: PhantomData }
    }
}

/// Functions only a finished maze has.
impl Maze<Ready> {
    /// The tile one step away, if it is floor.
    pub fn step(&self, p: Pos, d: Dir) -> Option<Pos> {
        let (dx, dy) = d.delta();
        let next = Pos { x: p.x.checked_add_signed(dx)?, y: p.y.checked_add_signed(dy)? };
        self.is_open(next).then_some(next)
    }
}
// -------------------- END OF TECHNIQUE 1: PHANTOM TYPES --------------------

// ===================== START OF TECHNIQUE 5: WHILE LET =====================
// `while let Some(p) = queue.pop_front()` keeps looping while the queue still has a tile:
// pop_front() gives Some(tile) -> the loop body runs with `p`; it gives None -> the loop ends.
// The loop is a breadth-first search: how many steps every tile is from `from`.
// Used by the spider to find you, to place cherries far away, and to check levels.
fn distances(maze: &Maze<Ready>, from: Pos) -> HashMap<Pos, usize> {
    let mut dist = HashMap::from([(from, 0)]);
    let mut queue = VecDeque::from([from]);
    while let Some(p) = queue.pop_front() {
        let d = dist[&p] + 1;
        for next in Dir::ALL.iter().filter_map(|&dir| maze.step(p, dir)) {
            if !dist.contains_key(&next) {
                dist.insert(next, d);
                queue.push_back(next);
            }
        }
    }
    dist
}
// ---------------------- END OF TECHNIQUE 5: WHILE LET ----------------------

// ==================== START OF TECHNIQUE 2: MACRO_RULES! ====================
// The macro takes one entry per food item: Name 'symbol' points counts.
// From that it writes the Item enum and three functions (points, counts, from_symbol),
// so the three `match` statements can never get out of sync. New food = one new entry.
// `$( ... ),+` means: repeat this part for every entry, separated by commas.
macro_rules! define_items {
    ($($Name:ident $symbol:literal $points:literal $counts:literal),+) => {
        /// The kinds of food (generated by the macro).
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Item { $($Name),+ }
        /// Lookups for each item (generated by the macro).
        impl Item {
            /// Points for eating it.
            pub fn points(self) -> u32 { match self { $(Item::$Name => $points),+ } }
            /// Does it count towards "eat X%"? (seeds and stars yes, cherries no)
            fn counts(self) -> bool { match self { $(Item::$Name => $counts),+ } }
            /// The item for a map character, e.g. '.' -> Seed.
            fn from_symbol(c: char) -> Option<Item> { match c { $($symbol => Some(Item::$Name),)+ _ => None } }
        }
    };
}
// Seed: 10 points, star: 50 (+ power), cherry: 200 (bonus, doesn't count towards %).
define_items!(Seed '.' 10 true, Star 'o' 50 true, Cherry 'C' 200 false);
// --------------------- END OF TECHNIQUE 2: MACRO_RULES! ---------------------

// =================== START OF TECHNIQUE 4: ERROR HANDLING ===================
// Our own error type with 3 cases: file problem, broken level map, broken score file.
// Display = the message shown to the user. Error = makes it a real Rust error type.
// From<io::Error> is what lets us write `?` after a file read: `?` converts the
// io::Error into a GameError automatically and returns it from the function.
/// Everything that can go wrong: a file problem, a broken level map, a broken score file.
#[derive(Debug)]
pub enum GameError { Io(io::Error), BadMap(String), BadScores(usize) }

/// How an error is printed.
impl fmt::Display for GameError {
    /// The message shown to the user for each kind of error.
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            GameError::Io(e) => write!(f, "file error: {e}"),
            GameError::BadMap(why) => write!(f, "bad level map: {why}"),
            GameError::BadScores(line) => write!(f, "high score file, line {line} is broken"),
        }
    }
}
/// Makes GameError a real Rust error type.
impl Error for GameError {}
/// Converts file errors into GameError (this is what makes `?` work).
impl From<io::Error> for GameError {
    /// Wraps a file error so `?` can return it as a GameError.
    fn from(e: io::Error) -> Self { GameError::Io(e) }
}
// -------------------- END OF TECHNIQUE 4: ERROR HANDLING --------------------

/// What one character of a level map means.
#[derive(PartialEq)]
enum Cell { Wall, Floor, Start, Exit, Food(Item) }

// ====================== START OF TECHNIQUE 3: TRYFROM ======================
// One character of a level map (levels.txt) becomes a Cell: '#' -> Wall, '.' -> Food(Seed).
// An unknown character fails with a GameError that names the character.
impl TryFrom<char> for Cell {
    type Error = GameError;
    /// '#' -> Wall, '.' -> Food(Seed), ... ; an unknown character -> Err(BadMap).
    fn try_from(c: char) -> Result<Self, GameError> {
        match c {
            '#' => Ok(Cell::Wall),
            ' ' => Ok(Cell::Floor),
            'S' => Ok(Cell::Start),
            'E' => Ok(Cell::Exit),
            _ => Item::from_symbol(c).map(Cell::Food).ok_or(GameError::BadMap(format!("unknown symbol '{c}'"))),
        }
    }
}
// ----------------------- END OF TECHNIQUE 3: TRYFROM -----------------------

/// One playable level: its name, par time (seconds), the maze and the food on it.
pub struct Level { pub name: String, pub par: u64, pub maze: Maze<Ready>, pub items: HashMap<Pos, Item> }

/// The levels in levels.txt: blocks of lines separated by an empty line.
fn level_blocks() -> Vec<Vec<&'static str>> {
    let lines: Vec<&str> = LEVEL_FILE.lines().collect();
    lines.split(|l| l.trim().is_empty()).filter(|b| !b.is_empty()).map(|b| b.to_vec()).collect()
}

/// The level names (first word(s) of each title line), for the level buttons.
pub fn level_names() -> Vec<String> {
    level_blocks().iter().map(|b| b[0].rsplit_once(' ').map_or(b[0], |(name, _)| name).to_string()).collect()
}

/// Reading levels from levels.txt.
impl Level {
    // ================= START OF TECHNIQUE 4: ERROR HANDLING =================
    // Returns Result<Level, GameError>. Each `?` below means: if this step failed,
    // stop and return the error to the caller; if it worked, unwrap the value and go on.
    /// Builds a Level from its lines in levels.txt: title line, then the map rows.
    fn parse(block: &[&str]) -> Result<Level, GameError> {
        let (name, par) = block[0].rsplit_once(' ').ok_or(GameError::BadMap("missing title line".into()))?;
        let par = par.parse().map_err(|_| GameError::BadMap(format!("'{par}' is not a number")))?;
        let rows = &block[1..];
        let mut maze = Maze::new(rows[0].len(), rows.len());
        let (mut items, mut start, mut exit) = (HashMap::new(), None, None);
        for (y, row) in rows.iter().enumerate() {
            for (x, c) in row.chars().enumerate() {
                let p = Pos { x, y };
                match Cell::try_from(c)? {
                    Cell::Wall => continue,
                    Cell::Start => start = Some(p),
                    Cell::Exit => exit = Some(p),
                    Cell::Food(item) => { items.insert(p, item); }
                    Cell::Floor => {}
                }
                maze.open(p);
            }
        }
        let (Some(start), Some(exit)) = (start, exit) else { return Err(GameError::BadMap("needs an S and an E".into())) };
        Ok(Level { name: name.to_string(), par, maze: maze.finish(start, exit), items })
    }
    // ------------------ END OF TECHNIQUE 4: ERROR HANDLING ------------------

    /// Level number `i` from levels.txt (stops with a message if the file is broken).
    pub fn load(i: usize) -> Level {
        let blocks = level_blocks();
        Level::parse(&blocks[i % blocks.len()]).unwrap_or_else(|e| panic!("levels.txt: {e}"))
    }
}

/// Best score per level + mode, saved to a text file as `key|score` lines.
#[derive(Default)]
pub struct HighScores(BTreeMap<String, u32>);

/// Reading, updating and saving high scores.
impl HighScores {
    /// The best score saved for a level + mode, if any.
    pub fn best(&self, key: &str) -> Option<u32> { self.0.get(key).copied() }

    /// Returns true if it is a new high score.
    pub fn submit(&mut self, key: &str, score: u32) -> bool {
        let better = self.best(key).map_or(true, |b| score > b);
        if better { self.0.insert(key.to_string(), score); }
        better
    }

    // ================= START OF TECHNIQUE 4: ERROR HANDLING =================
    // `?` after read_to_string: a missing file becomes GameError::Io (thanks to From).
    // `?` after each line check: a broken line becomes GameError::BadScores(line number).
    /// Reads the scores file. Fails if the file is missing or a line is broken.
    pub fn load(path: &Path) -> Result<HighScores, GameError> {
        let mut scores = HighScores::default();
        for (i, line) in fs::read_to_string(path)?.lines().enumerate() {
            let (key, value) = line.rsplit_once('|').ok_or(GameError::BadScores(i + 1))?;
            scores.0.insert(key.to_string(), value.parse().map_err(|_| GameError::BadScores(i + 1))?);
        }
        Ok(scores)
    }
    // ------------------ END OF TECHNIQUE 4: ERROR HANDLING ------------------

    /// Writes all scores to the file.
    pub fn save(&self, path: &Path) -> Result<(), GameError> {
        Ok(fs::write(path, self.0.iter().map(|(k, v)| format!("{k}|{v}\n")).collect::<String>())?)
    }
}

// ======================== START OF TECHNIQUE 8: ARC ========================
// The power-up timer counts down on its OWN THREAD, every 50 ms.
// The game and the thread both need the same counter, so it is wrapped in Arc
// (Atomically Reference Counted): Arc::clone makes a second owner that is moved into
// the thread. A shared stop flag ends the thread when the timer is dropped.
// Arc instead of Rc because Rc isn't safe between threads; AtomicU64 instead of a
// Mutex because it's a single number that can be updated safely without a lock.
/// Time left on the power-up, counted down by a background thread.
pub struct PowerTimer { left_ms: Arc<AtomicU64>, stop: Arc<AtomicBool> }

/// Starting and reading the power-up timer.
impl PowerTimer {
    /// Creates the counter and the stop flag and starts the countdown thread.
    fn new() -> Self {
        let (left_ms, stop) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicBool::new(false)));
        let (left, quit) = (Arc::clone(&left_ms), Arc::clone(&stop)); // second owners, moved into the thread
        thread::spawn(move || {
            while !quit.load(Relaxed) {
                thread::sleep(Duration::from_millis(50));
                let _ = left.fetch_update(Relaxed, Relaxed, |ms| (ms > 0).then(|| ms.saturating_sub(50)));
            }
        });
        PowerTimer { left_ms, stop }
    }
    /// Starts (or extends) the power-up.
    fn charge(&self, ms: u64) { self.left_ms.fetch_max(ms, Relaxed); }
    /// Milliseconds of power left (0 = not powered).
    fn left_ms(&self) -> u64 { self.left_ms.load(Relaxed) }
}

/// Clean-up when the timer is no longer needed.
impl Drop for PowerTimer {
    /// Runs automatically when the timer is thrown away: tells the thread to stop.
    fn drop(&mut self) { self.stop.store(true, Relaxed); } // stops the thread when the level ends
}
// ------------------------- END OF TECHNIQUE 8: ARC -------------------------

// "When you have eaten X, something happens."
/// What a milestone does when it fires.
#[derive(Clone, Copy)]
enum Action { Cherry, OpenExit, AddTime, Perfect }

/// A rule "when this condition is true, do this action" (fires only once).
struct Milestone { when: Box<dyn Fn(usize, usize) -> bool>, action: Action, done: bool }

// =============== START OF TECHNIQUE 7: HIGHER-ORDER FUNCTIONS ===============
// A higher-order function takes a FUNCTION as an argument. milestone() takes the
// condition `when` as a function: `impl Fn(usize, usize) -> bool` means "any function
// or closure that takes two numbers and returns true/false".
/// Creates a milestone from an action and its condition.
fn milestone(action: Action, when: impl Fn(usize, usize) -> bool + 'static) -> Milestone {
    Milestone { when: Box::new(when), action, done: false }
}
// ---------------- END OF TECHNIQUE 7: HIGHER-ORDER FUNCTIONS ----------------

// ====================== START OF TECHNIQUE 6: CLOSURES ======================
// A closure is a small function without a name: |inputs| body.
// Each condition below is a closure: |e, t| e * 4 >= t  means "25% of the seeds eaten".
/// The four milestones of a level (the middle one depends on the mode).
fn milestones(mode: Mode) -> Vec<Milestone> {
    vec![
        milestone(Action::Cherry, |e, t| e * 4 >= t), // 25% -> a cherry appears
        match mode {
            Mode::Classic => milestone(Action::OpenExit, |e, t| e * 10 >= t * 6), // 60% -> exit opens
            Mode::SpeedRun => milestone(Action::AddTime, |e, t| e * 2 >= t),       // 50% -> +3 s
        },
        milestone(Action::Cherry, |e, t| e * 4 >= t * 3), // 75% -> another cherry
        milestone(Action::Perfect, |e, t| e == t),        // everything -> +500
    ]
}
// ----------------------- END OF TECHNIQUE 6: CLOSURES -----------------------

/// The two game modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode { Classic, SpeedRun }

/// Names and descriptions of the modes.
impl Mode {
    /// Both modes, for the start menu.
    pub const ALL: [Mode; 2] = [Mode::Classic, Mode::SpeedRun];
    /// Name shown on screen.
    pub fn label(self) -> &'static str { ["🏁 Classic", "⏱ Speed Run"][self as usize] }
    /// One-line description for the start menu.
    pub fn about(self) -> &'static str {
        ["3 lives. Eat 60% to unlock the exit, then escape.", "Beat the clock. Every seed adds time."][self as usize]
    }
}

/// How a level ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome { Cleared, OutOfLives, TimeUp }

/// The numbers shown on the end-of-level screen.
#[derive(Debug, Clone, Copy)]
pub struct Summary { pub outcome: Outcome, pub seconds: u64, pub time_bonus: u32, pub score: u32 }

/// Things that happened; main.rs turns them into pop-ups and sounds.
pub enum Event { Ate(Item), Combo, PowerUp, CherryAppeared, ExitOpened, Perfect, TimeAdded, Hit, AteSpider, Finished(Summary) }

/// The enemy: where it is, its home tile, which way it faces, and if it is asleep (eaten).
pub struct Spider { pub pos: Pos, home: Pos, facing: Dir, pub asleep_until: Option<Instant>, last_move: Instant }

/// Everything about the level being played right now.
pub struct Game {
    pub level: Level,
    pub mode: Mode,
    pub player: Pos,
    pub score: u32,
    pub eaten: usize,
    pub total: usize,
    pub lives: u32,
    pub exit_open: bool,
    pub finished: Option<Summary>,
    pub spider: Option<Spider>,
    streak: u32,
    milestones: Vec<Milestone>,
    started: Option<Instant>,
    frozen_ms: u64,
    extra_ms: i64, // Speed Run: time added (seeds, bonuses) minus time lost (spider)
    safe_until: Option<Instant>,
    power: PowerTimer,
    rng: u64,
}

/// The game rules: moving, eating, milestones, the spider, the clock.
impl Game {
    /// Starts a new game on `level` in `mode`, and puts the spider in its home.
    pub fn new(level: Level, mode: Mode) -> Game {
        // The spider's home: the tile nearest the middle that is at least 6 steps from the start.
        let maze = &level.maze;
        let (cx, cy) = (maze.width() / 2, maze.height() / 2);
        let home = distances(maze, maze.start()).into_iter().filter(|&(p, d)| d >= 6 && p != maze.exit())
            .min_by_key(|&(p, _)| (p.x.abs_diff(cx) + p.y.abs_diff(cy), p)).map(|(p, _)| p);
        Game {
            player: maze.start(),
            spider: home.map(|p| Spider { pos: p, home: p, facing: Dir::Left, asleep_until: None, last_move: Instant::now() }),
            total: level.items.values().filter(|i| i.counts()).count(),
            mode, score: 0, eaten: 0, lives: LIVES, exit_open: false, finished: None, streak: 0,
            milestones: milestones(mode), started: None, frozen_ms: 0, extra_ms: 0, safe_until: None,
            power: PowerTimer::new(),
            rng: SystemTime::now().duration_since(UNIX_EPOCH).map_or(7, |d| d.subsec_nanos() as u64) | 1,
            level,
        }
    }

    /// Seeds you must eat before the exit opens (60%).
    pub fn needed(&self) -> usize { (self.total * 6).div_ceil(10) }
    /// True after your first move and before the level ends.
    pub fn running(&self) -> bool { self.started.is_some() && self.finished.is_none() }
    /// Power-up time left (0 when not powered or when the level is over).
    pub fn power_left_ms(&self) -> u64 { if self.finished.is_some() { 0 } else { self.power.left_ms() } }
    /// True for 1.5 s after being caught (the hamster blinks).
    pub fn invulnerable(&self) -> bool { self.safe_until.is_some_and(|t| Instant::now() < t) }
    /// Time played so far (frozen when the level ends).
    pub fn elapsed_ms(&self) -> u64 {
        match (self.started, self.finished) { (Some(t), None) => t.elapsed().as_millis() as u64, _ => self.frozen_ms }
    }
    /// Speed Run clock: 20 s + time earned - time lost - time played.
    pub fn time_left_ms(&self) -> u64 { (SPEED_START_MS as i64 + self.extra_ms - self.elapsed_ms() as i64).max(0) as u64 }

    /// The player moves one tile.
    pub fn step(&mut self, dir: Dir) -> Vec<Event> {
        let Some(next) = self.level.maze.step(self.player, dir).filter(|_| self.finished.is_none()) else { return vec![] };
        if self.started.is_none() {
            self.started = Some(Instant::now());
            if let Some(s) = &mut self.spider { s.last_move = Instant::now(); } // spider starts when you do
        }
        self.player = next;

        // ================== START OF TECHNIQUE 6: CLOSURES ==================
        // `award` is a closure that CAPTURES `double` from the code around it (it uses
        // the variable without it being passed in). It doubles points while powered up.
        let double = self.power_left_ms() > 0;
        let award = |points: u32| if double { points * 2 } else { points };
        // ------------------- END OF TECHNIQUE 6: CLOSURES -------------------

        let mut events = vec![];
        match self.level.items.remove(&next) {
            None => self.streak = 0, // empty tile breaks the combo
            Some(item) => {
                self.score += award(item.points());
                events.push(Event::Ate(item));
                if item.counts() {
                    self.eaten += 1;
                    self.streak += 1;
                    if self.mode == Mode::SpeedRun { self.extra_ms += 250; }
                    if self.streak % 10 == 0 { self.score += award(50); events.push(Event::Combo); }
                }
                if item == Item::Star { self.power.charge(POWER_MS); events.push(Event::PowerUp); }
            }
        }
        events.extend(self.check_milestones());
        events.extend(self.collide());
        let cleared = match self.mode {
            Mode::Classic => self.exit_open && self.player == self.level.maze.exit(),
            Mode::SpeedRun => self.eaten == self.total,
        };
        if cleared && self.finished.is_none() { events.push(self.finish(Outcome::Cleared)); }
        events
    }

    // ============= START OF TECHNIQUE 7: HIGHER-ORDER FUNCTIONS =============
    // filter, map and filter_map are higher-order functions: each takes a closure.
    // filter keeps the milestones whose condition is now true, map marks them done,
    // filter_map turns each fired action into an event.
    /// Fires every milestone whose condition just became true.
    fn check_milestones(&mut self) -> Vec<Event> {
        let (eaten, total) = (self.eaten, self.total);
        let fired: Vec<Action> = self.milestones.iter_mut()
            .filter(|m| !m.done && (m.when)(eaten, total))
            .map(|m| { m.done = true; m.action })
            .collect();
        fired.into_iter().filter_map(|action| self.apply(action)).collect()
    }
    // -------------- END OF TECHNIQUE 7: HIGHER-ORDER FUNCTIONS --------------

    /// Does what a fired milestone says (open the exit, add a cherry, ...).
    fn apply(&mut self, action: Action) -> Option<Event> {
        match action {
            Action::OpenExit => { self.exit_open = true; Some(Event::ExitOpened) }
            Action::AddTime => { self.extra_ms += 3_000; Some(Event::TimeAdded) }
            Action::Perfect => { self.score += PERFECT_BONUS; Some(Event::Perfect) }
            Action::Cherry => {
                let maze = &self.level.maze; // put it on the free tile furthest from the player
                let spot = distances(maze, self.player).into_iter()
                    .filter(|(p, _)| !self.level.items.contains_key(p) && *p != maze.start() && *p != maze.exit())
                    .max_by_key(|&(p, d)| (d, p))?.0;
                self.level.items.insert(spot, Item::Cherry);
                Some(Event::CherryAppeared)
            }
        }
    }

    /// Called by the window ~16 times a second: the clock runs and the spider moves.
    pub fn tick(&mut self) -> Vec<Event> {
        if !self.running() { return vec![]; }
        if self.mode == Mode::SpeedRun && self.time_left_ms() == 0 { return vec![self.finish(Outcome::TimeUp)]; }
        let step_ms = if self.power_left_ms() > 0 { SPIDER_STEP_MS * 3 / 2 } else { SPIDER_STEP_MS };
        let Some(s) = self.spider.as_mut() else { return vec![] };
        let now = Instant::now();
        if s.asleep_until.is_some_and(|t| now < t) || now - s.last_move < Duration::from_millis(step_ms) { return vec![]; }
        s.asleep_until = None;
        s.last_move = now;
        self.move_spider()
    }

    /// The spider wanders (never turning back unless stuck). 45% of the time it steps
    /// towards you - or away from you while you are powered up.
    fn move_spider(&mut self) -> Vec<Event> {
        let (powered, smart, roll) = (self.power_left_ms() > 0, self.rand() % 100 < 45, self.rand() as usize);
        let maze = &self.level.maze;
        let Some(s) = self.spider.as_mut() else { return vec![] };
        let mut options: Vec<Dir> = Dir::ALL.into_iter().filter(|&d| d != s.facing.opposite() && maze.step(s.pos, d).is_some()).collect();
        if options.is_empty() { options.push(s.facing.opposite()); } // dead end: turn around
        let dir = if smart {
            let dist = distances(maze, self.player);
            // ========= START OF TECHNIQUE 7: HIGHER-ORDER FUNCTIONS =========
            // min_by_key / max_by_key take the closure `how_far`: the spider picks the move
            // closest to you (min), or furthest away while you are powered up (max).
            let how_far = |d: &Dir| dist.get(&maze.step(s.pos, *d).unwrap()).copied().unwrap_or(usize::MAX);
            if powered { options.iter().copied().max_by_key(how_far) } else { options.iter().copied().min_by_key(how_far) }.unwrap()
            // ---------- END OF TECHNIQUE 7: HIGHER-ORDER FUNCTIONS ----------
        } else {
            options[roll % options.len()]
        };
        s.pos = maze.step(s.pos, dir).unwrap();
        s.facing = dir;
        self.collide()
    }

    /// Player and spider on the same tile: eat it (powered) or get caught.
    fn collide(&mut self) -> Vec<Event> {
        let (powered, safe, now) = (self.power_left_ms() > 0, self.invulnerable(), Instant::now());
        let Some(s) = self.spider.as_mut() else { return vec![] };
        if s.pos != self.player || s.asleep_until.is_some() || self.finished.is_some() || (safe && !powered) { return vec![]; }
        s.pos = s.home;
        if powered {
            self.score += SPIDER_POINTS;
            s.asleep_until = Some(now + Duration::from_secs(3));
            return vec![Event::AteSpider];
        }
        s.last_move = now;
        self.player = self.level.maze.start();
        self.streak = 0;
        self.safe_until = Some(now + Duration::from_millis(1500));
        if self.mode == Mode::SpeedRun { self.extra_ms -= 5_000; return vec![Event::Hit]; }
        self.lives -= 1;
        if self.lives == 0 { vec![Event::Hit, self.finish(Outcome::OutOfLives)] } else { vec![Event::Hit] }
    }

    /// Ends the level: adds the time bonus, freezes the clock, returns the summary.
    fn finish(&mut self, outcome: Outcome) -> Event {
        let elapsed = self.elapsed_ms();
        let seconds = elapsed / 1000;
        let bonus = match (outcome, self.mode) {
            (Outcome::Cleared, Mode::Classic) => self.level.par.saturating_sub(seconds),
            (Outcome::Cleared, Mode::SpeedRun) => self.time_left_ms() / 1000,
            _ => 0,
        } as u32 * 20;
        self.score += bonus;
        self.frozen_ms = elapsed;
        let summary = Summary { outcome, seconds, time_bonus: bonus, score: self.score };
        self.finished = Some(summary);
        Event::Finished(summary)
    }

    /// A quick random number (xorshift), so the spider doesn't always move the same way.
    fn rand(&mut self) -> u64 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        self.rng
    }
}
