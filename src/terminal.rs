use std::collections::VecDeque;
use std::sync::Mutex;

const KEEP: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Program,
    Warning,
    ToEngine,
    FromEngine,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogLine {
    pub source: Source,
    pub text: String,
}

static PROGRAM: Mutex<VecDeque<LogLine>> = Mutex::new(VecDeque::new());

static ENGINE: Mutex<VecDeque<LogLine>> = Mutex::new(VecDeque::new());

fn ring(source: Source) -> &'static Mutex<VecDeque<LogLine>> {
    match source {
        Source::Program | Source::Warning => &PROGRAM,
        Source::ToEngine | Source::FromEngine => &ENGINE,
    }
}

pub fn push(source: Source, text: &str) {
    let Ok(mut lines) = ring(source).lock() else {
        return;
    };
    for line in text.lines() {
        if lines.len() >= KEEP {
            lines.pop_front();
        }
        lines.push_back(LogLine {
            source,
            text: line.to_string(),
        });
    }
}

fn last(ring: &Mutex<VecDeque<LogLine>>, count: usize) -> Vec<LogLine> {
    let Ok(lines) = ring.lock() else {
        return Vec::new();
    };
    lines
        .iter()
        .skip(lines.len().saturating_sub(count))
        .cloned()
        .collect()
}

pub fn program_lines(count: usize) -> Vec<LogLine> {
    last(&PROGRAM, count)
}

pub fn engine_lines(count: usize) -> Vec<LogLine> {
    last(&ENGINE, count)
}

pub fn print(text: &str, warning: bool) {
    use std::io::Write;
    let written = if warning {
        writeln!(std::io::stderr(), "{text}")
    } else {
        writeln!(std::io::stdout(), "{text}")
    };
    written.ok();
}

#[macro_export]
macro_rules! say {
    ($($arg:tt)*) => {{
        let text = format!($($arg)*);
        $crate::terminal::print(&text, false);
        $crate::terminal::push($crate::terminal::Source::Program, &text);
    }};
}

#[macro_export]
macro_rules! warning {
    ($($arg:tt)*) => {{
        let text = format!($($arg)*);
        $crate::terminal::print(&text, true);
        $crate::terminal::push($crate::terminal::Source::Warning, &text);
    }};
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_newest_lines_of_each_kind() {
        for i in 0..KEEP + 20 {
            push(Source::FromEngine, &format!("info depth {i}"));
        }
        push(Source::ToEngine, "go movetime 500");
        let engine = engine_lines(3);
        assert_eq!(engine.len(), 3);
        assert_eq!(engine[2].text, "go movetime 500");
        assert_eq!(engine[2].source, Source::ToEngine);
        assert_eq!(engine[1].text, format!("info depth {}", KEEP + 19));
        assert!(engine_lines(1000).len() <= KEEP);
        say!("Move: {}", "e4");
        warning!("warning: {}", "test\nsecond line");
        let program = program_lines(3);
        let texts: Vec<&str> = program.iter().map(|l| l.text.as_str()).collect();
        assert!(texts.ends_with(&["Move: e4", "warning: test", "second line"]));
        assert_eq!(program.last().unwrap().source, Source::Warning);
        assert!(!engine_lines(KEEP).iter().any(|l| l.text == "Move: e4"));
    }
}
