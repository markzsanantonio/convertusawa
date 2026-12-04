//! Subprocess plumbing: every tool (yt-dlp, FFmpeg, Deno) is started with its
//! console hidden, through `run_command` for quick calls and
//! `spawn_streaming` for downloads whose output is read line by line.

use std::io::{self, BufRead, BufReader, Read};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use super::utilities::Event;

/// Keeps a console program from flashing a window.
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// How long `end_process` waits after terminating before it gives up.
pub const END_PROCESS_TIMEOUT: Duration = Duration::from_secs(5);

const POLL_INTERVAL: Duration = Duration::from_millis(15);

/// `subprocess.CompletedProcess`: the exit code and both streams, decoded
/// as UTF-8 with bad bytes replaced and newlines normalised to `\n`.
#[derive(Clone, Debug, Default)]
pub struct CompletedProcess {
    pub returncode: i64,
    pub stdout: String,
    pub stderr: String,
}

/// Why `run_command` produced no result.
#[derive(Debug)]
pub enum RunError {
    /// The program is not on PATH (FileNotFoundError).
    NotFound,
    /// It did not finish in time and was killed (TimeoutExpired).
    TimedOut,
    /// Any other failure to start it (OSError).
    Os(io::Error),
    /// `RunOptions::cancel` was set, and the process tree was ended.
    Cancelled,
}

/// How to start a process. `Default` is: inherit the working folder and
/// environment, stdin closed, no timeout, no cancel.
#[derive(Clone, Debug, Default)]
pub struct RunOptions<'a> {
    pub cwd: Option<&'a Path>,
    pub env: Vec<(&'a str, &'a str)>,
    pub timeout: Option<Duration>,
    /// Ends the process tree as soon as this is set.
    pub cancel: Option<&'a Event>,
}

fn command(program: &str, args: &[String], opts: &RunOptions) -> Command {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null());

    if let Some(cwd) = opts.cwd {
        cmd.current_dir(cwd);
    }

    for (key, value) in &opts.env {
        cmd.env(key, value);
    }

    cmd
}

fn spawn_error(e: io::Error) -> RunError {
    if e.kind() == io::ErrorKind::NotFound {
        RunError::NotFound
    } else {
        RunError::Os(e)
    }
}

fn exit_code(status: std::process::ExitStatus) -> i64 {
    // Windows exit codes are unsigned, and Python reports them that way.
    status.code().map_or(-1, |code| code as u32 as i64)
}

/// Decodes like Python's text mode: UTF-8 with replacement, and `\r\n` or a
/// lone `\r` read as `\n`.
fn decode_text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes)
        .replace("\r\n", "\n")
        .replace('\r', "\n")
}

/// `subprocess.run(..., capture_output=True)` with the console hidden and an
/// optional hard timeout, after which the process is killed.
pub fn run_command(
    program: &str,
    args: &[String],
    opts: &RunOptions,
) -> Result<CompletedProcess, RunError> {
    let mut child = {
        let mut cmd = command(program, args, opts);
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
        cmd.spawn().map_err(spawn_error)?
    };

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let read_all = |pipe: Option<Box<dyn Read + Send>>| {
        thread::spawn(move || {
            let mut bytes = Vec::new();

            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_end(&mut bytes);
            }

            bytes
        })
    };
    let out_reader = read_all(stdout.map(|p| Box::new(p) as Box<dyn Read + Send>));
    let err_reader = read_all(stderr.map(|p| Box::new(p) as Box<dyn Read + Send>));
    let deadline = opts.timeout.map(|timeout| Instant::now() + timeout);

    // Both pipes are drained on their own threads, so a chatty process can
    // never block on a full pipe while we wait for it. The deadline covers
    // the reading too, as Python's communicate() does.
    let status = loop {
        let status = child.try_wait().map_err(RunError::Os)?;

        if let Some(status) = status
            && out_reader.is_finished()
            && err_reader.is_finished()
        {
            break status;
        }

        if opts.cancel.is_some_and(Event::is_set) {
            kill_tree(child.id());
            let _ = child.kill();
            let _ = child.wait();

            return Err(RunError::Cancelled);
        }

        if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            let _ = child.kill();
            let _ = child.wait();

            return Err(RunError::TimedOut);
        }

        thread::sleep(POLL_INTERVAL);
    };

    Ok(CompletedProcess {
        returncode: exit_code(status),
        stdout: decode_text(&out_reader.join().unwrap_or_default()),
        stderr: decode_text(&err_reader.join().unwrap_or_default()),
    })
}

/// A running process that more than one thread may need to reach - the
/// reader waits on it while another thread stops it.
#[derive(Clone)]
pub struct ProcessHandle {
    child: Arc<Mutex<Child>>,
    pid: u32,
}

impl ProcessHandle {
    fn new(child: Child) -> Self {
        let pid = child.id();

        Self {
            child: Arc::new(Mutex::new(child)),
            pid,
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Child> {
        self.child.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn id(&self) -> u32 {
        self.pid
    }

    /// `Popen.poll()`: the exit code once it has exited, otherwise None.
    pub fn poll(&self) -> Option<i64> {
        self.lock().try_wait().ok().flatten().map(exit_code)
    }

    /// `Popen.terminate()` - on Windows the same hard stop as `kill()`.
    /// Harmless on a process that has already exited.
    pub fn terminate(&self) {
        let _ = self.lock().kill();
    }

    pub fn kill(&self) {
        self.terminate();
    }

    /// Waits for it to exit, without holding it locked - so another thread
    /// can still stop it meanwhile.
    pub fn wait(&self) -> i64 {
        loop {
            if let Some(code) = self.wait_timeout(Duration::from_secs(3600)) {
                return code;
            }
        }
    }

    /// The exit code, or None if it is still running after `timeout`.
    pub fn wait_timeout(&self, timeout: Duration) -> Option<i64> {
        let deadline = Instant::now() + timeout;

        loop {
            match self.lock().try_wait() {
                Ok(Some(status)) => return Some(exit_code(status)),
                Ok(None) => {}
                Err(_) => return Some(-1),
            }

            if Instant::now() >= deadline {
                return None;
            }

            thread::sleep(POLL_INTERVAL);
        }
    }
}

/// Reads a process's output a line at a time, the way Python's text mode
/// does: UTF-8 with bad bytes replaced, and `\n`, `\r\n` or a lone `\r` all
/// ending a line.
pub struct LineReader {
    inner: BufReader<Box<dyn Read + Send>>,
    pending_cr: bool,
}

impl LineReader {
    pub fn new(reader: Box<dyn Read + Send>) -> Self {
        Self {
            inner: BufReader::new(reader),
            pending_cr: false,
        }
    }

    /// The next line without its terminator, and whether it had one - only
    /// the last line of a stream can lack it. None at the end of the stream
    /// or when the pipe breaks.
    pub fn read_line(&mut self) -> Option<(String, bool)> {
        let mut bytes = Vec::new();

        loop {
            let buf = match self.inner.fill_buf() {
                Ok(buf) => buf,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => &[],
            };

            if buf.is_empty() {
                return (!bytes.is_empty())
                    .then(|| (String::from_utf8_lossy(&bytes).into_owned(), false));
            }

            // The \n of a \r\n that straddled the last read.
            if std::mem::take(&mut self.pending_cr) && buf[0] == b'\n' {
                self.inner.consume(1);
                continue;
            }

            match buf.iter().position(|&b| b == b'\n' || b == b'\r') {
                Some(index) => {
                    bytes.extend_from_slice(&buf[..index]);
                    let ended_by_cr = buf[index] == b'\r';
                    let crlf = ended_by_cr && buf.get(index + 1) == Some(&b'\n');
                    self.inner.consume(index + 1 + usize::from(crlf));
                    self.pending_cr = ended_by_cr && !crlf;

                    return Some((String::from_utf8_lossy(&bytes).into_owned(), true));
                }
                None => {
                    let len = buf.len();
                    bytes.extend_from_slice(buf);
                    self.inner.consume(len);
                }
            }
        }
    }
}

impl Iterator for LineReader {
    type Item = String;

    fn next(&mut self) -> Option<String> {
        self.read_line().map(|(line, _)| line)
    }
}

/// A process started to stream: its handle, and its output with stderr
/// folded into stdout.
pub struct StreamedProcess {
    pub process: ProcessHandle,
    pub stdout: LineReader,
}

/// `subprocess.Popen(..., stdout=PIPE, stderr=STDOUT)` with the console
/// hidden and stdin closed - for commands that stream instead of finishing
/// (yt-dlp downloads). The caller reads `stdout` and
/// must end the process - see `end_process`.
pub fn spawn_streaming(
    program: &str,
    args: &[String],
    opts: &RunOptions,
) -> io::Result<StreamedProcess> {
    let (reader, writer) = io::pipe()?;

    // The Command holds the writing ends; it is dropped before we return, so
    // the reader sees the end of the stream once the child closes its copies.
    let child = {
        let mut cmd = command(program, args, opts);
        cmd.stdout(writer.try_clone()?).stderr(writer);
        cmd.spawn()?
    };

    Ok(StreamedProcess {
        process: ProcessHandle::new(child),
        stdout: LineReader::new(Box::new(reader)),
    })
}

/// Stops a streamed process, escalating to kill so a wedged one can never
/// hold the app open. Safe to call on one that has already exited.
pub fn end_process(process: &ProcessHandle, timeout: Duration) {
    if process.poll().is_none() {
        process.terminate();
    }

    if process.wait_timeout(timeout).is_none() {
        process.kill();
    }
}

/// Ends a process and everything it started - yt-dlp runs FFmpeg as a child,
/// which a plain kill would leave behind holding the half-written file.
pub fn kill_tree(pid: u32) {
    let args = [
        "/PID".to_string(),
        pid.to_string(),
        "/T".to_string(),
        "/F".to_string(),
    ];
    let opts = RunOptions {
        timeout: Some(Duration::from_secs(10)),
        ..Default::default()
    };
    let _ = run_command("taskkill", &args, &opts);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(bytes: &'static [u8]) -> Vec<(String, bool)> {
        let mut reader = LineReader::new(Box::new(bytes));
        std::iter::from_fn(|| reader.read_line()).collect()
    }

    #[test]
    fn line_reader_uses_universal_newlines() {
        assert_eq!(
            lines(b"a\r\nb\nc\rd\r\r\ne"),
            vec![
                ("a".into(), true),
                ("b".into(), true),
                ("c".into(), true),
                ("d".into(), true),
                ("".into(), true),
                ("e".into(), false)
            ]
        );
        assert!(lines(b"").is_empty());
    }

    #[test]
    fn text_is_decoded_lossily_with_newlines_normalised() {
        assert_eq!(decode_text(b"x\r\ny\rz\xff"), "x\ny\nz\u{fffd}");
    }
}
