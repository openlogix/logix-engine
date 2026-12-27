//! Runs a packaged tool as a subprocess (docs/architecture.md, "Process
//! isolation"): its own working folder and a minimal environment, output
//! captured, and on cancel its whole process tree stopped: asked to exit
//! first (SIGTERM), so tools can finish writing files, then killed after a
//! short grace period.

use std::ffi::OsString;
use std::path::Path;
use std::process::{ExitStatus, Stdio};

use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

/// A finished tool run.
#[derive(Debug)]
pub struct ToolRun {
    pub status: ExitStatus,
    /// stdout and stderr lines, in the order they arrived. A carriage
    /// return also ends a line, so progress bars become separate lines.
    /// Empty lines are left out.
    pub output: String,
}

#[derive(Debug)]
pub enum RunError {
    Cancelled,
    /// The tool couldn't be started.
    Spawn(std::io::Error),
}

/// Runs `program` with `args` in `cwd`. The environment has only PATH (the
/// package's bin folder first), HOME and TMPDIR, so results don't depend on
/// the user's shell setup.
pub async fn run_tool(
    program: &Path,
    args: &[OsString],
    cwd: &Path,
    bin_dir: &Path,
    cancel: &CancellationToken,
) -> Result<ToolRun, RunError> {
    run_tool_with(program, args, cwd, bin_dir, cancel, &|_, _| {}).await
}

/// Like run_tool, calling `on_line` with each output line as it arrives,
/// such as to read progress or show it, and whether the tool will print
/// over it (`redraw`: a bare carriage return ended it, as progress bars
/// do; `\r\n` counts as a newline). How lines are shown is up to the
/// output rules (src/output_rules.rs).
pub async fn run_tool_with(
    program: &Path,
    args: &[OsString],
    cwd: &Path,
    bin_dir: &Path,
    cancel: &CancellationToken,
    on_line: &(dyn Fn(&str, bool) + Send + Sync),
) -> Result<ToolRun, RunError> {
    if cancel.is_cancelled() {
        return Err(RunError::Cancelled);
    }
    let path = crate::commands::tool_path(bin_dir);
    let mut cmd = Command::new(program);
    cmd.args(args)
        .current_dir(cwd)
        .env_clear()
        .env("PATH", path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    for (var, value) in crate::commands::tool_env(bin_dir) {
        cmd.env(var, value);
    }
    for var in crate::commands::KEPT_VARS {
        if let Some(v) = std::env::var_os(var) {
            cmd.env(var, v);
        }
    }
    // Its own temporary folder, deleted when the run ends.
    let run_temp = RunTemp::new();
    if let Some(t) = &run_temp {
        for var in TEMP_VARS {
            cmd.env(var, &t.0);
        }
    }
    #[cfg(unix)]
    cmd.process_group(0);

    log::info!(
        "Running {} {} (in {})",
        program.display(),
        args.iter()
            .map(|a| a.to_string_lossy())
            .collect::<Vec<_>>()
            .join(" "),
        cwd.display()
    );
    let mut child = cmd.spawn().map_err(RunError::Spawn)?;
    let pid = child.id();
    // macOS and Linux: ends the tool if the engine is killed.
    #[cfg(unix)]
    let _watcher = pid.and_then(watch_engine);
    // Windows: the tool and every process it starts are in a job, which
    // Stop ends (and which ends with the engine).
    #[cfg(windows)]
    let job = child
        .raw_handle()
        .and_then(windows_job::ToolJob::for_process);

    let (tx, mut rx) = mpsc::unbounded_channel::<(String, bool)>();
    for stream in [
        child
            .stdout
            .take()
            .map(|s| Box::new(s) as Box<dyn tokio::io::AsyncRead + Unpin + Send>),
        child
            .stderr
            .take()
            .map(|s| Box::new(s) as Box<dyn tokio::io::AsyncRead + Unpin + Send>),
    ]
    .into_iter()
    .flatten()
    {
        let tx = tx.clone();
        tokio::spawn(async move {
            let mut stream = stream;
            let mut buf = [0u8; 4096];
            let mut lines = LineSplitter::default();
            loop {
                let n = match stream.read(&mut buf).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                for &b in &buf[..n] {
                    if let Some(line) = lines.push(b) {
                        let _ = tx.send(line);
                    }
                }
            }
            if let Some(line) = lines.finish() {
                let _ = tx.send(line);
            }
        });
    }
    drop(tx);

    let mut output = Vec::new();
    let status = loop {
        tokio::select! {
            line = rx.recv() => match line {
                Some((l, redraw)) => {
                    on_line(&l, redraw);
                    output.push(l);
                }
                None => break child.wait().await.map_err(RunError::Spawn)?,
            },
            _ = cancel.cancelled() => {
                // Ask first, so tools can finish writing their files, such
                // as a waveform; then force whatever is left.
                // Windows has no such request for programs without a
                // console: the job ends the tree at once.
                #[cfg(windows)]
                if let Some(job) = &job {
                    job.terminate();
                }
                signal_tree(pid, Signal::Terminate);
                let exited = tokio::time::timeout(STOP_GRACE, child.wait()).await;
                signal_tree(pid, Signal::Kill);
                if exited.is_err() {
                    let _ = child.kill().await;
                }
                log::info!("Stopped {}", program.display());
                return Err(RunError::Cancelled);
            }
        }
    };
    let output = output.join("\n");
    log::debug!("{} exited with {status}:\n{output}", program.display());
    Ok(ToolRun { status, output })
}

/// Splits a tool's output into lines, ended by `\n`, `\r\n` or a bare
/// `\r`, and tells which ones a bare `\r` ended (the tool prints over
/// them). Empty lines are left out. Carriage returns right before a `\n`
/// make a newline, however many: a Windows program that prints `\r\n`
/// to a pipe in text mode writes `\r\r\n`, as icesprog does, and those
/// lines aren't redrawn (only "done" was left of icesprog's output, the
/// user's Windows test, 2026-11-24).
#[derive(Default)]
struct LineSplitter {
    line: Vec<u8>,
    /// A `\r` was the last byte: it ends the line as a redraw unless a
    /// `\n` follows.
    pending_cr: bool,
}

impl LineSplitter {
    /// Takes the next byte; returns a line it ends, with its redraw flag.
    fn push(&mut self, b: u8) -> Option<(String, bool)> {
        if self.pending_cr {
            if b == b'\r' {
                return None;
            }
            self.pending_cr = false;
            if b == b'\n' {
                return self.take(false);
            }
            let ended = self.take(true);
            self.accept(b);
            return ended;
        }
        match b {
            b'\n' => self.take(false),
            b'\r' => {
                self.pending_cr = true;
                None
            }
            _ => {
                self.line.push(b);
                None
            }
        }
    }

    /// A byte after a carriage return: the start of the next line.
    fn accept(&mut self, b: u8) {
        match b {
            b'\r' => self.pending_cr = true,
            b'\n' => {}
            _ => self.line.push(b),
        }
    }

    /// The line left at the end of the output. Nothing prints over it, so
    /// it isn't a redraw even if a carriage return ended it.
    fn finish(&mut self) -> Option<(String, bool)> {
        self.pending_cr = false;
        self.take(false)
    }

    fn take(&mut self, redraw: bool) -> Option<(String, bool)> {
        if self.line.is_empty() {
            return None;
        }
        let text = String::from_utf8_lossy(&self.line).into_owned();
        self.line.clear();
        Some((text, redraw))
    }
}

/// A command line for people to read: the program's file name and its
/// arguments, quoting arguments that have spaces or quotes.
pub fn command_line(program: &Path, args: &[OsString]) -> String {
    let mut words = vec![crate::commands::tool_name(program)];
    for a in args {
        let a = a.to_string_lossy();
        if a.is_empty() || a.contains([' ', '"', '\'', '\t']) {
            words.push(format!("'{}'", a.replace('\'', "'\\''")));
        } else {
            words.push(a.into_owned());
        }
    }
    words.join(" ")
}

/// The variables that name the temporary folder.
#[cfg(windows)]
const TEMP_VARS: &[&str] = &["TEMP", "TMP"];
#[cfg(not(windows))]
const TEMP_VARS: &[&str] = &["TMPDIR"];

/// A temporary folder for one tool run, in the system's, deleted when the
/// run ends. Two runs never share one: yosys on Windows names its folders
/// from a weak random seed, so two runs started together picked the same
/// one and deleted each other's files (seen in CI, 2026-11-13).
struct RunTemp(std::path::PathBuf);

impl RunTemp {
    fn new() -> Option<RunTemp> {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("logix-engine-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).ok()?;
        Some(RunTemp(dir))
    }
}

impl Drop for RunTemp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Starts a small shell that ends a tool and the processes it started when
/// the engine ends, however it ends: it waits on a pipe that only the
/// engine holds, so the system closes it even when the engine is killed,
/// as hosts do. Without it, an endless simulation whose engine was killed
/// ran on with no time limit and filled the disk (found 2026-12-27).
/// Dropped when the tool's run ends, which stops the shell first.
#[cfg(unix)]
fn watch_engine(tool: u32) -> Option<tokio::process::Child> {
    Command::new("/bin/sh")
        .args([
            "-c",
            "read -r _; kill -s KILL -- \"-$0\"",
            &tool.to_string(),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .kill_on_drop(true)
        .spawn()
        .inspect_err(|e| log::warn!("Can't watch over tool {tool}: {e}"))
        .ok()
}

/// How long a stopped tool gets to exit before it is killed.
const STOP_GRACE: std::time::Duration = std::time::Duration::from_secs(2);

#[derive(Clone, Copy)]
enum Signal {
    /// Ask to exit (SIGTERM). vvp, for one, then writes out its waveform.
    Terminate,
    /// Force (SIGKILL).
    Kill,
}

/// Signals the tool and the processes it started, which share its process
/// group.
fn signal_tree(pid: Option<u32>, signal: Signal) {
    #[cfg(unix)]
    if let Some(pid) = pid {
        let sig = match signal {
            Signal::Terminate => libc::SIGTERM,
            Signal::Kill => libc::SIGKILL,
        };
        // SAFETY: killpg only sends a signal; a stale group ID fails harmlessly.
        unsafe {
            libc::killpg(pid as libc::pid_t, sig);
        }
    }
    #[cfg(not(unix))]
    let _ = (pid, signal);
}

/// A Windows Job Object holding one tool and the processes it starts.
#[cfg(windows)]
mod windows_job {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject, TerminateJobObject,
    };

    pub struct ToolJob(HANDLE);

    // SAFETY: a job handle may be used from any thread.
    unsafe impl Send for ToolJob {}
    unsafe impl Sync for ToolJob {}

    impl ToolJob {
        /// A job that ends its processes when it's closed, with `process`
        /// in it; None if Windows refuses (the tool then runs outside one).
        pub fn for_process(process: std::os::windows::io::RawHandle) -> Option<ToolJob> {
            // SAFETY: plain Win32 calls on handles this function owns or
            // borrows for the call; failures are checked.
            unsafe {
                let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                if job.is_null() {
                    return None;
                }
                let job = ToolJob(job);
                let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                if SetInformationJobObject(
                    job.0,
                    JobObjectExtendedLimitInformation,
                    &info as *const _ as *const std::ffi::c_void,
                    std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                ) == 0
                    || AssignProcessToJobObject(job.0, process as HANDLE) == 0
                {
                    log::warn!("Can't put a tool in a job: Stop may leave its child processes");
                    return None;
                }
                Some(job)
            }
        }

        /// Ends every process in the job.
        pub fn terminate(&self) {
            // SAFETY: the handle is open until drop.
            unsafe {
                TerminateJobObject(self.0, 1);
            }
        }
    }

    impl Drop for ToolJob {
        fn drop(&mut self) {
            // SAFETY: closing the handle this value owns, once.
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[cfg(unix)]
    /// The watcher ends a tool when the engine is gone (its end of the pipe
    /// closes), and leaves it alone when its run ended.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_tool_ends_when_the_engine_is_gone() {
        for engine_gone in [true, false] {
            let mut tool = Command::new("/bin/sh")
                .args(["-c", "sleep 60; true"])
                .process_group(0)
                .kill_on_drop(true)
                .spawn()
                .unwrap();
            let mut watcher = watch_engine(tool.id().unwrap()).unwrap();
            if engine_gone {
                drop(watcher.stdin.take());
            } else {
                drop(watcher);
            }
            let wait = std::time::Duration::from_secs(if engine_gone { 20 } else { 1 });
            let ended = tokio::time::timeout(wait, tool.wait()).await.is_ok();
            assert_eq!(ended, engine_gone);
            signal_tree(tool.id(), Signal::Kill);
        }
    }

    #[tokio::test]
    async fn captures_output_and_status() {
        let tmp = tempfile::tempdir().unwrap();
        let args: Vec<OsString> = vec!["-c".into(), "echo out; echo err >&2; exit 3".into()];
        let run = run_tool(
            Path::new("/bin/sh"),
            &args,
            tmp.path(),
            tmp.path(),
            &CancellationToken::new(),
        )
        .await
        .unwrap();
        assert_eq!(run.status.code(), Some(3));
        assert!(run.output.contains("out") && run.output.contains("err"));
    }

    #[test]
    fn command_lines_quote_spaces() {
        let args: Vec<OsString> = vec!["-p".into(), "synth_ice40 -top main".into(), "it's".into()];
        assert_eq!(
            command_line(Path::new("/pkg/bin/yosys"), &args),
            "yosys -p 'synth_ice40 -top main' 'it'\\''s'"
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn carriage_returns_split_lines_and_mark_redraws() {
        let tmp = tempfile::tempdir().unwrap();
        let args: Vec<OsString> = vec!["-c".into(), r"printf 'a 10%%\rb 50%%\r\nc\n'".into()];
        let seen = std::sync::Mutex::new(Vec::new());
        let run = run_tool_with(
            Path::new("/bin/sh"),
            &args,
            tmp.path(),
            tmp.path(),
            &CancellationToken::new(),
            &|l, redraw| seen.lock().unwrap().push((l.to_string(), redraw)),
        )
        .await
        .unwrap();
        assert_eq!(
            *seen.lock().unwrap(),
            vec![
                ("a 10%".to_string(), true),
                ("b 50%".to_string(), false),
                ("c".to_string(), false)
            ]
        );
        assert_eq!(run.output, "a 10%\nb 50%\nc");
    }

    fn split(bytes: &[u8]) -> Vec<(String, bool)> {
        let mut s = LineSplitter::default();
        let mut lines: Vec<_> = bytes.iter().filter_map(|&b| s.push(b)).collect();
        lines.extend(s.finish());
        lines
    }

    #[test]
    fn iceprog_progress_is_redraws_with_blank_erasers() {
        // iceprog's output while writing, byte for byte (icestorm
        // iceprog/iceprog.c, the write loop): a blank eraser, then each
        // address, both ended by a carriage return.
        let out = b"programming..\n                      \raddr 0x000000   0%\r                      \raddr 0x000100   0%\r                      \rdone.\n";
        assert_eq!(
            split(out),
            vec![
                ("programming..".into(), false),
                ("                      ".into(), true),
                ("addr 0x000000   0%".into(), true),
                ("                      ".into(), true),
                ("addr 0x000100   0%".into(), true),
                ("                      ".into(), true),
                ("done.".into(), false),
            ]
        );
    }

    #[test]
    fn text_mode_line_ends_are_newlines() {
        // icesprog's lines on Windows: its "\r\n" through a text-mode pipe.
        assert_eq!(
            split(b"flash offset: 0x00000000\r\r\nwrite 0x00000000\r\r\ndone\r\n"),
            vec![
                ("flash offset: 0x00000000".into(), false),
                ("write 0x00000000".into(), false),
                ("done".into(), false)
            ]
        );
    }

    #[test]
    fn line_ends() {
        // \r\n is a newline; a final \r isn't a redraw; empty lines go.
        assert_eq!(
            split(b"a\r\n\nb\r\rc\r"),
            vec![("a".into(), false), ("b".into(), true), ("c".into(), false)]
        );
        assert_eq!(split(b"x"), vec![("x".into(), false)]);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn each_run_has_its_own_temporary_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let args: Vec<OsString> = vec!["-c".into(), "echo \"$TMPDIR\"; test -d \"$TMPDIR\"".into()];
        let run = || async {
            let r = run_tool(
                Path::new("/bin/sh"),
                &args,
                tmp.path(),
                tmp.path(),
                &CancellationToken::new(),
            )
            .await
            .unwrap();
            assert!(r.status.success(), "the folder exists during the run");
            std::path::PathBuf::from(r.output.trim())
        };
        let (a, b) = (run().await, run().await);
        assert_ne!(a, b);
        assert!(!a.exists() && !b.exists(), "deleted after the run");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn the_environment_is_minimal() {
        let tmp = tempfile::tempdir().unwrap();
        let args: Vec<OsString> = vec!["-c".into(), "env".into()];
        let run = run_tool(
            Path::new("/bin/sh"),
            &args,
            tmp.path(),
            Path::new("/pkg/bin"),
            &CancellationToken::new(),
        )
        .await
        .unwrap();
        assert!(
            run.output.contains("PATH=/pkg/bin:/usr/bin:/bin"),
            "{}",
            run.output
        );
        assert!(!run.output.contains("CARGO"), "{}", run.output);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn cancel_kills_a_tool_that_ignores_the_request_to_exit() {
        let tmp = tempfile::tempdir().unwrap();
        let args: Vec<OsString> = vec!["-c".into(), "trap '' TERM; sleep 30".into()];
        let cancel = CancellationToken::new();
        let c = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(300)).await;
            c.cancel();
        });
        let start = Instant::now();
        let r = run_tool(Path::new("/bin/sh"), &args, tmp.path(), tmp.path(), &cancel).await;
        assert!(matches!(r, Err(RunError::Cancelled)));
        let took = start.elapsed();
        assert!(
            took >= STOP_GRACE && took < STOP_GRACE + Duration::from_secs(3),
            "{took:?}"
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn cancel_stops_the_process_tree() {
        let tmp = tempfile::tempdir().unwrap();
        let marker = tmp.path().join("child-ran");
        // The child sleeps, then would write a file. Cancelling must stop it.
        let script = format!("(sleep 2; touch {}) & sleep 30", marker.display());
        let args: Vec<OsString> = vec!["-c".into(), script.into()];
        let cancel = CancellationToken::new();
        let c = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(300)).await;
            c.cancel();
        });
        let start = Instant::now();
        let r = run_tool(Path::new("/bin/sh"), &args, tmp.path(), tmp.path(), &cancel).await;
        assert!(matches!(r, Err(RunError::Cancelled)));
        assert!(start.elapsed() < Duration::from_secs(5));
        tokio::time::sleep(Duration::from_secs(3)).await;
        assert!(!marker.exists(), "the background child was stopped too");
    }

    /// PowerShell running `script` (every Windows has it): the program and
    /// its arguments, the script encoded so no quoting rule applies.
    #[cfg(windows)]
    fn powershell(script: &str) -> (std::path::PathBuf, Vec<OsString>) {
        const B64: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let mut encoded = String::new();
        for chunk in bytes.chunks(3) {
            let n = chunk
                .iter()
                .enumerate()
                .fold(0u32, |n, (i, &b)| n | (b as u32) << (16 - 8 * i));
            for i in 0..4 {
                encoded.push(if i <= chunk.len() {
                    B64[(n >> (18 - 6 * i) & 63) as usize] as char
                } else {
                    '='
                });
            }
        }
        let root = std::env::var_os("SystemRoot").unwrap();
        let exe =
            std::path::PathBuf::from(root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
        let args = ["-NoProfile", "-NonInteractive", "-EncodedCommand", &encoded];
        (exe, args.iter().map(OsString::from).collect())
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn captures_output_and_status() {
        let tmp = tempfile::tempdir().unwrap();
        let (exe, args) = powershell("Write-Output out; [Console]::Error.WriteLine('err'); exit 3");
        let run = run_tool(
            &exe,
            &args,
            tmp.path(),
            tmp.path(),
            &CancellationToken::new(),
        )
        .await
        .unwrap();
        assert_eq!(run.status.code(), Some(3));
        assert!(
            run.output.contains("out") && run.output.contains("err"),
            "{}",
            run.output
        );
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn carriage_returns_split_lines_and_mark_redraws() {
        let tmp = tempfile::tempdir().unwrap();
        let (exe, args) = powershell("[Console]::Out.Write(\"a 10%`rb 50%`r`nc`n\")");
        let seen = std::sync::Mutex::new(Vec::new());
        let run = run_tool_with(
            &exe,
            &args,
            tmp.path(),
            tmp.path(),
            &CancellationToken::new(),
            &|l, redraw| seen.lock().unwrap().push((l.to_string(), redraw)),
        )
        .await
        .unwrap();
        assert_eq!(
            *seen.lock().unwrap(),
            vec![
                ("a 10%".to_string(), true),
                ("b 50%".to_string(), false),
                ("c".to_string(), false)
            ]
        );
        assert_eq!(run.output, "a 10%\nb 50%\nc");
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn the_environment_is_minimal() {
        let tmp = tempfile::tempdir().unwrap();
        let (exe, args) =
            powershell("Get-ChildItem env: | ForEach-Object { \"$($_.Name)=$($_.Value)\" }");
        let run = run_tool(
            &exe,
            &args,
            tmp.path(),
            Path::new(r"C:\pkg\bin"),
            &CancellationToken::new(),
        )
        .await
        .unwrap();
        let path = run
            .output
            .lines()
            .find(|l| l.to_ascii_uppercase().starts_with("PATH="))
            .unwrap_or("");
        assert!(path[5..].starts_with(r"C:\pkg\bin;"), "{}", run.output);
        assert!(path.to_ascii_lowercase().contains(r"\system32"), "{path}");
        assert!(!run.output.contains("CARGO"), "{}", run.output);
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn cancel_stops_the_process_tree() {
        let tmp = tempfile::tempdir().unwrap();
        let marker = tmp.path().join("child-ran");
        // A child process sleeps, then would write a file. Stop must end it
        // too: it's in the tool's job.
        let child = format!(
            "Start-Sleep 2; New-Item -ItemType File '{}'",
            marker.display()
        );
        let (exe, mut child_args) = powershell(&child);
        let script = format!(
            "Start-Process -NoNewWindow -FilePath '{}' -ArgumentList '{}'; Start-Sleep 30",
            exe.display(),
            child_args
                .split_off(0)
                .iter()
                .map(|a| a.to_string_lossy())
                .collect::<Vec<_>>()
                .join(" ")
        );
        let (exe, args) = powershell(&script);
        let cancel = CancellationToken::new();
        let c = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(1500)).await;
            c.cancel();
        });
        let start = Instant::now();
        let r = run_tool(&exe, &args, tmp.path(), tmp.path(), &cancel).await;
        assert!(matches!(r, Err(RunError::Cancelled)));
        assert!(
            start.elapsed() < Duration::from_secs(6),
            "{:?}",
            start.elapsed()
        );
        tokio::time::sleep(Duration::from_secs(3)).await;
        assert!(!marker.exists(), "the child process was stopped too");
    }
}
