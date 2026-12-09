use crate::transport::{read_video, send_touch, Connection, TouchAction, VideoPacket};
use crate::Result;
use ffmpeg_next as ffmpeg;
use sdl3::event::{Event, WindowEvent};
use sdl3::keyboard::Keycode;
use sdl3::mouse::MouseButton;
use sdl3::pixels::{Color, PixelFormat};
use sdl3::render::WindowCanvas;
use std::io::{self, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

struct Picture {
    image: ffmpeg::frame::Video,
    device_size: (u16, u16),
}

struct Touch {
    action: TouchAction,
    position: (u16, u16),
    size: (u16, u16),
}

pub fn run(mut connection: Connection, stop: &AtomicBool) -> Result<()> {
    let mut control = connection.control.try_clone()?;
    control.set_write_timeout(Some(Duration::from_millis(250)))?;
    let (touches, pending_touches) = mpsc::sync_channel::<Touch>(16);
    let latest = Mutex::new(None);

    thread::scope(|scope| {
        let video = scope.spawn(|| decode(&mut connection.video, &latest, stop));
        let writer = scope.spawn(move || -> Result<()> {
            for touch in pending_touches {
                if stop.load(Ordering::Acquire) {
                    break;
                }
                let (x, y) = touch.position;
                let (width, height) = touch.size;
                send_touch(&mut control, touch.action, x, y, width, height)?;
            }
            Ok(())
        });

        let window = show_window(&connection.name, &latest, &touches, || {
            stop.load(Ordering::Acquire) || video.is_finished() || writer.is_finished()
        });

        stop.store(true, Ordering::Release);
        drop(touches);
        let video = video.join().map_err(|_| "视频线程异常退出");
        let writer = writer.join().map_err(|_| "触控线程异常退出");
        window?;
        video??;
        writer??;
        Ok(())
    })
}

fn decode(video: &mut TcpStream, latest: &Mutex<Option<Picture>>, stop: &AtomicBool) -> Result<()> {
    ffmpeg::init()?;
    let codec = ffmpeg::decoder::find(ffmpeg::codec::Id::H264).ok_or("缺少 H.264 解码器")?;
    let mut context = ffmpeg::codec::Context::new_with_codec(codec);
    context.set_flags(ffmpeg::codec::Flags::LOW_DELAY);
    let mut options = ffmpeg::Dictionary::new();
    options.set("max_pixels", "33554432");
    let mut decoder = context.decoder().open_as_with(codec, options)?.video()?;
    let mut device_size = None;
    let mut config = Vec::new();
    let mut scaler: Option<ffmpeg::software::scaling::Context> = None;

    loop {
        let packet = match read_video(video, stop) {
            Ok(packet) => packet,
            Err(_) if stop.load(Ordering::Acquire) => return Ok(()),
            Err(error) => return Err(error.into()),
        };
        match packet {
            VideoPacket::Session { width, height } => {
                decoder.flush();
                config.clear();
                device_size = Some((width, height));
            }
            VideoPacket::Frame {
                data,
                pts,
                keyframe,
            } => {
                let device_size = device_size.ok_or("视频流缺少会话头")?;
                let Some(pts) = pts else {
                    config = data;
                    continue;
                };
                // H.264 parameter sets must be sent with the next access unit.
                let mut packet = if config.is_empty() {
                    ffmpeg::Packet::copy(&data)
                } else {
                    config.extend_from_slice(&data);
                    ffmpeg::Packet::copy(&std::mem::take(&mut config))
                };
                packet.set_pts(Some(pts));
                if keyframe {
                    packet.set_flags(ffmpeg::packet::Flags::KEY);
                }
                decoder.send_packet(&packet)?;

                loop {
                    let mut frame = ffmpeg::frame::Video::empty();
                    match decoder.receive_frame(&mut frame) {
                        Ok(()) => {}
                        Err(ffmpeg::Error::Other { errno }) if errno == ffmpeg::error::EAGAIN => {
                            break;
                        }
                        Err(error) => return Err(error.into()),
                    }
                    let width = frame.width();
                    let height = frame.height();
                    let format = frame.format();
                    if !scaler.as_ref().is_some_and(|scaler| {
                        let input = scaler.input();
                        (input.format, input.width, input.height) == (format, width, height)
                    }) {
                        scaler = Some(ffmpeg::software::scaling::Context::get(
                            format,
                            width,
                            height,
                            ffmpeg::format::Pixel::BGRA,
                            width,
                            height,
                            ffmpeg::software::scaling::Flags::BILINEAR,
                        )?);
                    }
                    let mut image = ffmpeg::frame::Video::empty();
                    scaler.as_mut().unwrap().run(&frame, &mut image)?;
                    // Keep the latest decoded picture so a slow renderer never adds latency.
                    *latest.lock().unwrap() = Some(Picture { image, device_size });
                }
            }
        }
    }
}

fn show_window(
    name: &str,
    latest: &Mutex<Option<Picture>>,
    touches: &SyncSender<Touch>,
    stopping: impl Fn() -> bool,
) -> Result<()> {
    let first_frame_deadline = Instant::now() + Duration::from_secs(10);
    let first = loop {
        if stopping() {
            return Ok(());
        }
        if let Some(picture) = latest.lock().unwrap().take() {
            break picture;
        }
        if Instant::now() >= first_frame_deadline {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "等待 Android 首帧超时").into());
        }
        thread::sleep(Duration::from_millis(8));
    };

    let sdl = sdl3::init()?;
    let video = sdl.video()?;
    let (max_width, max_height) = video
        .get_primary_display()
        .and_then(|display| display.get_usable_bounds())
        .map_or((1100, 800), |bounds| {
            (bounds.width() * 4 / 5, bounds.height() * 4 / 5)
        });
    let width = first.image.width();
    let height = first.image.height();
    let scale = (f64::from(max_width) / f64::from(width))
        .min(f64::from(max_height) / f64::from(height))
        .min(1.0);
    let title = format!("Rscrcpy — {name}");
    let mut canvas = video
        .window(
            &title,
            ((f64::from(width) * scale) as u32).max(1),
            ((f64::from(height) * scale) as u32).max(1),
        )
        .position_centered()
        .high_pixel_density()
        .resizable()
        .build()?
        .into_canvas();
    canvas.set_draw_color(Color::BLACK);
    let creator = canvas.texture_creator();
    let mut texture = None;
    let mut picture = Some(first);
    let mut device_size = (0, 0);
    let mut pressed = None;
    let mut ready = false;
    let mut redraw = false;
    let mut events = sdl.event_pump()?;

    while !stopping() {
        if let Some(Picture {
            image,
            device_size: size,
        }) = picture.take()
        {
            let (width, height) = (image.width(), image.height());
            if texture.is_none()
                || canvas.logical_size().0 != width
                || canvas.logical_size().1 != height
            {
                texture =
                    Some(creator.create_texture_streaming(PixelFormat::BGRA32, width, height)?);
                canvas.set_logical_size(
                    width,
                    height,
                    sdl3::sys::render::SDL_LOGICAL_PRESENTATION_LETTERBOX,
                )?;
            }
            texture
                .as_mut()
                .unwrap()
                .update(None, image.data(0), image.stride(0))?;
            device_size = size;
            redraw = true;
        }
        if redraw {
            canvas.clear();
            canvas.copy(texture.as_ref().unwrap(), None, None)?;
            if !canvas.present() {
                return Err(sdl3::get_error().into());
            }
            redraw = false;
            if !ready {
                canvas.window_mut().raise();
                let mut stdout = io::stdout().lock();
                writeln!(stdout, "RSCRCPY_READY")?;
                stdout.flush()?;
                ready = true;
            }
        }

        let event = events.wait_event_timeout(Duration::from_millis(8));
        for event in event.into_iter().chain(events.poll_iter()) {
            match event {
                Event::Quit { .. }
                | Event::KeyDown {
                    keycode: Some(Keycode::Escape),
                    ..
                }
                | Event::Window {
                    win_event: WindowEvent::CloseRequested,
                    ..
                } => return Ok(()),
                Event::Window {
                    win_event:
                        WindowEvent::Exposed
                        | WindowEvent::Resized(..)
                        | WindowEvent::PixelSizeChanged(..),
                    ..
                } => redraw = true,
                Event::MouseButtonDown {
                    mouse_btn: MouseButton::Left,
                    x,
                    y,
                    ..
                } if pressed.is_none() => {
                    if let Some(position) = touch_position(&canvas, (x, y), device_size)? {
                        touches.try_send(Touch {
                            action: TouchAction::Down,
                            position,
                            size: device_size,
                        })?;
                        pressed = Some(position);
                    }
                }
                Event::MouseButtonUp {
                    mouse_btn: MouseButton::Left,
                    ..
                }
                | Event::Window {
                    win_event: WindowEvent::FocusLost,
                    ..
                } => {
                    if let Some((x, y)) = pressed.take() {
                        let position = (x.min(device_size.0 - 1), y.min(device_size.1 - 1));
                        touches.try_send(Touch {
                            action: TouchAction::Up,
                            position,
                            size: device_size,
                        })?;
                    }
                }
                _ => {}
            }
        }
        picture = latest.lock().unwrap().take();
    }
    Ok(())
}

fn touch_position(
    canvas: &WindowCanvas,
    (x, y): (f32, f32),
    size: (u16, u16),
) -> Result<Option<(u16, u16)>> {
    let (mut render_x, mut render_y) = (0.0, 0.0);
    // SDL applies the same letterboxing and display scale used to draw the texture.
    let converted = unsafe {
        sdl3::sys::render::SDL_RenderCoordinatesFromWindow(
            canvas.raw(),
            x,
            y,
            &mut render_x,
            &mut render_y,
        )
    };
    if !converted {
        return Err(sdl3::get_error().into());
    }
    let (width, height, _) = canvas.logical_size();
    Ok(map_touch((render_x, render_y), (width, height), size))
}

fn map_touch(
    (x, y): (f32, f32),
    (width, height): (u32, u32),
    (device_width, device_height): (u16, u16),
) -> Option<(u16, u16)> {
    if !(0.0..width as f32).contains(&x) || !(0.0..height as f32).contains(&y) {
        return None;
    }
    Some((
        (f64::from(x) * f64::from(device_width) / f64::from(width)) as u16,
        (f64::from(y) * f64::from(device_height) / f64::from(height)) as u16,
    ))
}

#[cfg(test)]
mod tests {
    use super::map_touch;

    #[test]
    fn maps_visible_video_to_device_coordinates() {
        assert_eq!(
            map_touch((100.0, 250.0), (200, 500), (400, 1000)),
            Some((200, 500))
        );
        assert_eq!(map_touch((-0.1, 250.0), (200, 500), (400, 1000)), None);
        assert_eq!(map_touch((200.0, 250.0), (200, 500), (400, 1000)), None);
        assert_eq!(
            map_touch((499.5, 199.5), (500, 200), (1000, 400)),
            Some((999, 399))
        );
    }
}
