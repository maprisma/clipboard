//! Where the `--window` window is on Hyprland, asked over Hyprland's request socket (what
//! `hyprctl` does, without starting a process); `hyprctl` stays the fallback.
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use maprisma_kit::window_size::{self, Position};

/// Same bounds as `hyprctl` in maprisma-kit's window_size.
const TIMEOUT: Duration = Duration::from_secs(2);
const MAX_BYTES: usize = 2 * 1024 * 1024;

/// `$XDG_RUNTIME_DIR/hypr/$HYPRLAND_INSTANCE_SIGNATURE/.socket.sock` when it exists.
fn socket_path() -> Option<PathBuf> {
    let runtime = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
    let signature = std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok()?;
    if !runtime.is_absolute() || !maprisma_kit::desktop::hyprland_socket_in(&runtime, &signature) {
        return None;
    }
    Some(runtime.join("hypr").join(signature).join(".socket.sock"))
}

/// Sends `command` (e.g. `j/clients`) to the request socket at `path` and reads the answer to
/// EOF; `None` on any error, after [`TIMEOUT`], or when the answer is larger than [`MAX_BYTES`].
pub fn request(path: &Path, command: &str) -> Option<Vec<u8>> {
    let mut stream = UnixStream::connect(path).ok()?;
    stream.set_read_timeout(Some(TIMEOUT)).ok()?;
    stream.set_write_timeout(Some(TIMEOUT)).ok()?;
    stream.write_all(command.as_bytes()).ok()?;
    let mut buf = Vec::new();
    stream.take(MAX_BYTES as u64 + 1).read_to_end(&mut buf).ok()?;
    (buf.len() <= MAX_BYTES).then_some(buf)
}

/// This pid's window place from a `j/clients` answer. A usable answer (a JSON array) is final,
/// also when the window is tiled or not listed (`None`); anything else asks `fallback`.
pub fn position_from(
    reply: Option<Vec<u8>>,
    pid: u32,
    fallback: impl FnOnce() -> Option<Position>,
) -> Option<Position> {
    match reply {
        Some(clients)
            if serde_json::from_slice::<serde_json::Value>(&clients)
                .is_ok_and(|v| v.is_array()) =>
        {
            window_size::hypr_position(&clients, pid)
        }
        _ => fallback(),
    }
}

fn offshot() -> bool {
    std::env::var_os("MAPRISMA_OFFSHOT").is_some_and(|v| !v.is_empty())
}

/// Where the user left this process's window (Hyprland only, as
/// [`window_size::current_position`], which is the fallback when the socket can't answer).
pub fn current_position() -> Option<Position> {
    if cfg!(test) || offshot() || maprisma_kit::desktop::desktop() != maprisma_kit::desktop::Desktop::Hyprland {
        return None;
    }
    let reply = socket_path().and_then(|path| request(&path, "j/clients"));
    position_from(reply, std::process::id(), window_size::current_position)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;

    fn clients(pid: u32) -> Vec<u8> {
        format!(
            r#"[{{"pid":{pid},"floating":true,"fullscreen":0,"at":[120,80],"size":[600,400]}},
               {{"pid":1,"floating":true,"fullscreen":0,"at":[5,5],"size":[10,10]}}]"#
        )
        .into_bytes()
    }

    #[test]
    fn socket_answer_is_read_to_eof() {
        let dir = std::env::temp_dir().join(format!("clip-hypr-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(".socket.sock");
        let listener = UnixListener::bind(&path).unwrap();
        let answer = clients(4242);
        let expected = answer.clone();
        let server = std::thread::spawn(move || {
            let (mut conn, _) = listener.accept().unwrap();
            let mut command = [0u8; 64];
            let n = conn.read(&mut command).unwrap();
            // Answer in pieces, then close: the reader must not stop at the first chunk.
            for chunk in answer.chunks(17) {
                conn.write_all(chunk).unwrap();
            }
            String::from_utf8_lossy(&command[..n]).into_owned()
        });
        let reply = request(&path, "j/clients");
        assert_eq!(server.join().unwrap(), "j/clients");
        assert_eq!(reply.as_deref(), Some(expected.as_slice()));
        let expected_place = window_size::hypr_position(&expected, 4242);
        assert!(expected_place.is_some());
        assert_eq!(position_from(reply, 4242, || panic!("socket answered")), expected_place);
        std::fs::remove_dir_all(dir).unwrap();
        // No socket: nothing read.
        assert_eq!(request(&std::env::temp_dir().join("clip-hypr-missing.sock"), "j/clients"), None);
    }

    #[test]
    fn unusable_answer_falls_back_to_hyprctl() {
        let from_hyprctl = window_size::hypr_position(&clients(7), 7);
        assert!(from_hyprctl.is_some());
        assert_eq!(position_from(None, 7, || from_hyprctl), from_hyprctl);
        assert_eq!(position_from(Some(b"unknown request".to_vec()), 7, || from_hyprctl), from_hyprctl);
        // A usable answer without this window is final (tiled or not listed): no fallback.
        assert_eq!(position_from(Some(clients(7)), 99, || panic!("no fallback")), None);
    }
}
