//! Keeping the app (and so the Minecraft server) running when the terminal is closed. Linux only.
//!
//! Three processes: the **keeper** (detached from any terminal) owns a pseudo-terminal and runs the **app** on it; the
//! **window** the person sees only passes keys one way and the screen the other, over a socket only they can open.
//! Closing the terminal kills the window and nothing else. The keeper ends when the app quits.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ratatui::crossterm::terminal;

/// Set for the app when it runs under a keeper, so it can say how to leave it running.
pub const UNDER_KEEPER: &str = "VOXELPORT_BACKGROUND";
/// Ctrl+D leaves without stopping anything.
const DETACH: u8 = 0x04;
const KEYS: u8 = 0;
const SIZE: u8 = 1;

fn socket(data: &Path) -> PathBuf {
    data.join("vp.sock")
}

/// A message from the window to the keeper: what it is, how long, and the bytes.
fn send(to: &mut impl Write, kind: u8, bytes: &[u8]) -> io::Result<()> {
    for part in bytes.chunks(u16::MAX as usize) {
        let mut frame = vec![kind];
        frame.extend((part.len() as u16).to_be_bytes());
        frame.extend(part);
        to.write_all(&frame)?;
    }
    Ok(())
}

fn receive(from: &mut impl Read) -> io::Result<(u8, Vec<u8>)> {
    let mut head = [0u8; 3];
    from.read_exact(&mut head)?;
    let mut body = vec![0u8; u16::from_be_bytes([head[1], head[2]]) as usize];
    from.read_exact(&mut body)?;
    Ok((head[0], body))
}

fn size_bytes(cols: u16, rows: u16) -> [u8; 4] {
    let (c, r) = (cols.to_be_bytes(), rows.to_be_bytes());
    [c[0], c[1], r[0], r[1]]
}

// ─── The window ──────────────────────────────────────────────────────────────

/// Connects to the keeper, starting one if there is none.
fn connect(data: &Path) -> Result<UnixStream, String> {
    let path = socket(data);
    if let Ok(s) = UnixStream::connect(&path) {
        return Ok(s);
    }
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut keeper = Command::new(me);
    keeper.arg("--data").arg(data).arg("--keeper").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // SAFETY: setsid is async-signal-safe; it detaches the keeper from this terminal, so closing it does not reach it.
    unsafe {
        keeper.pre_exec(|| {
            libc::setsid();
            Ok(())
        })
    };
    keeper.spawn().map_err(|e| format!("Could not start in the background: {e}"))?;
    for _ in 0..100 {
        std::thread::sleep(Duration::from_millis(50));
        if let Ok(s) = UnixStream::connect(&path) {
            return Ok(s);
        }
    }
    Err("The background part did not start. Try:  vp --foreground".into())
}

pub fn window(data: &Path) -> Result<(), String> {
    let mut from_keeper = connect(data)?;
    let to_keeper = Arc::new(Mutex::new(from_keeper.try_clone().map_err(|e| e.to_string())?));
    terminal::enable_raw_mode().map_err(|e| format!("This needs an interactive terminal ({e})."))?;
    let mut screen = io::stdout();
    let _ = screen.write_all(b"\x1b[?1049h\x1b[?25l\x1b[2J\x1b[H");
    let _ = screen.flush();

    let mut last = terminal::size().unwrap_or((80, 24));
    let _ = send(&mut *to_keeper.lock().unwrap(), SIZE, &size_bytes(last.0, last.1));

    let left = Arc::new(AtomicBool::new(false));
    let (keys_to, keys_left) = (to_keeper.clone(), left.clone());
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        let mut keyboard = io::stdin();
        while let Ok(n) = keyboard.read(&mut buf) {
            if n == 0 {
                break;
            }
            let detach = buf[..n].iter().position(|&b| b == DETACH);
            let mut to = keys_to.lock().unwrap();
            if send(&mut *to, KEYS, &buf[..detach.unwrap_or(n)]).is_err() {
                break;
            }
            if detach.is_some() {
                keys_left.store(true, Ordering::SeqCst);
                let _ = to.shutdown(std::net::Shutdown::Both);
                break;
            }
        }
    });
    let size_to = to_keeper.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(250));
        let now = terminal::size().unwrap_or(last);
        if now != last {
            last = now;
            if send(&mut *size_to.lock().unwrap(), SIZE, &size_bytes(now.0, now.1)).is_err() {
                break;
            }
        }
    });

    let mut buf = [0u8; 65536];
    while let Ok(n) = from_keeper.read(&mut buf) {
        if n == 0 || screen.write_all(&buf[..n]).and_then(|()| screen.flush()).is_err() {
            break;
        }
    }

    let _ = terminal::disable_raw_mode();
    let _ = screen.write_all(b"\x1b[?1049l\x1b[?25h");
    let _ = screen.flush();
    // The keeper removes its socket before it hangs up when the app has quit; otherwise it is still there.
    if left.load(Ordering::SeqCst) || socket(data).exists() {
        println!("VoxelPort is still running in the background, with its server. Type  vp  to come back.");
    }
    Ok(())
}

// ─── The keeper ──────────────────────────────────────────────────────────────

fn resize(terminal: &File, app: i32, body: &[u8]) {
    let &[c1, c2, r1, r2] = body else { return };
    let size = libc::winsize { ws_col: u16::from_be_bytes([c1, c2]), ws_row: u16::from_be_bytes([r1, r2]), ws_xpixel: 0, ws_ypixel: 0 };
    // SAFETY: a valid descriptor and a fully initialised winsize; the signal goes to the app's own process group.
    unsafe {
        libc::ioctl(terminal.as_raw_fd(), libc::TIOCSWINSZ, &size);
        // Also when the size is unchanged: a window that just opened needs the whole screen drawn again.
        libc::kill(-app, libc::SIGWINCH);
    }
}

/// Makes `stream` the window in use (an older one is closed) and passes its keys to the app.
fn adopt(stream: UnixStream, current: &Mutex<Option<UnixStream>>, terminal: &File, app: i32) {
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let (Ok(out), Ok(mut terminal)) = (stream.try_clone(), terminal.try_clone()) else { return };
    if let Some(old) = current.lock().unwrap().replace(out) {
        let _ = old.shutdown(std::net::Shutdown::Both);
    }
    let mut input = stream;
    std::thread::spawn(move || {
        while let Ok((kind, body)) = receive(&mut input) {
            match kind {
                KEYS if terminal.write_all(&body).is_err() => break,
                SIZE => resize(&terminal, app, &body),
                _ => {}
            }
        }
    });
}

pub fn keeper(data: &Path) -> Result<(), String> {
    let path = socket(data);
    if UnixStream::connect(&path).is_ok() {
        return Ok(()); // there is one already
    }
    let _ = fs::remove_file(&path);
    let listener = UnixListener::bind(&path).map_err(|e| e.to_string())?;
    // Whoever can open this socket controls the server, so only its owner may.
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).map_err(|e| e.to_string())?;
    let (first, _) = listener.accept().map_err(|e| e.to_string())?;

    let (mut ours, mut theirs) = (-1, -1);
    // SAFETY: openpty fills the two descriptors; the other arguments are optional and left null.
    if unsafe { libc::openpty(&mut ours, &mut theirs, std::ptr::null_mut(), std::ptr::null(), std::ptr::null()) } != 0 {
        return Err(io::Error::last_os_error().to_string());
    }
    // SAFETY: both descriptors were just opened and are owned by these Files alone.
    let (terminal, theirs) = unsafe { (File::from_raw_fd(ours), File::from_raw_fd(theirs)) };
    // The app must not inherit the keeper's end.
    // SAFETY: a valid descriptor.
    unsafe { libc::fcntl(terminal.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) };

    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let end = || theirs.try_clone().map(Stdio::from).map_err(|e| e.to_string());
    let mut app = Command::new(me);
    app.arg("--data").arg(data).arg("--foreground").env(UNDER_KEEPER, "1").stdin(end()?).stdout(end()?).stderr(end()?);
    // SAFETY: both calls are async-signal-safe; the app gets its own session with the pseudo-terminal as its terminal.
    unsafe {
        app.pre_exec(|| {
            libc::setsid();
            libc::ioctl(0, libc::TIOCSCTTY, 0);
            Ok(())
        })
    };
    let mut child = app.spawn().map_err(|e| e.to_string())?;
    drop(app);
    drop(theirs);
    let pid = child.id() as i32;

    let current: Arc<Mutex<Option<UnixStream>>> = Arc::default();
    adopt(first, &current, &terminal, pid);

    // The screen is always read, window or not: an app whose output nobody takes would stop.
    let (mut output, shown) = (terminal.try_clone().map_err(|e| e.to_string())?, current.clone());
    let drain = std::thread::spawn(move || {
        let mut buf = [0u8; 65536];
        while let Ok(n) = output.read(&mut buf) {
            if n == 0 {
                break;
            }
            let mut window = shown.lock().unwrap();
            if window.as_mut().is_some_and(|w| w.write_all(&buf[..n]).is_err()) {
                *window = None;
            }
        }
    });
    let (windows, accepting) = (current.clone(), terminal.try_clone().map_err(|e| e.to_string())?);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            adopt(stream, &windows, &accepting, pid);
        }
    });

    let _ = child.wait();
    let _ = fs::remove_file(&path);
    let _ = drain.join();
    if let Some(window) = current.lock().unwrap().take() {
        let _ = window.shutdown(std::net::Shutdown::Both);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_arrive_whole_and_in_order() {
        let mut wire = Vec::new();
        send(&mut wire, KEYS, b"say hi\r").unwrap();
        send(&mut wire, SIZE, &size_bytes(120, 40)).unwrap();
        send(&mut wire, KEYS, &vec![7; 70_000]).unwrap();
        let mut from = wire.as_slice();
        assert_eq!(receive(&mut from).unwrap(), (KEYS, b"say hi\r".to_vec()));
        assert_eq!(receive(&mut from).unwrap(), (SIZE, vec![0, 120, 0, 40]));
        assert_eq!(receive(&mut from).unwrap().1.len() + receive(&mut from).unwrap().1.len(), 70_000);
        assert!(receive(&mut from).is_err(), "nothing left over");
    }
}
