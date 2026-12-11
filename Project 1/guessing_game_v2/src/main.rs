// Number Guessing Game
// Techniques: `while let` and error handling (custom error + Result)

use rand::Rng;
use std::cmp::Ordering;
use std::io::{self, BufRead};

// ---------- Error handling ----------
// The ways a guess can be wrong.
#[derive(Debug)]
enum GuessError {
    Empty,
    NotANumber,
    OutOfRange,
}

// Returns Ok(number) if the guess is valid, or Err(...) if not.
fn parse_guess(input: &str) -> Result<i32, GuessError> {
    let text = input.trim();
    if text.is_empty() {
        return Err(GuessError::Empty);
    }

    let number: i32 = match text.parse() {
        Ok(n) => n,
        Err(_) => return Err(GuessError::NotANumber),
    };

    if number < 1 || number > 100 {
        return Err(GuessError::OutOfRange);
    }
    Ok(number)
}

fn main() {
    let secret = rand::thread_rng().gen_range(1..=100); // random number from 1 to 100
    let mut attempts = 0;

    println!("Guess the number between 1 and 100!");

    let stdin = io::stdin();
    let mut lines = stdin.lock().lines();

    // ---------- while let ----------
    // Repeats as long as a line was typed. Stops when the input ends.
    while let Some(Ok(line)) = lines.next() {
        match parse_guess(&line) {
            Ok(guess) => {
                attempts += 1;
                match guess.cmp(&secret) {
                    Ordering::Less => println!("Too low!"),
                    Ordering::Greater => println!("Too high!"),
                    Ordering::Equal => {
                        println!("Correct! You needed {} attempt(s).", attempts);
                        break;
                    }
                }
            }
            Err(e) => println!("Error: {:?}", e),
        }
    }
}
