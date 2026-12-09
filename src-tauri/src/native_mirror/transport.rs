use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

const SERVER_VERSION: &str = "4.1";
const SOCKET_POLL: Duration = Duration::from_millis(200);
const STARTUP_TIMEOUT: Duration = Duration::from_secs(10);

pub struct Connection {
    pub name: String,
    pub video: TcpStream,
    pub control: TcpStream,
    _server: ServerSession,
}

impl Connection {
    pub fn start(
        adb: &Path,
        server: &Path,
        serial: &str,
        [max_size, max_fps, bitrate_mbps]: [u32; 3],
        stop: &AtomicBool,
    ) -> io::Result<Self> {
        check_stop(stop)?;
        let bitrate = bitrate_mbps
            .checked_mul(1_000_000)
            .filter(|&bitrate| bitrate <= i32::MAX as u32)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "视频码率超出范围"))?;
        let mut session = ServerSession::new(adb, serial);
        run_adb(
            session.command().arg("push").arg(server).arg(&session.jar),
            Duration::from_secs(30),
            stop,
        )?;

        session.forward_pending = true;
        let port = run_adb(
            session
                .command()
                .args(["forward", "tcp:0", &session.destination]),
            STARTUP_TIMEOUT,
            stop,
        )?
        .trim()
        .parse::<u16>()
        .ok()
        .filter(|&port| port != 0)
        .ok_or_else(|| invalid_data("ADB 未返回有效的转发端口"))?;
        session.port = Some(port);

        let mut command = session.command();
        command.args([
            "shell",
            "-T",
            &format!("CLASSPATH={}", session.jar),
            "exec",
            "app_process",
            "/",
            "com.genymobile.scrcpy.Server",
            SERVER_VERSION,
            &format!("scid={}", session.scid),
            "tunnel_forward=true",
            "audio=false",
            "clipboard_autosync=false",
        ]);
        for (option, value) in [
            ("max_size", max_size),
            ("max_fps", max_fps),
            ("video_bit_rate", bitrate),
        ] {
            if value != 0 {
                command.arg(format!("{option}={value}"));
            }
        }
        command.arg("1>&2");
        check_stop(stop)?;
        session.child = Some(command.spawn()?);

        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let deadline = Instant::now() + STARTUP_TIMEOUT;
        let mut video = loop {
            check_stop(stop)?;
            if let Some(status) = session.child.as_mut().unwrap().try_wait()? {
                return Err(io::Error::other(format!(
                    "Android 投屏服务启动失败（{status}）"
                )));
            }
            if Instant::now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "等待 Android 投屏服务连接超时",
                ));
            }
            if let Ok(mut socket) = TcpStream::connect_timeout(&address, SOCKET_POLL) {
                socket.set_read_timeout(Some(SOCKET_POLL))?;
                // ADB may accept TCP before the device socket is ready.
                let mut dummy = [0; 1];
                if let Ok(()) = socket.read_exact(&mut dummy) {
                    if dummy != [0] {
                        return Err(invalid_data("Android 投屏服务握手字节无效"));
                    }
                    break socket;
                }
            }
            thread::sleep(Duration::from_millis(50));
        };
        check_stop(stop)?;
        let control = TcpStream::connect_timeout(&address, SOCKET_POLL)?;
        control.set_nodelay(true)?;
        control.set_write_timeout(Some(SOCKET_POLL))?;
        // Open streams stay connected after the forward is removed.
        session.remove_forward(stop)?;
        let name = read_metadata(&mut video, stop, Instant::now() + STARTUP_TIMEOUT)?;
        Ok(Self {
            name,
            video,
            control,
            _server: session,
        })
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        let _ = self.video.shutdown(Shutdown::Both);
        let _ = self.control.shutdown(Shutdown::Both);
    }
}

struct ServerSession {
    adb: PathBuf,
    serial: String,
    scid: String,
    destination: String,
    jar: String,
    forward_pending: bool,
    port: Option<u16>,
    child: Option<Child>,
}

impl ServerSession {
    fn new(adb: &Path, serial: &str) -> Self {
        let mut hash = DefaultHasher::new();
        (serial, std::process::id(), SystemTime::now()).hash(&mut hash);
        let scid = format!("{:08x}", hash.finish() & 0x7fff_ffff);
        Self {
            adb: adb.into(),
            serial: serial.into(),
            destination: format!("localabstract:scrcpy_{scid}"),
            jar: format!("/data/local/tmp/rscrcpy-server-{scid}.jar"),
            scid,
            forward_pending: false,
            port: None,
            child: None,
        }
    }

    fn command(&self) -> Command {
        let mut command = Command::new(&self.adb);
        command.args(["-s", &self.serial]).stdin(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }
        command
    }

    fn remove_forward(&mut self, stop: &AtomicBool) -> io::Result<()> {
        if !self.forward_pending {
            return Ok(());
        }
        let timeout = Duration::from_secs(1);
        let endpoint = match self.port {
            Some(port) => Some(format!("tcp:{port}")),
            None => {
                // ADB can assign the port just before a cancelled command loses its stdout.
                let forwards = run_adb(self.command().args(["forward", "--list"]), timeout, stop)?;
                forwards.lines().find_map(|line| {
                    let mut fields = line.split_whitespace();
                    let (serial, endpoint, destination) =
                        (fields.next()?, fields.next()?, fields.next()?);
                    (serial == self.serial && destination == self.destination)
                        .then(|| endpoint.to_owned())
                })
            }
        };
        if let Some(endpoint) = endpoint {
            run_adb(
                self.command().args(["forward", "--remove", &endpoint]),
                timeout,
                stop,
            )?;
        }
        self.forward_pending = false;
        Ok(())
    }
}

impl Drop for ServerSession {
    fn drop(&mut self) {
        let stop = AtomicBool::new(false);
        if let Err(error) = self.remove_forward(&stop) {
            eprintln!("移除投屏 ADB 转发失败：{error}");
        }
        if let Some(child) = self.child.as_mut() {
            let deadline = Instant::now() + Duration::from_millis(250);
            while matches!(child.try_wait(), Ok(None)) && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(20));
            }
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = run_adb(
            self.command().args(["shell", "rm", "-f", &self.jar]),
            Duration::from_secs(1),
            &stop,
        );
    }
}

fn run_adb(command: &mut Command, timeout: Duration, stop: &AtomicBool) -> io::Result<String> {
    check_stop(stop)?;
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    fn read_output(stream: impl Read + Send + 'static) -> thread::JoinHandle<io::Result<String>> {
        thread::spawn(move || {
            let mut output = Vec::new();
            stream.take(64 * 1024 + 1).read_to_end(&mut output)?;
            if output.len() > 64 * 1024 {
                return Err(invalid_data("ADB 输出超过 64 KiB"));
            }
            Ok(String::from_utf8_lossy(&output).into_owned())
        })
    }
    let stdout = read_output(child.stdout.take().unwrap());
    let stderr = read_output(child.stderr.take().unwrap());
    let deadline = Instant::now() + timeout;
    let status = loop {
        let status = check_stop(stop).and_then(|()| child.try_wait());
        match status {
            Ok(Some(status)) => break Ok(status),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(20)),
            Ok(None) => break Err(io::Error::new(io::ErrorKind::TimedOut, "ADB 操作超时")),
            Err(error) => break Err(error),
        }
    };
    if status.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    let status = status?;
    let output = stdout
        .join()
        .map_err(|_| io::Error::other("无法读取 ADB 输出"))??;
    let error = stderr
        .join()
        .map_err(|_| io::Error::other("无法读取 ADB 错误输出"))??;
    if !status.success() {
        return Err(io::Error::other(format!(
            "ADB 命令失败（{status}）：{}",
            if error.trim().is_empty() {
                output.trim()
            } else {
                error.trim()
            }
        )));
    }
    Ok(output)
}

fn check_stop(stop: &AtomicBool) -> io::Result<()> {
    if stop.load(Ordering::Relaxed) {
        return Err(io::Error::new(io::ErrorKind::Interrupted, "投屏已停止"));
    }
    Ok(())
}

fn invalid_data(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn read_exact(
    reader: &mut impl Read,
    mut bytes: &mut [u8],
    stop: &AtomicBool,
    deadline: Option<Instant>,
) -> io::Result<()> {
    while !bytes.is_empty() {
        check_stop(stop)?;
        if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "读取 Android 投屏服务信息超时",
            ));
        }
        match reader.read(bytes) {
            Ok(0) => {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "Android 投屏服务已断开",
                ));
            }
            Ok(size) => bytes = &mut bytes[size..],
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::Interrupted
                        | io::ErrorKind::WouldBlock
                        | io::ErrorKind::TimedOut
                ) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

fn read_metadata(
    reader: &mut impl Read,
    stop: &AtomicBool,
    deadline: Instant,
) -> io::Result<String> {
    let mut bytes = [0; 68];
    read_exact(reader, &mut bytes, stop, Some(deadline))?;
    if &bytes[64..] != b"h264" {
        return Err(invalid_data("Android 投屏服务未返回 H.264 视频流"));
    }
    let name = bytes[..64].split(|&byte| byte == 0).next().unwrap();
    Ok(String::from_utf8_lossy(name).into_owned())
}

#[derive(Debug, PartialEq, Eq)]
pub enum VideoPacket {
    Session {
        width: u16,
        height: u16,
    },
    Frame {
        data: Vec<u8>,
        pts: Option<i64>,
        keyframe: bool,
    },
}

pub fn read_video(reader: &mut impl Read, stop: &AtomicBool) -> io::Result<VideoPacket> {
    const SESSION_FLAG: u64 = 1 << 63;
    const CONFIG_FLAG: u64 = 1 << 62;
    const KEYFRAME_FLAG: u64 = 1 << 61;
    const MAX_PACKET: u32 = 32 * 1024 * 1024;

    let mut header = [0; 12];
    read_exact(reader, &mut header, stop, None)?;
    let flags = u64::from_be_bytes(header[..8].try_into().unwrap());
    let tail = u32::from_be_bytes(header[8..].try_into().unwrap());
    if flags & SESSION_FLAG != 0 {
        let dimension = |value: u32| {
            u16::try_from(value)
                .ok()
                .filter(|&value| value != 0)
                .ok_or_else(|| invalid_data("Android 投屏视频尺寸无效"))
        };
        return Ok(VideoPacket::Session {
            width: dimension(flags as u32)?,
            height: dimension(tail)?,
        });
    }
    if !(1..=MAX_PACKET).contains(&tail) {
        return Err(invalid_data("Android 投屏视频包长度无效"));
    }
    let mut data = vec![0; tail as usize];
    read_exact(reader, &mut data, stop, None)?;
    Ok(VideoPacket::Frame {
        data,
        pts: (flags & CONFIG_FLAG == 0).then_some((flags & (KEYFRAME_FLAG - 1)) as i64),
        keyframe: flags & KEYFRAME_FLAG != 0,
    })
}

#[repr(u8)]
#[derive(Clone, Copy)]
pub enum TouchAction {
    Down = 0,
    Up = 1,
}

pub fn send_touch(
    control: &mut impl Write,
    action: TouchAction,
    x: u16,
    y: u16,
    width: u16,
    height: u16,
) -> io::Result<()> {
    if x >= width || y >= height {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "触摸坐标超出视频范围",
        ));
    }
    let mut message = [0; 32];
    message[0] = 2;
    message[1] = action as u8;
    // The generic finger pointer avoids injecting mouse-button state into Android.
    message[2..10].copy_from_slice(&(-2_i64).to_be_bytes());
    message[10..14].copy_from_slice(&u32::from(x).to_be_bytes());
    message[14..18].copy_from_slice(&u32::from(y).to_be_bytes());
    message[18..20].copy_from_slice(&width.to_be_bytes());
    message[20..22].copy_from_slice(&height.to_be_bytes());
    if !matches!(action, TouchAction::Up) {
        message[22..24].fill(0xff);
    }
    control.write_all(&message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_v41_metadata_and_packet_flags() {
        let stop = AtomicBool::new(false);
        let mut stream = vec![0; 64];
        stream[..5].copy_from_slice(b"Pixel");
        stream.extend(b"h264");
        stream.extend(0x8000_0000u32.to_be_bytes());
        stream.extend(720u32.to_be_bytes());
        stream.extend(1280u32.to_be_bytes());
        stream.extend(0x4000_0000_0000_0000u64.to_be_bytes());
        stream.extend(1u32.to_be_bytes());
        stream.push(7);
        stream.extend(0x2000_0000_0000_0042u64.to_be_bytes());
        stream.extend(2u32.to_be_bytes());
        stream.extend([8, 9]);
        let mut stream = stream.as_slice();
        assert_eq!(
            read_metadata(&mut stream, &stop, Instant::now() + SOCKET_POLL).unwrap(),
            "Pixel",
        );
        assert_eq!(
            read_video(&mut stream, &stop).unwrap(),
            VideoPacket::Session {
                width: 720,
                height: 1280,
            }
        );
        assert_eq!(
            read_video(&mut stream, &stop).unwrap(),
            VideoPacket::Frame {
                data: vec![7],
                pts: None,
                keyframe: false,
            }
        );
        assert_eq!(
            read_video(&mut stream, &stop).unwrap(),
            VideoPacket::Frame {
                data: vec![8, 9],
                pts: Some(0x42),
                keyframe: true,
            }
        );
    }

    #[test]
    fn rejects_invalid_lengths_and_handles_stop() {
        let mut header = [0; 12];
        header[8..].fill(0xff);
        let stop = AtomicBool::new(false);
        assert_eq!(
            read_video(&mut header.as_slice(), &stop)
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidData,
        );
        stop.store(true, Ordering::Relaxed);
        assert_eq!(
            read_video(&mut header.as_slice(), &stop)
                .unwrap_err()
                .kind(),
            io::ErrorKind::Interrupted,
        );
    }

    #[test]
    fn encodes_generic_finger_click() {
        let mut control = Vec::new();
        for action in [TouchAction::Down, TouchAction::Up] {
            send_touch(&mut control, action, 123, 456, 720, 1280).unwrap();
        }
        assert_eq!(
            &control[..32],
            &[
                2, 0, 255, 255, 255, 255, 255, 255, 255, 254, 0, 0, 0, 123, 0, 0, 1, 200, 2, 208,
                5, 0, 255, 255, 0, 0, 0, 0, 0, 0, 0, 0,
            ]
        );
        assert_eq!(control[33], 1);
        assert_eq!(&control[54..56], &[0, 0]);
        assert!(send_touch(&mut control, TouchAction::Up, 720, 456, 720, 1280).is_err());
        assert_eq!(control.len(), 64);
    }
}
