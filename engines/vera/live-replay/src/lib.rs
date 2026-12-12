//! Shared host/viewer transport. Each LF-terminated line is one replay record.
#![forbid(unsafe_code)]

#[path = "../../viewer/view.rs"]
pub mod view;
pub mod engine;

use std::{
    fs::{File, OpenOptions},
    io::{BufRead, BufReader, Write},
    path::Path,
    sync::{Arc, mpsc},
    thread,
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use vera20k_core::sim::replay::{
    LiveReplayEvent, RecordedServiceInput, ReplayEnding, ReplayHeader, ReplayLog, ReplayStartup,
    ReplayTick,
};

#[derive(Serialize)]
#[serde(tag = "record", rename_all = "snake_case")]
enum Record<H, S, I, F, E, M> {
    Startup {
        header: H,
        startup: S,
        initial_scenario_services: I,
    },
    Frame {
        frame: F,
    },
    Seal {
        ending: E,
    },
    Failure {
        message: M,
    },
}

type Incoming = Record<
    ReplayHeader,
    Box<ReplayStartup>,
    Vec<RecordedServiceInput>,
    ReplayTick,
    ReplayEnding,
    String,
>;
type Outgoing<'a> = Record<
    &'a ReplayHeader,
    &'a ReplayStartup,
    &'a [RecordedServiceInput],
    &'a ReplayTick,
    &'a ReplayEnding,
    &'a str,
>;

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Startup,
    Frame,
    Seal,
    Failure,
}

// ReplayStartup contains numeric map keys. Deserialize its payload directly
// with serde_json: serde's internally tagged enum buffers it as a generic
// map, which loses serde_json's numeric-key decoding.
#[derive(Deserialize)]
struct IncomingLine {
    record: Kind,
    header: Option<ReplayHeader>,
    startup: Option<Box<ReplayStartup>>,
    #[serde(default)]
    initial_scenario_services: Vec<RecordedServiceInput>,
    frame: Option<ReplayTick>,
    ending: Option<ReplayEnding>,
    message: Option<String>,
}

impl IncomingLine {
    fn read(line: &[u8]) -> Result<Incoming> {
        let line: Self = serde_json::from_slice(line)?;
        Ok(match line.record {
            Kind::Startup => Record::Startup {
                header: line.header.context("missing replay header")?,
                startup: line.startup.context("missing replay startup")?,
                initial_scenario_services: line.initial_scenario_services,
            },
            Kind::Frame => Record::Frame {
                frame: line.frame.context("missing replay frame")?,
            },
            Kind::Seal => Record::Seal {
                ending: line.ending.context("missing replay ending")?,
            },
            Kind::Failure => Record::Failure {
                message: line.message.context("missing replay failure message")?,
            },
        })
    }
}

pub struct Writer(std::io::BufWriter<File>);

impl Writer {
    pub fn open(path: &Path) -> Result<Self> {
        let mut options = OpenOptions::new();
        options.write(true);
        if !is_pipe(path) {
            options.create_new(true);
        }
        let file = options
            .open(path)
            .with_context(|| format!("open live output {}", path.display()))?;
        Ok(Self(std::io::BufWriter::new(file)))
    }

    fn send(&mut self, record: Outgoing<'_>) -> Result<()> {
        serde_json::to_writer(&mut self.0, &record)?;
        self.0.write_all(b"\n")?;
        self.0.flush()?;
        Ok(())
    }

    pub fn startup(&mut self, log: &ReplayLog) -> Result<()> {
        self.send(Record::Startup {
            header: &log.header,
            startup: log.startup_projection()?,
            initial_scenario_services: &log.initial_scenario_services,
        })
    }

    pub fn frame(&mut self, frame: &ReplayTick) -> Result<()> {
        self.send(Record::Frame { frame })
    }

    pub fn seal(&mut self, ending: &ReplayEnding) -> Result<()> {
        self.send(Record::Seal { ending })
    }

    pub fn failure(&mut self, message: &str) -> Result<()> {
        self.send(Record::Failure { message })
    }
}

fn is_pipe(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileTypeExt;
        path.metadata().is_ok_and(|m| m.file_type().is_fifo())
    }
    #[cfg(windows)]
    {
        path.as_os_str().to_string_lossy().starts_with(r"\\.\pipe\")
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = path;
        false
    }
}

struct Reader<R> {
    input: R,
    line: Vec<u8>,
}

impl<R: BufRead> Reader<R> {
    /// A temporary EOF leaves any partial record in place until its LF arrives.
    fn available(&mut self) -> Result<Option<Incoming>> {
        const MAX_RECORD_BYTES: usize = 32 * 1024 * 1024;
        loop {
            let bytes = self.input.fill_buf()?;
            if bytes.is_empty() {
                return Ok(None);
            }
            let newline = bytes.iter().position(|&b| b == b'\n');
            let consumed = newline.map_or(bytes.len(), |at| at + 1);
            ensure!(
                self.line.len() + consumed <= MAX_RECORD_BYTES,
                "live replay record is too large"
            );
            self.line.extend_from_slice(&bytes[..consumed]);
            self.input.consume(consumed);
            if newline.is_some() {
                let record = IncomingLine::read(&self.line).context("invalid live replay record");
                self.line.clear();
                return record.map(Some);
            }
        }
    }

    fn next(&mut self, growing_file: bool) -> Result<Incoming> {
        loop {
            if let Some(record) = self.available()? {
                return Ok(record);
            }
            ensure!(growing_file, "live replay pipe closed before seal");
            thread::sleep(Duration::from_millis(5));
        }
    }
}

pub fn follow(path: &Path) -> Result<(Arc<ReplayLog>, mpsc::Receiver<LiveReplayEvent>)> {
    let growing_file = !is_pipe(path);
    let file = File::open(path).with_context(|| format!("open live replay {}", path.display()))?;
    ensure!(
        !growing_file || file.metadata()?.is_file(),
        "live replay path is not a file or supported pipe"
    );
    let mut reader = Reader {
        input: BufReader::new(file),
        line: Vec::new(),
    };
    let replay = match reader.next(growing_file)? {
        Record::Startup {
            header,
            startup,
            initial_scenario_services,
        } => {
            let mut replay = ReplayLog::new(header);
            replay.startup = Some(startup);
            replay.initial_scenario_services = initial_scenario_services;
            replay.startup_projection()?;
            replay
        }
        Record::Failure { message } => bail!("host aborted before startup: {message}"),
        _ => bail!("expected live replay startup first"),
    };
    let (send, receive) = mpsc::sync_channel(128);
    thread::Builder::new()
        .name("arena-live-reader".into())
        .spawn(move || {
            loop {
                let (event, terminal) = match reader.next(growing_file) {
                    Ok(Record::Frame { frame }) => (LiveReplayEvent::Frame(frame), false),
                    Ok(Record::Seal { ending }) => (LiveReplayEvent::Seal(ending), true),
                    Ok(Record::Failure { message }) => (
                        LiveReplayEvent::Failure(format!("host aborted: {message}")),
                        true,
                    ),
                    Ok(Record::Startup { .. }) => (
                        LiveReplayEvent::Failure("duplicate live replay startup".into()),
                        true,
                    ),
                    Err(error) => (LiveReplayEvent::Failure(format!("{error:#}")), true),
                };
                if send.send(event).is_err() || terminal {
                    break;
                }
            }
        })?;
    Ok((Arc::new(replay), receive))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn partial_line_survives_multiple_temporary_eofs() {
        let mut reader = Reader {
            input: Cursor::new(br#"{"record":"failure","#.to_vec()),
            line: Vec::new(),
        };
        assert!(reader.available().unwrap().is_none());
        assert!(reader.available().unwrap().is_none());
        reader
            .input
            .get_mut()
            .extend_from_slice(b"\"message\":\"aborted\"}\n");
        assert!(matches!(
            reader.available().unwrap(),
            Some(Record::Failure { message }) if message == "aborted"
        ));
        assert!(reader.available().unwrap().is_none());
    }
}
