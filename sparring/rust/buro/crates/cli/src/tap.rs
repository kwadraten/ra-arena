//! `--tap PREFIX` observation tees. Every byte the protocol reads from stdin
//! is appended to `PREFIX.in`; every byte it writes to stdout is appended to
//! `PREFIX.out`. Neither adapter changes the byte stream.
use std::{
    fs::File,
    io::{self, BufWriter, Read, Write},
    path::PathBuf,
};

const BUFFER: usize = 64 << 10;

/// Records reads. Sits under the `BufReader` handed to `buro_protocol::run_mode`.
/// The sink is unbuffered: the host kills the seat at game end, so buffered
/// tail bytes would never reach the file. Writes arrive in BufReader-sized
/// fills, one syscall each.
pub struct Tap<R> {
    inner: R,
    sink: File,
}

/// Mirrors writes. Flushing the protocol output also flushes the recording.
pub struct Tee<W> {
    inner: W,
    sink: BufWriter<File>,
}

fn create_new(path: PathBuf) -> io::Result<BufWriter<File>> {
    if path.as_os_str().is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "empty tap file",
        ));
    }
    File::create_new(path).map(|f| BufWriter::with_capacity(BUFFER, f))
}

impl<R> Tap<R> {
    pub fn new(inner: R, path: PathBuf) -> io::Result<Self> {
        if path.as_os_str().is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "empty tap file",
            ));
        }
        Ok(Self {
            inner,
            sink: File::create_new(path)?,
        })
    }
}

impl<W> Tee<W> {
    pub fn new(inner: W, path: PathBuf) -> io::Result<Self> {
        Ok(Self {
            inner,
            sink: create_new(path)?,
        })
    }
}

impl<R: Read> Read for Tap<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        if n > 0 {
            self.sink.write_all(&buf[..n])?;
        }
        Ok(n)
    }
}

impl<W: Write> Write for Tee<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.sink.write_all(&buf[..n])?;
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()?;
        self.sink.flush()
    }
}

/// Opens `PREFIX.in` and `PREFIX.out`, removing the newly created `.in`
/// file if creating `.out` fails so no orphan empty `.in` remains.
pub fn open<R, W>(
    prefix: &std::path::Path,
    inner_in: R,
    inner_out: W,
) -> io::Result<(Tap<R>, Tee<W>)> {
    let (in_path, out_path) = paths(prefix);
    let tap = Tap::new(inner_in, in_path.clone())?;
    match Tee::new(inner_out, out_path) {
        Ok(tee) => Ok((tap, tee)),
        Err(err) => {
            drop(tap);
            let _ = std::fs::remove_file(&in_path);
            Err(err)
        }
    }
}

/// `PREFIX.in` / `PREFIX.out` for a `--tap` prefix.
pub fn paths(prefix: &std::path::Path) -> (PathBuf, PathBuf) {
    let mut input = prefix.as_os_str().to_owned();
    input.push(".in");
    let mut output = prefix.as_os_str().to_owned();
    output.push(".out");
    (input.into(), output.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::BufReader;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn run(
        input: &[u8],
        decide: impl FnMut(&serde_json::Value) -> io::Result<Vec<String>>,
    ) -> (Vec<u8>, io::Result<()>) {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let prefix = std::env::temp_dir().join(format!(
            "buro-tap-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let (in_path, out_path) = paths(&prefix);
        let tap = Tap::new(input, in_path.clone()).unwrap();
        let tee = Tee::new(Vec::new(), out_path.clone()).unwrap();
        let result = buro_protocol::run_mode(BufReader::new(tap), tee, Default::default(), decide);
        // Buffered writers flush on drop; compare after the run completes.
        let recorded_in = std::fs::read(&in_path).unwrap();
        let recorded_out = std::fs::read(&out_path).unwrap();
        std::fs::remove_file(in_path).unwrap();
        std::fs::remove_file(out_path).unwrap();
        assert_eq!(recorded_in, input);
        (recorded_out, result)
    }

    #[test]
    fn records_every_stdin_and_stdout_byte() {
        let input = b"BOOT\n{\"tick\":1}\n{\"tick\":2}\n";
        let (out, result) = run(input, |v| Ok(vec![format!("a{}", v["tick"])]));
        assert!(result.is_ok());
        let text = String::from_utf8(out).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 3);
        assert!(lines[0].contains("\"ready\""));
        assert_eq!(lines[1], r#"{"type":"act","tick":1,"actionIds":["a1"]}"#);
        assert_eq!(lines[2], r#"{"type":"act","tick":2,"actionIds":["a2"]}"#);
    }

    #[test]
    fn error_path_keeps_everything_written_so_far() {
        let input = b"BOOT\n{\"tick\":1}\n{\"tick\":2}\n";
        let (out, result) = run(input, |v| {
            if v["tick"] == 2 {
                return Err(io::Error::other("decide failed"));
            }
            Ok(vec!["ok".into()])
        });
        assert!(result.is_err());
        let text = String::from_utf8(out).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[1], r#"{"type":"act","tick":1,"actionIds":["ok"]}"#);
    }

    #[test]
    fn create_new_refuses_existing_files() {
        let path = std::env::temp_dir().join(format!("buro-tap-dupe-{}", std::process::id()));
        std::fs::write(&path, b"x").unwrap();
        assert!(Tee::new(Vec::<u8>::new(), path.clone()).is_err());
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn open_cleans_up_in_when_out_fails() {
        let prefix = std::env::temp_dir().join(format!("buro-tap-orphan-{}", std::process::id()));
        let (in_path, out_path) = paths(&prefix);
        let _ = std::fs::remove_file(&in_path);
        std::fs::write(&out_path, b"existing").unwrap();
        let res = open(&prefix, &b""[..], Vec::<u8>::new());
        assert!(res.is_err());
        assert!(!in_path.exists());
        assert_eq!(std::fs::read(&out_path).unwrap(), b"existing");
        std::fs::remove_file(&out_path).unwrap();
    }
}
