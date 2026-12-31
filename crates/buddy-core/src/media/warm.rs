//! One program started ahead of time that waits for a line on its standard input. For yt-dlp
//! (`--batch-file -`) this gets the second or so it takes to unpack and start out of the way
//! before the link is known.
//!
//! A waiting process is only ever stopped by closing its input: it then ends by itself. Killing
//! a single-file program like yt-dlp.exe would leave its unpacked folder behind.
use super::proc;
use std::{
    path::{Path, PathBuf},
    process::{Output, Stdio},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{io::AsyncWriteExt, process::Child};

/// A waiting process nobody has needed for this long is closed.
const IDLE: Duration = Duration::from_secs(300);

#[derive(Clone)]
pub struct Warm {
    state: Arc<Mutex<State>>,
    idle: Duration,
}

#[derive(Default)]
struct State {
    waiting: Option<Waiting>,
    /// Counts the preparations, so an old idle timer leaves a newer process alone.
    turn: u64,
    /// Above zero nothing is started: a tool is being replaced, or the engine is stopping.
    held: u32,
}

struct Waiting {
    program: PathBuf,
    args: Vec<String>,
    child: Child,
}

impl Waiting {
    /// Still running, and started as asked for.
    fn is(&mut self, program: &Path, args: &[String]) -> bool {
        self.program == program && self.args == args && matches!(self.child.try_wait(), Ok(None))
    }
}

/// What the waiting process did with its line.
pub enum Answer {
    Done(Output),
    TimedOut,
}

/// Holds back new processes until dropped.
pub struct Held<'a>(&'a Warm);

impl Drop for Held<'_> {
    fn drop(&mut self) {
        self.0.state.lock().unwrap().held -= 1;
    }
}

/// Closes a process's input and waits a while for it to end.
async fn retire(child: Child) {
    // `wait_with_output` closes the input first, and reads what is said so nothing blocks.
    let _ = tokio::time::timeout(Duration::from_secs(5), child.wait_with_output()).await;
}

impl Default for Warm {
    fn default() -> Self {
        Warm::closing_after(IDLE)
    }
}

impl Warm {
    fn closing_after(idle: Duration) -> Self {
        Warm {
            state: Default::default(),
            idle,
        }
    }

    /// Makes sure `program args` is waiting. Needs a tokio runtime. Says nothing when it can't
    /// be started: the caller then does things the normal way.
    pub fn prepare(&self, program: &Path, args: &[String]) {
        let mut s = self.state.lock().unwrap();
        if s.held > 0 {
            return;
        }
        if !s.waiting.as_mut().is_some_and(|w| w.is(program, args)) {
            if let Some(old) = s.waiting.take() {
                tokio::spawn(retire(old.child));
            }
            let Ok(child) = proc::command(program)
                .args(args)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .kill_on_drop(false)
                .spawn()
            else {
                return;
            };
            s.waiting = Some(Waiting {
                program: program.into(),
                args: args.to_vec(),
                child,
            });
        }
        s.turn += 1;
        let (state, turn, idle) = (self.state.clone(), s.turn, self.idle);
        tokio::spawn(async move {
            tokio::time::sleep(idle).await;
            let old = {
                let mut s = state.lock().unwrap();
                if s.turn == turn {
                    s.waiting.take()
                } else {
                    None
                }
            };
            if let Some(w) = old {
                retire(w.child).await;
            }
        });
    }

    /// Gives the waiting process its line and returns what it answered. None when none is waiting
    /// with these arguments, or it can't be reached.
    pub async fn ask(
        &self,
        program: &Path,
        args: &[String],
        line: &str,
        limit: Duration,
    ) -> Option<Answer> {
        let mut child = {
            let mut s = self.state.lock().unwrap();
            if !s.waiting.as_mut()?.is(program, args) {
                return None;
            }
            s.waiting.take()?.child
        };
        let mut input = child.stdin.take()?;
        input.write_all(format!("{line}\n").as_bytes()).await.ok()?;
        drop(input);
        let pid = child.id();
        // On a task of its own: a caller that gives up leaves it to finish and tidy up.
        tokio::spawn(async move {
            match tokio::time::timeout(limit, child.wait_with_output()).await {
                Ok(out) => out.ok().map(Answer::Done),
                Err(_) => {
                    proc::kill_tree(pid).await; // as a normal run that hangs
                    Some(Answer::TimedOut)
                }
            }
        })
        .await
        .ok()
        .flatten()
    }

    /// Closes the waiting process, and starts no other while the returned guard lives.
    pub async fn hold(&self) -> Held<'_> {
        let old = {
            let mut s = self.state.lock().unwrap();
            s.held += 1;
            s.waiting.take()
        };
        let held = Held(self);
        if let Some(w) = old {
            retire(w.child).await;
        }
        held
    }

    /// Closes for good.
    pub async fn close(&self) {
        std::mem::forget(self.hold().await);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A program that writes back the lines it is given.
    fn echo() -> (PathBuf, Vec<String>) {
        if cfg!(windows) {
            ("findstr".into(), vec!["/r".into(), "^".into()])
        } else {
            ("cat".into(), vec![])
        }
    }

    async fn ask(w: &Warm, program: &Path, args: &[String]) -> Option<String> {
        match w
            .ask(
                program,
                args,
                "https://a/b?c=1&d=2",
                Duration::from_secs(10),
            )
            .await?
        {
            Answer::Done(out) => Some(String::from_utf8_lossy(&out.stdout).trim().into()),
            Answer::TimedOut => panic!("timed out"),
        }
    }

    #[tokio::test]
    async fn the_waiting_process_gets_the_line_once() {
        let (program, args) = echo();
        let w = Warm::default();
        assert_eq!(ask(&w, &program, &args).await, None, "nothing was prepared");
        w.prepare(&program, &args);
        w.prepare(&program, &args); // the same one stays
        assert_eq!(
            ask(&w, &program, &args).await.as_deref(),
            Some("https://a/b?c=1&d=2")
        );
        assert_eq!(ask(&w, &program, &args).await, None, "it was used up");
    }

    #[tokio::test]
    async fn only_the_same_command_is_used() {
        let (program, args) = echo();
        let w = Warm::default();
        w.prepare(&program, &args);
        let mut other = args.clone();
        other.push("x".into());
        assert_eq!(ask(&w, &program, &other).await, None);
        assert_eq!(ask(&w, Path::new("another"), &args).await, None);
        assert!(ask(&w, &program, &args).await.is_some());
    }

    #[tokio::test]
    async fn a_process_that_died_or_never_started_is_passed_over() {
        let w = Warm::default();
        let gone = Path::new("no-such-program-anywhere");
        w.prepare(gone, &[]);
        assert_eq!(ask(&w, gone, &[]).await, None);
        let (program, args): (PathBuf, Vec<String>) = if cfg!(windows) {
            ("cmd".into(), vec!["/c".into(), "exit".into()])
        } else {
            ("true".into(), vec![])
        };
        w.prepare(&program, &args);
        tokio::time::sleep(Duration::from_millis(1500)).await;
        assert_eq!(ask(&w, &program, &args).await, None);
    }

    #[tokio::test]
    async fn it_is_closed_when_idle_and_while_held() {
        let (program, args) = echo();
        let w = Warm::closing_after(Duration::from_millis(200));
        w.prepare(&program, &args);
        tokio::time::sleep(Duration::from_millis(700)).await;
        assert_eq!(ask(&w, &program, &args).await, None);

        let w = Warm::default();
        w.prepare(&program, &args);
        let held = w.hold().await;
        w.prepare(&program, &args); // not while a tool is being replaced
        assert_eq!(ask(&w, &program, &args).await, None);
        drop(held);
        w.prepare(&program, &args);
        assert!(ask(&w, &program, &args).await.is_some());

        w.prepare(&program, &args);
        w.close().await;
        w.prepare(&program, &args);
        assert_eq!(ask(&w, &program, &args).await, None);
    }
}
