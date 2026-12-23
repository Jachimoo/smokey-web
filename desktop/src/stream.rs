//! WebKitGTK plays videos only from HTTP addresses (tauri-apps/tauri#3725), so on Linux the opened files are also
//! served there, only to this computer and only under an address with a secret part.

use std::{
    fs::File,
    io::{copy, Read, Result, Seek, SeekFrom, Write},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    sync::Arc,
    time::Duration,
};

use crate::files::{kind, parse_range};

/// Returns the address, to which "/number" has to be added.
pub fn start(find: impl Fn(usize) -> Option<PathBuf> + Send + Sync + 'static) -> Result<String> {
    let mut random = [0; 16];
    File::open("/dev/urandom")?.read_exact(&mut random)?;
    let secret: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = format!("http://{}/{secret}", listener.local_addr()?);
    let find = Arc::new(find);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (find, secret) = (find.clone(), secret.clone());
            std::thread::spawn(move || answer(stream, &secret, &*find));
        }
    });
    Ok(address)
}

fn answer(mut stream: TcpStream, secret: &str, find: &dyn Fn(usize) -> Option<PathBuf>) -> Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut head = Vec::new();
    let mut buffer = [0; 1024];
    while !head.windows(4).any(|end| end == b"\r\n\r\n") {
        let count = stream.read(&mut buffer)?;
        if count == 0 || head.len() > 16_384 {
            return Ok(());
        }
        head.extend_from_slice(&buffer[..count]);
    }
    let head = String::from_utf8_lossy(&head);
    let mut lines = head.lines();
    let mut request = lines.next().unwrap_or_default().split(' ');
    let (method, address) = (request.next().unwrap_or_default(), request.next().unwrap_or_default());
    let id = address.strip_prefix('/').and_then(|rest| rest.strip_prefix(secret)?.strip_prefix('/')?.parse().ok());
    let Some(path) = id.and_then(find).filter(|_| matches!(method, "GET" | "HEAD")) else {
        return stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    };
    let range = lines.find_map(|line| line.split_once(':').filter(|(key, _)| key.eq_ignore_ascii_case("range")));
    let mut file = File::open(&path)?;
    let size = file.metadata()?.len();
    let (status, start, end) = match range.map(|(_, range)| parse_range(range.trim(), size)) {
        None => ("200 OK", 0, size),
        Some(Some((start, end))) => ("206 Partial Content", start, end),
        Some(None) => {
            let text = format!(
                "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{size}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            return stream.write_all(text.as_bytes());
        }
    };
    let place = if range.is_some() { format!("Content-Range: bytes {start}-{}/{size}\r\n", end - 1) } else { String::new() };
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {}\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\n{place}Connection: close\r\n\r\n",
        kind(&path),
        end - start,
    )?;
    if method == "GET" {
        file.seek(SeekFrom::Start(start))?;
        copy(&mut file.take(end - start), &mut stream)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(address: &str, path: &str, range: &str) -> String {
        let (host, secret) = address.strip_prefix("http://").unwrap().split_once('/').unwrap();
        let mut stream = TcpStream::connect(host).unwrap();
        let path = path.replace("SECRET", secret);
        write!(stream, "GET {path} HTTP/1.1\r\nHost: {host}\r\n{range}\r\n").unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        answer
    }

    #[test]
    fn serves_only_opened_files_and_only_with_the_secret() {
        let path = std::env::temp_dir().join(format!("smokey-stream-{}.mp4", std::process::id()));
        std::fs::write(&path, "0123456789").unwrap();
        let file = path.clone();
        let address = start(move |id| (id == 0).then(|| file.clone())).unwrap();
        let whole = ask(&address, "/SECRET/0", "");
        assert!(whole.starts_with("HTTP/1.1 200") && whole.ends_with("\r\n\r\n0123456789"), "{whole}");
        let part = ask(&address, "/SECRET/0", "Range: bytes=2-4\r\n");
        assert!(part.contains(" 206 ") && part.contains("bytes 2-4/10") && part.ends_with("\r\n\r\n234"), "{part}");
        let rest = ask(&address, "/SECRET/0", "range: bytes=7-\r\n");
        assert!(rest.contains("bytes 7-9/10") && rest.ends_with("\r\n\r\n789"), "{rest}");
        assert!(ask(&address, "/SECRET/0", "Range: bytes=10-\r\n").contains(" 416 "));
        for path in ["/SECRET/1", "/0", "/0000/0", "/SECRET/../0", "/SECRET"] {
            assert!(ask(&address, path, "").contains(" 404 "), "{path}");
        }
        std::fs::remove_file(path).unwrap();
    }
}
