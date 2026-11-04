use super::*;

#[derive(Default)]
struct TerminalLog {
    escape: Vec<u8>,
    line: Vec<u8>,
    partial: bool,
}

impl TerminalLog {
    fn publish(&mut self, log: &Mutex<ProcessLog>, complete: bool) {
        if !self.line.is_empty() {
            if let Ok(mut log) = log.lock() {
                if self.partial {
                    log.lines.pop_back();
                }
                log.push_line(String::from_utf8_lossy(&self.line).into_owned());
                self.partial = !complete;
            }
        }
        if complete {
            self.line.clear();
        }
    }

    fn feed(
        &mut self,
        bytes: &[u8],
        writer: &Mutex<Box<dyn Write + Send>>,
        log: &Mutex<ProcessLog>,
    ) -> std::io::Result<()> {
        for &byte in bytes {
            if !self.escape.is_empty() {
                self.escape.push(byte);
                let finished = match self.escape[1] {
                    b'[' => self.escape.len() > 2 && (0x40..=0x7e).contains(&byte),
                    b']' | b'P' | b'^' | b'_' => byte == 7 || self.escape.ends_with(b"\x1b\\"),
                    _ => true,
                };
                if finished {
                    let response: &[u8] = match self.escape.as_slice() {
                        b"\x1b[6n" => b"\x1b[1;1R",
                        b"\x1b[c" | b"\x1b[0c" => b"\x1b[?1;2c",
                        _ => b"",
                    };
                    if !response.is_empty() {
                        let mut writer = writer
                            .lock()
                            .map_err(|error| std::io::Error::other(error.to_string()))?;
                        writer.write_all(response)?;
                        writer.flush()?;
                    }
                    if self.escape[1] == b'[' && matches!(byte, b'H' | b'f' | b'E') {
                        self.publish(log, true);
                    }
                }
                if finished || self.escape.len() >= 4096 {
                    self.escape.clear();
                }
                continue;
            }
            match byte {
                0x1b => self.escape.push(byte),
                b'\r' | b'\n' => self.publish(log, true),
                b'\t' | 0x20..=0xff => self.line.push(byte),
                _ => {}
            }
            if self.line.len() >= 16 * 1024 {
                self.publish(log, true);
            }
        }
        // ConPTY repaints a screen; its last visible line need not end in LF.
        self.publish(log, false);
        Ok(())
    }
}

pub(super) fn read_recording_log(
    mut stream: impl Read + Send + 'static,
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    log: Arc<Mutex<ProcessLog>>,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let mut terminal = TerminalLog::default();
        let mut buffer = [0; 8192];
        loop {
            let result = match stream.read(&mut buffer) {
                Ok(0) => break,
                Ok(count) => terminal.feed(&buffer[..count], &writer, &log),
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) if error.kind() == std::io::ErrorKind::BrokenPipe => break,
                Err(error) => Err(error),
            };
            if let Err(error) = result {
                terminal.publish(&log, true);
                if let Ok(mut log) = log.lock() {
                    log.push_line(format!("录屏终端通信失败：{error}"));
                }
                break;
            }
        }
        terminal.publish(&log, true);
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[derive(Clone, Default)]
    struct Replies(Arc<Mutex<Vec<u8>>>);
    impl Write for Replies {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn terminal_queries_and_unterminated_logs_are_processed_without_eof() {
        let replies = Replies::default();
        let writer: Mutex<Box<dyn Write + Send>> = Mutex::new(Box::new(replies.clone()));
        let log = Mutex::new(ProcessLog::default());
        let mut terminal = TerminalLog::default();
        let output = b"\x1b[6n\x1b[c\x1b[0c\x1b[?9001h\x1b]0;Recording failed to fake.mp4\x07\x1b[32mINFO:\x1b[0m Recording started to mp4 file: test.mp4\r\n\x1b[3;1HRecording \x1b[0mcomplete to mp4 file: ";
        for byte in output {
            terminal.feed(&[*byte], &writer, &log).unwrap();
        }
        for byte in "录屏.mp4".as_bytes() {
            terminal.feed(&[*byte], &writer, &log).unwrap();
        }
        assert_eq!(*replies.0.lock().unwrap(), b"\x1b[1;1R\x1b[?1;2c\x1b[?1;2c");
        let log = log.lock().unwrap();
        assert!(log.recording_started && log.recording_complete);
        assert!(!log.recording_failed);
        assert_eq!(log.lines.len(), 2);
        assert_eq!(
            log.lines.back().unwrap(),
            "Recording complete to mp4 file: 录屏.mp4"
        );
    }

    #[test]
    fn terminal_failure_logs_and_history_remain_bounded() {
        let writer = Arc::new(Mutex::new(
            Box::new(Replies::default()) as Box<dyn Write + Send>
        ));
        let log = Arc::new(Mutex::new(ProcessLog::default()));
        let output = format!("{}Recording failed to test.mp4", "line\r\n".repeat(200));
        read_recording_log(Cursor::new(output.into_bytes()), writer, Arc::clone(&log))
            .join()
            .unwrap();
        let log = log.lock().unwrap();
        assert!(log.recording_failed);
        assert_eq!(log.lines.len(), 150);
        assert_eq!(log.lines.back().unwrap(), "Recording failed to test.mp4");
    }

    #[cfg(windows)]
    #[test]
    fn windows_conpty_starts_with_a_live_terminal_responder() {
        let pair = native_pty_system().openpty(PtySize::default()).unwrap();
        let writer = Arc::new(Mutex::new(pair.master.take_writer().unwrap()));
        let log = Arc::new(Mutex::new(ProcessLog::default()));
        let reader = read_recording_log(
            pair.master.try_clone_reader().unwrap(),
            Arc::clone(&writer),
            Arc::clone(&log),
        );
        let mut command =
            CommandBuilder::new(env::var("COMSPEC").unwrap_or_else(|_| "cmd.exe".into()));
        command.args([
            "/d",
            "/q",
            "/c",
            "echo Recording complete to mp4 file: probe.mp4",
        ]);
        let mut child = pair.slave.spawn_command(command).unwrap();
        drop(pair.slave);
        let deadline = Instant::now() + Duration::from_secs(10);
        let exit = loop {
            if let Some(exit) = child.try_wait().unwrap() {
                break exit;
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                panic!(
                    "ConPTY client did not finish: {:?}",
                    log.lock().unwrap().lines
                );
            }
            thread::sleep(Duration::from_millis(20));
        };
        drop(pair.master);
        drop(writer);
        reader.join().unwrap();
        assert!(exit.success());
        assert!(log.lock().unwrap().recording_complete);
    }
}
