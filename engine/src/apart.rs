//! Work on what strangers send, in a process of its own: this program again, with a word that says what to do. A file that somebody broke on purpose
//! can bring down a library of others, or keep it busy for ever, or make it take all memory. Then only that process ends, and nobody loses a window.
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// What the other process does: it takes what comes in, up to `most`, and answers once.
pub fn answer(most: usize, work: impl FnOnce(&[u8]) -> Option<Vec<u8>>) {
    extern "C" fn stop(_: libc::c_int) {
        // SAFETY: ends the process at once, which is allowed at any moment.
        unsafe { libc::_exit(1) };
    }
    // A bad file is no reason for macOS to tell the person that Mailwoot broke.
    for signal in [libc::SIGABRT, libc::SIGSEGV, libc::SIGBUS, libc::SIGILL, libc::SIGTRAP] {
        // SAFETY: the handler does nothing but end.
        unsafe { libc::signal(signal, stop as extern "C" fn(libc::c_int) as libc::sighandler_t) };
    }
    let mut bytes = vec![];
    if io::stdin().take(most as u64 + 1).read_to_end(&mut bytes).is_ok() && bytes.len() <= most && let Some(done) = work(&bytes) {
        let _ = io::stdout().write_all(&done);
    }
}

/// Has it done by the other process. `None` when that did not end well, had more than `most` to say, or was not ready in time.
pub fn ask(program: &Path, words: &[&str], bytes: Vec<u8>, most: usize, patience: Duration) -> Option<Vec<u8>> {
    let mut other = Command::new(program).args(words).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let (mut to, from) = (other.stdin.take()?, other.stdout.take()?);
    let (send, wait) = mpsc::channel();
    // Both at once: a pipe holds little, so one that answers before it has heard everything would wait for us, and we for it.
    let said = std::thread::spawn(move || to.write_all(&bytes));
    std::thread::spawn(move || {
        let mut done = vec![];
        let heard = from.take(most as u64 + 1).read_to_end(&mut done);
        let _ = send.send((heard.is_ok() && done.len() <= most && said.join().is_ok_and(|said| said.is_ok())).then_some(done));
    });
    let done = wait.recv_timeout(patience).ok().flatten();
    // One that has said everything ends by itself. Any other is stopped here.
    let until = Instant::now() + Duration::from_secs(1);
    while done.is_some() && Instant::now() < until {
        match other.try_wait() {
            Ok(None) => std::thread::sleep(Duration::from_millis(1)),
            end => return end.ok().flatten().filter(|end| end.success()).and(done),
        }
    }
    let _ = other.kill();
    let _ = other.wait();
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_that_the_other_process_does_harms_this_one() {
        let within = |seconds: f32, program: &str, words: &[&str], bytes: Vec<u8>| super::ask(Path::new(program), words, bytes, 1 << 18, Duration::from_secs_f32(seconds));
        let ask = |program: &str, words: &[&str], bytes: Vec<u8>| within(20.0, program, words, bytes);
        let bytes: Vec<u8> = (0..1 << 18).map(|n| (n * 7 % 251) as u8).collect();
        assert_eq!(ask("/bin/cat", &[], bytes.clone()), Some(bytes.clone()));
        // It says too much, and even without an end.
        assert_eq!(ask("/bin/cat", &[], [&bytes[..], &[1]].concat()), None);
        assert_eq!(ask("/bin/sh", &["-c", "cat > /dev/null; while :; do echo again; done"], vec![]), None);
        // It breaks, does not listen, or is not there.
        assert_eq!(ask("/bin/sh", &["-c", "cat; exit 3"], vec![1]), None);
        assert_eq!(ask("/bin/sh", &["-c", "cat; kill -9 $$"], vec![1]), None);
        assert_eq!(ask("/bin/sh", &["-c", "exec <&-; echo done"], bytes.clone()), None);
        assert_eq!(ask("/nowhere/at/all", &[], vec![]), None);
        // It never ends, whether it says nothing or stays after it said everything that it had to.
        for words in ["sleep 30", "cat; exec >&-; exec sleep 30"] {
            let started = Instant::now();
            assert_eq!(within(0.4, "/bin/sh", &["-c", words], vec![2]), None);
            assert!(started.elapsed() < Duration::from_secs(9), "{words}");
        }
    }
}
