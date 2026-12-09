#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[path = "../native_mirror/transport.rs"]
mod transport;
#[path = "../native_mirror/viewer.rs"]
mod viewer;

use std::error::Error;
use std::io::{self, Read};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            std::process::ExitCode::FAILURE
        }
    }
}

fn run() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [adb, serial, server, max_size, max_fps, bitrate_mbps] = args.as_slice() else {
        return Err(
            "用法：rscrcpy-mirror <adb> <serial> <server> <max-size> <max-fps> <bitrate-mbps>"
                .into(),
        );
    };
    let serial = serial.to_str().ok_or("设备序列号无效")?;
    let quality = [max_size, max_fps, bitrate_mbps].map(|value| {
        value
            .to_str()
            .and_then(|value| value.parse::<u32>().ok())
            .ok_or("投屏质量参数无效")
    });
    let [max_size, max_fps, bitrate_mbps] = quality;

    let stop = Arc::new(AtomicBool::new(false));
    let stdin_stop = Arc::clone(&stop);
    std::thread::spawn(move || {
        let _ = io::stdin().read(&mut [0]);
        stdin_stop.store(true, Ordering::Release);
    });

    let connection = transport::Connection::start(
        Path::new(adb),
        Path::new(server),
        serial,
        [max_size?, max_fps?, bitrate_mbps?],
        &stop,
    );
    match connection {
        Ok(connection) => viewer::run(connection, &stop),
        Err(error) if error.kind() == io::ErrorKind::Interrupted => Ok(()),
        Err(error) => Err(error.into()),
    }
}
