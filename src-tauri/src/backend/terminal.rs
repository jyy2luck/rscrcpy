use super::*;
use portable_pty::{native_pty_system, CommandBuilder, PtySize};
use tauri::ipc::Channel;
#[cfg(windows)]
use {
    std::os::windows::io::{AsRawHandle, BorrowedHandle, OwnedHandle},
    windows::Win32::{
        Foundation::{HANDLE, WAIT_OBJECT_0},
        System::Threading::{TerminateProcess, WaitForSingleObject},
    },
};

pub(super) struct TerminalSession {
    master: Box<dyn portable_pty::MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    #[cfg(not(windows))]
    killer: Box<dyn portable_pty::ChildKiller + Send + Sync>,
    #[cfg(windows)]
    process: OwnedHandle,
    #[cfg(unix)]
    pid: Option<u32>,
}

impl TerminalSession {
    pub(super) fn stop(&mut self) -> Result<()> {
        #[cfg(unix)]
        {
            // A terminal's foreground job may have a different group from its shell.
            for group in [
                self.master.process_group_leader().map(|p| p as u32),
                self.pid,
            ]
            .into_iter()
            .flatten()
            {
                let _ = Command::new("/bin/kill")
                    .args(["-KILL", "--", &format!("-{group}")])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            }
        }
        #[cfg(not(windows))]
        {
            self.killer
                .kill()
                .or_else(|e| {
                    if e.raw_os_error() == Some(3) {
                        Ok(())
                    } else {
                        Err(e)
                    }
                })
                .map_err(|e| e.to_string())
        }
        #[cfg(windows)]
        {
            // portable-pty 0.9.0 incorrectly reports TerminateProcess success as an error.
            let process = HANDLE(self.process.as_raw_handle());
            unsafe {
                TerminateProcess(process, 1)
                    .or_else(|error| {
                        if WaitForSingleObject(process, 0) == WAIT_OBJECT_0 {
                            Ok(())
                        } else {
                            Err(error)
                        }
                    })
                    .map_err(|e| e.to_string())
            }
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum TerminalEvent {
    Data { bytes: Vec<u8> },
    Exit { code: u32 },
}

impl Backend {
    pub fn open_terminal(
        self: &Arc<Self>,
        serial: Option<String>,
        columns: u16,
        rows: u16,
        output: Channel<TerminalEvent>,
    ) -> Result<String> {
        let size = terminal_size(columns, rows)?;
        let mut sessions = self.terminals.lock().map_err(|e| e.to_string())?;
        if sessions.len() >= 12 {
            return Err("最多同时打开 12 个终端。".into());
        }
        let pair = native_pty_system()
            .openpty(size)
            .map_err(|e| format!("无法创建终端：{e}"))?;
        let mut command = if let Some(serial) = serial {
            validate_serial(&serial)?;
            let settings = self.settings()?;
            let adb = self
                .find_tool("adb", &settings.adb_path)
                .ok_or("未找到 adb")?;
            let mut command = CommandBuilder::new(adb);
            command.args(["-s", &serial, "shell", "-tt"]);
            for (key, value) in settings.environment {
                command.env(key, value);
            }
            command
        } else {
            #[cfg(windows)]
            let shell = env::var("COMSPEC").unwrap_or_else(|_| "cmd.exe".into());
            #[cfg(not(windows))]
            let shell = env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into());
            CommandBuilder::new(shell)
        };
        command.env("TERM", "xterm-256color");
        command.env("COLORTERM", "truecolor");
        let mut child = pair
            .slave
            .spawn_command(command)
            .map_err(|e| format!("无法启动终端：{e}"))?;
        drop(pair.slave);
        let mut reader = pair.master.try_clone_reader().map_err(|e| e.to_string())?;
        let writer = pair.master.take_writer().map_err(|e| e.to_string())?;
        let id = format!("terminal-{}", self.next_id.fetch_add(1, Ordering::Relaxed));
        sessions.insert(
            id.clone(),
            TerminalSession {
                master: pair.master,
                writer,
                #[cfg(not(windows))]
                killer: child.clone_killer(),
                #[cfg(windows)]
                process: unsafe {
                    BorrowedHandle::borrow_raw(child.as_raw_handle().ok_or("无法读取终端进程句柄")?)
                }
                .try_clone_to_owned()
                .map_err(|e| e.to_string())?,
                #[cfg(unix)]
                pid: child.process_id(),
            },
        );
        drop(sessions);
        let backend = Arc::clone(self);
        let session_id = id.clone();
        thread::spawn(move || {
            let mut buffer = [0; 8192];
            loop {
                match reader.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(n) => {
                        if output
                            .send(TerminalEvent::Data {
                                bytes: buffer[..n].to_vec(),
                            })
                            .is_err()
                        {
                            let _ = backend.close_terminal(&session_id);
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
            let code = child.wait().map(|exit| exit.exit_code()).unwrap_or(1);
            let _ = output.send(TerminalEvent::Exit { code });
            if let Ok(mut sessions) = backend.terminals.lock() {
                sessions.remove(&session_id);
            }
        });
        Ok(id)
    }

    pub fn write_terminal(&self, id: &str, data: &str) -> Result<()> {
        if data.len() > 64 * 1024 {
            return Err("一次终端输入不能超过 64 KiB。".into());
        }
        let mut sessions = self.terminals.lock().map_err(|e| e.to_string())?;
        let session = sessions.get_mut(id).ok_or("终端已关闭")?;
        session
            .writer
            .write_all(data.as_bytes())
            .and_then(|()| session.writer.flush())
            .map_err(|e| e.to_string())
    }

    pub fn resize_terminal(&self, id: &str, columns: u16, rows: u16) -> Result<()> {
        let size = terminal_size(columns, rows)?;
        self.terminals
            .lock()
            .map_err(|e| e.to_string())?
            .get(id)
            .ok_or("终端已关闭")?
            .master
            .resize(size)
            .map_err(|e| e.to_string())
    }

    pub fn close_terminal(&self, id: &str) -> Result<()> {
        if let Some(mut session) = self.terminals.lock().map_err(|e| e.to_string())?.remove(id) {
            session.stop()?;
        }
        Ok(())
    }
}

fn terminal_size(columns: u16, rows: u16) -> Result<PtySize> {
    if !(2..=500).contains(&columns) || !(2..=300).contains(&rows) {
        return Err("终端尺寸超出范围。".into());
    }
    Ok(PtySize {
        rows,
        cols: columns,
        pixel_width: 0,
        pixel_height: 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn terminal_dimensions_are_bounded() {
        assert!(terminal_size(80, 24).is_ok());
        assert!(terminal_size(0, 24).is_err());
        assert!(terminal_size(80, 301).is_err());
    }
}
