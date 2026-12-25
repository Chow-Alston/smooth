use crate::app::file;
use crate::win;
use smooth_core::config::Config;
use smooth_core::mcp::{answer, Change, List};
use smooth_core::store::{peek, Todo};
use std::io::{BufRead, ErrorKind, Write};
use std::time::{Duration, Instant};

const PATIENCE: Duration = Duration::from_millis(1500);
const PAUSE: Duration = Duration::from_millis(25);

struct Kept;

impl List for Kept {
    fn allowed(&self) -> bool {
        peek(&file("config.toml")).is_ok_and(|t| Config::parse(&t).home.agents)
    }
    fn todos(&self) -> Result<Vec<Todo>, String> {
        let wrong = || "The to-do list cannot be read right now.".to_string();
        match peek(&file("todos.json")) {
            Ok(t) => serde_json::from_str(&t).map_err(|_| wrong()),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(vec![]),
            Err(_) => Err(wrong()),
        }
    }
    fn change(&self, c: &Change) -> Result<(), String> {
        let before = c.seen(&self.todos()?);
        if !win::there() {
            return Err("Smooth is not running.".into());
        }
        if win::tell(c) {
            let since = Instant::now();
            while since.elapsed() < PATIENCE {
                if self.todos().is_ok_and(|t| c.seen(&t) > before) {
                    return Ok(());
                }
                std::thread::sleep(PAUSE);
            }
        }
        Err("Smooth did not confirm the change. Read the list before you try again.".into())
    }
}

pub fn serve() {
    let (mut lines, mut out) = (std::io::stdin().lock(), std::io::stdout().lock());
    let mut line = vec![];
    while lines.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
        if let Some(a) = answer(&line, &Kept) {
            if writeln!(out, "{a}").and_then(|_| out.flush()).is_err() {
                return;
            }
        }
        line.clear();
    }
}
