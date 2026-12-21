//! The elevated half of a live recording.
//!
//! PresentMon needs admin rights, but the app runs without them. A normal
//! process can neither read the CSV an elevated PresentMon is still writing
//! (it opens the file without sharing) nor end it. So the app starts a second
//! copy of itself as administrator with [`FLAG`]. That copy runs PresentMon,
//! sends its frames back over a loopback connection, and ends PresentMon as
//! soon as the app closes the connection, on purpose or by crashing.
//!
//! The elevated copy writes no files, and it takes only numbers from its
//! command line: it always runs the PresentMon that sits next to it.
//!
//! On the connection the recorder sends the token, then PresentMon's CSV
//! lines. Its own messages start with `#`: [`READY`] and [`ERROR`].

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::capture::live_args;
use crate::{Error, Result};

/// Command line flag that turns the app into the recorder.
pub const FLAG: &str = "--record-frames";
pub(crate) const READY: &str = "#ready";
pub(crate) const ERROR: &str = "#error ";

/// PresentMon counts as recording once it has run this long: a failure to
/// start the trace session ends it well before.
const SETTLE: Duration = Duration::from_millis(1500);
const POLL: Duration = Duration::from_millis(100);
/// How long the elevated copy may take to connect once it was allowed to run.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
const TOKEN_TIMEOUT: Duration = Duration::from_secs(2);

/// What the app tells the recorder on its command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub port: u16,
    /// Proves to the app that the connection comes from its own recorder.
    pub token: String,
    /// PresentMon stops by itself after this long, whatever else happens.
    pub seconds: u32,
}

impl Request {
    /// Arguments for the recorder. None of them needs quoting.
    pub fn to_args(&self) -> Vec<String> {
        vec![
            FLAG.to_string(),
            self.port.to_string(),
            self.token.clone(),
            self.seconds.to_string(),
        ]
    }

    /// Reads the arguments after the program name. `None` when this is a
    /// normal start of the app; an error when the flag is there but the rest
    /// is not what [`Request::to_args`] writes.
    pub fn from_args(args: &[String]) -> Option<Result<Self>> {
        if args.first().map(String::as_str) != Some(FLAG) {
            return None;
        }
        let parsed = match args {
            [_, port, token, seconds]
                if !token.is_empty() && token.bytes().all(|b| b.is_ascii_hexdigit()) =>
            {
                port.parse()
                    .ok()
                    .zip(seconds.parse().ok())
                    .map(|(port, seconds)| Self {
                        port,
                        token: token.clone(),
                        seconds,
                    })
            }
            _ => None,
        };
        Some(parsed.ok_or_else(|| Error::Invalid(format!("bad arguments after {FLAG}"))))
    }
}

/// 128 random bits as hex. The standard library seeds each `RandomState`
/// process from the system's random source.
fn new_token() -> String {
    let part = || {
        let mut hasher = RandomState::new().build_hasher();
        hasher.write_u128(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos()),
        );
        hasher.finish()
    };
    format!("{:016x}{:016x}", part(), part())
}

/// App side: opens a loopback port, calls `launch` to start the recorder and
/// waits for it to connect with the right token.
pub(crate) fn connect(
    seconds: u32,
    launch: impl FnOnce(&Request) -> Result<()>,
) -> Result<TcpStream> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    listener.set_nonblocking(true)?;
    let request = Request {
        port: listener.local_addr()?.port(),
        token: new_token(),
        seconds,
    };
    launch(&request)?;
    let begun = Instant::now();
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                if has_token(&stream, &request.token) {
                    stream.set_read_timeout(None)?;
                    return Ok(stream);
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(POLL),
            Err(e) => return Err(e.into()),
        }
        if begun.elapsed() > CONNECT_TIMEOUT {
            return Err(Error::Invalid(
                "the frame recorder did not start in time".into(),
            ));
        }
    }
}

fn has_token(mut stream: &TcpStream, token: &str) -> bool {
    let mut got = vec![0; token.len() + 1];
    stream.set_nonblocking(false).is_ok()
        && stream.set_read_timeout(Some(TOKEN_TIMEOUT)).is_ok()
        && stream.read_exact(&mut got).is_ok()
        && got.strip_suffix(b"\n") == Some(token.as_bytes())
}

/// Recorder side: runs PresentMon and forwards its frames until the app
/// closes the connection or PresentMon ends. PresentMon is gone when this
/// returns.
pub fn serve(request: &Request, presentmon: &Path) -> Result<()> {
    let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, request.port))?;
    let out = Arc::new(Mutex::new(stream.try_clone()?));
    send(&out, &request.token)?;

    let mut child = match command(presentmon)
        .args(live_args(request.seconds))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        Err(e) => {
            let message = format!("could not start PresentMon ({}): {e}", presentmon.display());
            let _ = send(&out, &format!("{ERROR}{message}"));
            return Err(Error::Invalid(message));
        }
    };

    // The app never sends anything, so a finished read means it is gone.
    let app_gone = Arc::new(AtomicBool::new(false));
    std::thread::spawn({
        let app_gone = app_gone.clone();
        let mut stream = stream;
        move || {
            let _ = stream.read(&mut [0]);
            app_gone.store(true, Ordering::SeqCst);
        }
    });
    let frames = child.stdout.take().map(|stdout| {
        let out = out.clone();
        std::thread::spawn(move || {
            // Keeps reading when sending fails, so PresentMon never blocks
            // on a full pipe while it is being ended.
            for_each_line(stdout, |line| {
                let _ = send(&out, line);
            })
        })
    });
    let messages = child.stderr.take().map(|stderr| {
        std::thread::spawn(move || {
            let mut text = Vec::new();
            for_each_line(stderr, |line| text.push(line.trim().to_string()));
            text
        })
    });

    let begun = Instant::now();
    let mut ready = false;
    let status = loop {
        match child.try_wait() {
            Ok(None) if !app_gone.load(Ordering::SeqCst) => {}
            Ok(Some(status)) => break Some(status),
            // The app is gone, or PresentMon can't be watched any more.
            _ => break None,
        }
        if !ready && begun.elapsed() >= SETTLE {
            ready = true;
            let _ = send(&out, READY);
        }
        std::thread::sleep(POLL);
    };
    let Some(status) = status else {
        let _ = child.kill();
        let _ = child.wait();
        // Ending the process leaves its trace session running in Windows.
        let _ = command(presentmon)
            .args([
                "--terminate_existing_session",
                "--session_name",
                "RustOptima",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        return Ok(());
    };
    // Everything PresentMon wrote goes out before the reason it ended.
    let _ = frames.map(|t| t.join());
    let messages = messages
        .and_then(|t| t.join().ok())
        .unwrap_or_default()
        .join(" ");
    let message = format!("PresentMon stopped ({status}) {messages}");
    let _ = send(&out, &format!("{ERROR}{}", message.trim()));
    let _ = out.lock().unwrap().shutdown(Shutdown::Both);
    Ok(())
}

fn command(program: &Path) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

fn send(out: &Mutex<TcpStream>, line: &str) -> std::io::Result<()> {
    // One write per line, so lines from different threads never mix.
    out.lock()
        .unwrap()
        .write_all(format!("{line}\n").as_bytes())
}

/// Calls `f` for every complete line, without its line ending or a BOM.
pub(crate) fn for_each_line(input: impl Read, mut f: impl FnMut(&str)) {
    let mut input = BufReader::new(input);
    let mut line = Vec::new();
    while matches!(input.read_until(b'\n', &mut line), Ok(n) if n > 0) {
        // A last line without its ending was cut off mid-write.
        if line.last() == Some(&b'\n') {
            f(String::from_utf8_lossy(&line)
                .trim_start_matches('\u{feff}')
                .trim_end());
        }
        line.clear();
    }
}

/// Starts this program again as administrator with the recorder's arguments.
/// Returns once the admin prompt was answered.
#[cfg(windows)]
pub fn launch_elevated(request: &Request) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::ERROR_CANCELLED;
    use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW};
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

    let wide = |s: &std::ffi::OsStr| s.encode_wide().chain([0]).collect::<Vec<u16>>();
    let exe = wide(std::env::current_exe()?.as_os_str());
    let verb = wide("runas".as_ref());
    let parameters = wide(request.to_args().join(" ").as_ref());
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        // This thread has no message loop, so the call must finish the
        // launch before it returns.
        fMask: SEE_MASK_NOASYNC,
        lpVerb: verb.as_ptr(),
        lpFile: exe.as_ptr(),
        lpParameters: parameters.as_ptr(),
        nShow: SW_HIDE,
        ..Default::default()
    };
    // SAFETY: `info` is fully set up and its strings outlive the call.
    if unsafe { ShellExecuteExW(&mut info) } != 0 {
        return Ok(());
    }
    let e = std::io::Error::last_os_error();
    Err(if e.raw_os_error() == Some(ERROR_CANCELLED as i32) {
        Error::Invalid(
            "the admin prompt was declined; recording frame times needs admin rights".into(),
        )
    } else {
        e.into()
    })
}

#[cfg(not(windows))]
pub fn launch_elevated(_: &Request) -> Result<()> {
    Err(Error::Invalid("recording needs Windows".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(args: &[&str]) -> Vec<String> {
        args.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn arguments_round_trip() {
        let request = Request {
            port: 50123,
            token: new_token(),
            seconds: 2700,
        };
        let args = request.to_args();
        assert_eq!(Request::from_args(&args).unwrap().unwrap(), request);
        // They are joined with spaces for the elevated start.
        assert!(args.iter().all(|a| !a.contains([' ', '"', '\\'])));
    }

    #[test]
    fn a_normal_start_is_not_a_recorder() {
        assert!(Request::from_args(&[]).is_none());
        assert!(Request::from_args(&strings(&["--other", "1"])).is_none());
    }

    #[test]
    fn bad_recorder_arguments_are_refused() {
        for args in [
            &[FLAG][..],
            &[FLAG, "1", "ab"],
            &[FLAG, "99999", "ab", "10"],
            &[FLAG, "1", "", "10"],
            &[FLAG, "1", "not hex", "10"],
            &[FLAG, "1", "ab", "10", "C:\\evil.exe"],
        ] {
            assert!(
                Request::from_args(&strings(args)).unwrap().is_err(),
                "{args:?}"
            );
        }
    }

    #[test]
    fn tokens_differ() {
        assert_eq!(new_token().len(), 32);
        assert_ne!(new_token(), new_token());
    }

    #[test]
    fn a_stranger_on_the_port_is_ignored() {
        let mut keep = Vec::new();
        let stream = connect(1, |request| {
            let mut stranger = TcpStream::connect((Ipv4Addr::LOCALHOST, request.port))?;
            stranger.write_all(b"00000000000000000000000000000000\n")?;
            let mut ours = TcpStream::connect((Ipv4Addr::LOCALHOST, request.port))?;
            ours.write_all(format!("{}\nhello\n", request.token).as_bytes())?;
            keep.push(stranger);
            keep.push(ours);
            Ok(())
        })
        .unwrap();
        keep.clear();
        let mut lines = Vec::new();
        for_each_line(stream, |l| lines.push(l.to_string()));
        assert_eq!(lines, ["hello"]);
    }

    #[test]
    fn a_declined_prompt_is_reported() {
        let err = connect(1, |_| Err(Error::Invalid("declined".into()))).unwrap_err();
        assert_eq!(err.to_string(), "declined");
    }
}
