use super::*;
use backend::TerminalEvent;
use cpui::{Font, Key, KeyCode, Rect, Sizing, Waker};
use std::sync::{Mutex, Weak};

#[derive(Default)]
pub(super) struct Terminals {
    tabs: Vec<Tab>,
    sequence: u64,
    active: u64,
    closing: u64,
}

struct Tab {
    key: u64,
    title: String,
    parser: Arc<Mutex<vt100::Parser<Replies>>>,
    input: Arc<mpsc::SyncSender<Action>>,
    opening: bool,
    scroll_delta: f32,
    exit: Option<u32>,
}

enum Action {
    Write(String),
    Resize(u16, u16),
}

pub(super) enum Event {
    Opened(u64, Result<()>),
    Exited(u64, u32),
    Error(String),
}

// ConPTY and cursor-aware programs ask the terminal for its identity and cursor.
struct Replies(Weak<mpsc::SyncSender<Action>>);

impl vt100::Callbacks for Replies {
    fn unhandled_csi(
        &mut self,
        screen: &mut vt100::Screen,
        first: Option<u8>,
        second: Option<u8>,
        params: &[&[u16]],
        op: char,
    ) {
        let data = match (first, second, params, op) {
            (None, None, [[6]], 'n') => {
                let (row, col) = screen.cursor_position();
                format!("\x1b[{};{}R", row + 1, col + 1)
            }
            (None, None, [[0]] | [], 'c') => "\x1b[?1;2c".into(),
            _ => return,
        };
        if let Some(input) = self.0.upgrade() {
            let _ = input.try_send(Action::Write(data));
        }
    }
}

impl Tab {
    fn new(key: u64, title: String) -> (Self, mpsc::Receiver<Action>) {
        let (tx, rx) = mpsc::sync_channel(64);
        let input = Arc::new(tx);
        let parser = vt100::Parser::new_with_callbacks(
            vt100::Parser::DEFAULT_ROWS,
            vt100::Parser::DEFAULT_COLS,
            5000,
            Replies(Arc::downgrade(&input)),
        );
        (
            Self {
                key,
                title,
                input,
                parser: Arc::new(Mutex::new(parser)),
                opening: true,
                scroll_delta: 0.,
                exit: None,
            },
            rx,
        )
    }
}

impl Terminals {
    fn open(
        &mut self,
        serial: Option<String>,
        backend: Arc<Backend>,
        tx: mpsc::Sender<UiEvent>,
        wake: Waker,
    ) {
        self.sequence += 1;
        let key = self.sequence;
        let name = serial
            .as_ref()
            .map_or_else(|| "本机终端".to_owned(), |s| format!("设备 {s}"));
        let (tab, rx) = Tab::new(key, format!("{name} · {key}"));
        let parser = tab.parser.clone();
        let owner = Arc::downgrade(&tab.input);
        self.tabs.push(tab);
        self.active = key;

        thread::spawn(move || {
            let wake_output = wake.clone();
            let notify = move |event| {
                let _ = tx.send(UiEvent::Terminal(event));
                wake.wake();
            };
            let reader = notify.clone();
            let remote = serial.is_some();
            let (first, ready) = mpsc::sync_channel(1);
            let opened = backend.open_terminal(serial, 80, 24, move |event| {
                match event {
                    TerminalEvent::Data { bytes } => {
                        parser.lock().map_err(|e| e.to_string())?.process(&bytes);
                        if remote {
                            let _ = first.try_send(());
                        }
                        wake_output.wake();
                    }
                    TerminalEvent::Exit { code } => reader(Event::Exited(key, code)),
                }
                Ok(())
            });
            let id = match opened {
                Err(error) => return notify(Event::Opened(key, Err(error))),
                Ok(id) => id,
            };
            // adb flushes typeahead while setting up raw mode. Hold input until shell output starts.
            if remote {
                let _ = ready.recv_timeout(Duration::from_secs(2));
            }
            notify(Event::Opened(key, Ok(())));
            // The tab owns the only strong sender. Closing during startup closes the PTY too.
            for action in rx {
                if owner.strong_count() == 0 {
                    break;
                }
                let result = match action {
                    Action::Write(data) => backend.write_terminal(&id, &data),
                    Action::Resize(cols, rows) => backend.resize_terminal(&id, cols, rows),
                };
                if let Err(error) = result {
                    notify(Event::Error(error));
                }
            }
            if let Err(error) = backend.close_terminal(&id) {
                notify(Event::Error(error));
            }
        });
    }

    fn close(&mut self, key: u64) {
        self.tabs.retain(|t| t.key != key);
        if self.active == key {
            self.active = self.tabs.last().map_or(0, |t| t.key);
        }
    }
}

impl NativeApp {
    pub(super) fn terminal_event(&mut self, _ui: &Ui<'_>, event: Event) {
        let sessions = &mut self.terminals;
        match event {
            Event::Opened(key, result) => {
                if let Some(tab) = sessions.tabs.iter_mut().find(|tab| tab.key == key) {
                    tab.opening = false;
                    if let Err(error) = result {
                        self.error = Some(error);
                        sessions.close(key);
                    }
                }
            }
            Event::Exited(key, code) => {
                if let Some(tab) = sessions.tabs.iter_mut().find(|tab| tab.key == key) {
                    tab.exit = Some(code);
                }
            }
            Event::Error(error) => self.error = Some(error),
        }
    }

    pub(super) fn draw_terminal(&mut self, ui: &mut Ui<'_>) {
        ui.card().fill().p(16).gap(10).children(|ui| {
            let serial = self.selected_serial();
            let sessions = &mut self.terminals;
            let full = sessions.tabs.len() >= 12;
            let mut focus = false;
            ui.flow().w_fill().gap(10).items_center().children(|ui| {
                ui.heading("交互式终端");
                ui.spacer();
                let remote = ui
                    .button("新建设备终端")
                    .primary()
                    .disabled(full || serial.is_none())
                    .clicked();
                let local = ui.button("新建本机终端").disabled(full).clicked();
                if remote || local {
                    sessions.open(
                        if remote { serial } else { None },
                        self.backend.clone(),
                        self.sender.clone(),
                        ui.waker(),
                    );
                    focus = true;
                }
            });
            if sessions.tabs.is_empty() {
                ui.separator();
                ui.column().fill().center().children(|ui| {
                    ui.empty("还没有终端会话").description(
                        "连接手机后可创建设备终端，也可以直接打开本机终端。切换页面会保留会话。",
                    );
                });
                return;
            }
            ui.text(if full {
                "最多同时打开 12 个终端。请先关闭一个标签。"
            } else {
                "支持 Ctrl-C、方向键和窗口缩放。切换页面保留会话，关闭标签结束进程。"
            })
            .muted();
            let labels = sessions
                .tabs
                .iter()
                .map(|t| {
                    let label = match t.exit {
                        Some(code) => format!("{} · 已退出 ({code})", t.title),
                        None => t.title.clone(),
                    };
                    (t.key, label)
                })
                .collect::<Vec<_>>();
            let mut closed = None;
            focus |= ui
                .tabs(&mut sessions.active, &labels)
                .line()
                .closable(&mut closed)
                .changed();
            if let Some(key) = closed {
                if sessions
                    .tabs
                    .iter()
                    .any(|t| t.key == key && t.exit.is_none())
                {
                    sessions.closing = key;
                    ui.open_dialog("close-terminal");
                } else {
                    sessions.close(key);
                }
            }
            if ui
                .alert_dialog("close-terminal", "关闭终端会话？")
                .description("关闭这个标签会结束对应的终端进程。切换工具页面会保留会话。")
                .cancel("取消")
                .confirm("关闭终端")
                .danger()
                .confirmed()
            {
                sessions.close(sessions.closing);
                focus = true;
            }
            let Some(tab) = sessions.tabs.iter_mut().find(|t| t.key == sessions.active) else {
                return;
            };
            if tab.opening {
                ui.row().gap(8).children(|ui| {
                    ui.spinner();
                    ui.text("正在打开终端…");
                });
            }
            ui.key(tab.key, |ui| {
                ui.stack().fill().mono().overflow_hidden().children(|ui| {
                    if let Err(error) = tab.draw(ui, focus) {
                        self.error = Some(error);
                    }
                });
            });
        });
    }
}

fn key_data(key: Key, app_cursor: bool) -> &'static str {
    match key {
        Key::Enter => "\r",
        Key::Tab => "\t",
        Key::Backspace => "\x7f",
        Key::Escape => "\x1b",
        Key::Insert => "\x1b[2~",
        Key::Delete => "\x1b[3~",
        Key::PageUp => "\x1b[5~",
        Key::PageDown => "\x1b[6~",
        Key::Up if app_cursor => "\x1bOA",
        Key::Down if app_cursor => "\x1bOB",
        Key::Right if app_cursor => "\x1bOC",
        Key::Left if app_cursor => "\x1bOD",
        Key::Home if app_cursor => "\x1bOH",
        Key::End if app_cursor => "\x1bOF",
        Key::Up => "\x1b[A",
        Key::Down => "\x1b[B",
        Key::Right => "\x1b[C",
        Key::Left => "\x1b[D",
        Key::Home => "\x1b[H",
        Key::End => "\x1b[F",
        Key::WordLeft => "\x1bb",
        Key::WordRight => "\x1bf",
        Key::F1 => "\x1bOP",
        Key::F2 => "\x1bOQ",
        Key::F3 => "\x1bOR",
        Key::F4 => "\x1bOS",
        Key::F5 => "\x1b[15~",
        Key::F6 => "\x1b[17~",
        Key::F7 => "\x1b[18~",
        Key::F8 => "\x1b[19~",
        Key::F9 => "\x1b[20~",
        Key::F10 => "\x1b[21~",
        Key::F11 => "\x1b[23~",
        Key::F12 => "\x1b[24~",
        _ => "",
    }
}

fn terminal_color(color: vt100::Color, fallback: Color) -> Color {
    const ANSI: [u32; 16] = [
        0x24272b, 0xb12d33, 0x277047, 0x92560b, 0x255ebe, 0x91308e, 0x056b78, 0xc2c4c7, 0x80868c,
        0xf19d9f, 0x8bc4a0, 0xe3ba7b, 0x85b3ff, 0xdf8ddb, 0x70c6cb, 0xffffff,
    ];
    let (r, g, b) = match color {
        vt100::Color::Default => return fallback,
        vt100::Color::Rgb(r, g, b) => (r, g, b),
        vt100::Color::Idx(i @ 0..=15) => return Color::hex(ANSI[i as usize]),
        vt100::Color::Idx(i @ 16..=231) => {
            let n = i - 16;
            let step = |x: u8| if x == 0 { 0 } else { 55 + 40 * x };
            (step(n / 36), step(n / 6 % 6), step(n % 6))
        }
        vt100::Color::Idx(i) => {
            let value = 8 + (i - 232) * 10;
            (value, value, value)
        }
    };
    Color::hex(u32::from_be_bytes([0, r, g, b]))
}

fn render_screen(
    t: &mut cpui::RichTextUi<'_, '_, ()>,
    screen: &vt100::Screen,
    theme: Theme,
    cursor: Option<(u16, u16)>,
    preedit: &str,
) {
    let (rows, cols) = screen.size();
    let style = |c: &vt100::Cell| {
        (
            c.fgcolor(),
            c.bgcolor(),
            c.inverse(),
            c.bold(),
            c.dim(),
            c.italic(),
            c.underline(),
        )
    };
    let mut run = String::new();
    for row in 0..rows.get() {
        if row > 0 {
            t.text("\n");
        }
        let Some(last) = (0..cols.get()).rev().find(|&col| {
            cursor == Some((row, col))
                || screen.cell(row, col).is_some_and(|cell| {
                    cell.has_contents() || cell.inverse() || cell.bgcolor() != vt100::Color::Default
                })
        }) else {
            continue;
        };
        let mut col = 0;
        while col <= last {
            let cell = screen.cell(row, col).unwrap();
            let caret = cursor == Some((row, col));
            let fg_color = match cell.fgcolor() {
                vt100::Color::Idx(i @ 1..=6) if theme.is_dark() => vt100::Color::Idx(i + 8),
                vt100::Color::Idx(i @ 9..=14) if !theme.is_dark() => vt100::Color::Idx(i - 8),
                color => color,
            };
            let mut fg = terminal_color(fg_color, theme.foreground);
            let mut bg = terminal_color(cell.bgcolor(), theme.surface);
            if cell.inverse() {
                std::mem::swap(&mut fg, &mut bg);
            }
            if caret {
                fg = theme.accent_foreground;
                bg = theme.accent;
            }
            run.clear();
            while col <= last {
                let next = screen.cell(row, col).unwrap();
                if (cursor == Some((row, col))) != caret || style(cell) != style(next) {
                    break;
                }
                if caret && !preedit.is_empty() {
                    run.push_str(preedit);
                } else if next.has_contents() {
                    run.push_str(next.contents());
                } else if !next.is_wide_continuation() {
                    run.push(if caret { '\u{a0}' } else { ' ' });
                }
                col += 1;
            }
            let mut span = t
                .text(&run)
                .text_color(if cell.dim() { fg.mix(bg, 0.4) } else { fg });
            if bg != theme.surface {
                span = span.bg(bg);
            }
            if cell.bold() {
                span = span.font_bold();
            }
            if cell.italic() {
                span = span.italic();
            }
            if cell.underline() {
                span.underline();
            }
        }
    }
}

impl Tab {
    fn draw(&mut self, ui: &mut Ui<'_>, focus: bool) -> Result<()> {
        let running = self.exit.is_none();
        // CPUI rich text handles display, selection and copy. Only the raw IME/keys need a focus target.
        let keys = ui
            .custom_area(0, Sizing::FILL, Sizing::FILL)
            .ime()
            .keys(&[Key::Tab, Key::Escape, Key::PageUp, Key::PageDown])
            .aria_role(cpui::accesskit::Role::MultilineTextInput)
            .aria_label(&self.title)
            .disabled(!running)
            .response();
        let theme = ui.theme();
        let rect = keys.rect();
        let width = ui
            .font_system()
            .measure(Font::mono(14.0 * theme.text_scale), "0")
            .max(1.);
        let height = 20.0 * theme.text_scale;
        let mut parser = self.parser.lock().map_err(|e| e.to_string())?;
        if rect.w > 0. && rect.h > 0. {
            let cols = ((rect.w - 1.) / width).clamp(2., 500.) as u16;
            let rows = (rect.h / height).clamp(2., 300.) as u16;
            let size = (rows.try_into().unwrap(), cols.try_into().unwrap());
            if parser.screen().size() != size {
                if running {
                    self.input
                        .try_send(Action::Resize(cols, rows))
                        .map_err(|e| e.to_string())?;
                }
                parser.set_size(size.0, size.1);
            }
        }
        if ui.pointer().is_some_and(|(x, y)| rect.contains(x, y)) && ui.input().scroll != 0. {
            self.scroll_delta -= ui.input().scroll / height;
            let offset = parser
                .screen()
                .scrollback()
                .saturating_add_signed(self.scroll_delta as isize);
            self.scroll_delta = self.scroll_delta.fract();
            parser.screen_mut().set_scrollback(offset);
            ui.request_repaint();
        }
        let screen = parser.screen();
        let (row, col) = screen.cursor_position();
        let col = col.min(screen.size().1.get() - 1);
        let cursor = running && screen.scrollback() == 0 && !screen.hide_cursor() && keys.focused();
        let mut data = String::new();
        let mut preedit = String::new();
        if running && keys.focused() && !ui.is_dialog_open("close-terminal") {
            ui.set_ime_caret(
                &keys,
                Rect::new(
                    f32::from(col) * width,
                    f32::from(row) * height,
                    width,
                    height,
                ),
            );
            if let Some(ime) = ui.ime_on(&keys) {
                preedit.push_str(ime.preedit());
                if ime.pasted() && screen.bracketed_paste() {
                    data = format!("\x1b[200~{}\x1b[201~", ime.text().replace('\x1b', ""));
                } else {
                    data.push_str(ime.text());
                }
                for shortcut in &ui.input().shortcuts {
                    if let KeyCode::Char(ch @ 'a'..='z') = shortcut.key {
                        if shortcut.mods.ctrl && !(ime.pasted() && ch == 'v') {
                            data.push(char::from(ch as u8 - b'a' + 1));
                        }
                    }
                }
            }
            for &key in &ui.input().keys {
                if ui.key_pressed_on(&keys, key) {
                    if key == Key::Tab && ui.input().shift {
                        continue;
                    }
                    data.push_str(key_data(key, screen.application_cursor()));
                }
            }
            if !ui.input().shift {
                ui.take_key(Key::Tab);
            }
        }
        let show_cursor =
            cursor && (!preedit.is_empty() || ui.elapsed().as_millis() / 550 % 2 == 0);
        if cursor {
            ui.request_repaint_after(Duration::from_millis(550));
        }
        let text = ui.column().absolute().inset(0).children(|ui| {
            ui.rich_text::<()>(|t| {
                render_screen(
                    t,
                    screen,
                    theme,
                    show_cursor.then_some((row, col)),
                    &preedit,
                )
            })
            .text_size(14)
            .line_height(20)
            .w_fill()
            .selectable()
            .response()
        });
        if running && (focus || keys.rect().w == 0. || text.clicks() == 1) {
            ui.focus(&keys);
        }
        if !data.is_empty() {
            if data.len() > 64 * 1024 {
                return Err("一次终端输入不能超过 64 KiB。".into());
            }
            parser.screen_mut().set_scrollback(0);
            self.input
                .try_send(Action::Write(data))
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn early_output_and_control_replies_are_scoped_to_the_tab() {
        let (tab, rx) = Tab::new(7, "设备".into());
        let parser = tab.parser.clone();
        for &byte in "你好\x1b[6n\x1b[c".as_bytes() {
            parser.lock().unwrap().process(&[byte]);
        }
        assert_eq!(parser.lock().unwrap().screen().contents(), "你好");
        assert!(matches!(rx.try_recv(), Ok(Action::Write(s)) if s == "\x1b[1;5R"));
        assert!(matches!(rx.try_recv(), Ok(Action::Write(s)) if s == "\x1b[?1;2c"));
        let (other, _) = Tab::new(8, "本机".into());
        let mut sessions = Terminals {
            tabs: vec![tab, other],
            active: 8,
            ..Default::default()
        };
        sessions.close(7);
        assert_eq!(sessions.active, 8);
        assert!(matches!(
            rx.try_recv(),
            Err(mpsc::TryRecvError::Disconnected)
        ));
    }

    #[test]
    fn native_keyboard_resize_and_scrollback() {
        struct Shell(Tab);
        impl App for Shell {
            fn ui(&mut self, ui: &mut Ui<'_>) {
                ui.stack()
                    .fill()
                    .mono()
                    .children(|ui| self.0.draw(ui, false).unwrap());
            }
        }
        let mut ctx = cpui::Context::new(Theme::light());
        let mut target = cpui::Offscreen::new(540., 200., 1.).unwrap();
        let (tab, rx) = Tab::new(1, "本机".into());
        let mut shell = Shell(tab);
        ctx.frame(&mut target, &mut shell);
        ctx.frame(&mut target, &mut shell);
        assert!(matches!(rx.try_recv(), Ok(Action::Resize(cols, 10)) if cols > 20));
        ctx.input.text.push_str("你好");
        ctx.input.push_key(Key::Enter);
        ctx.frame(&mut target, &mut shell);
        assert!(matches!(rx.try_recv(), Ok(Action::Write(s)) if s == "你好\r"));
        ctx.input.push_key(Key::Up);
        ctx.input.push_key(Key::Tab);
        ctx.frame(&mut target, &mut shell);
        assert!(matches!(rx.try_recv(), Ok(Action::Write(s)) if s == "\x1b[A\t"));
        ctx.input.push_shortcut(cpui::Shortcut::new('c').ctrl());
        ctx.frame(&mut target, &mut shell);
        assert!(matches!(rx.try_recv(), Ok(Action::Write(s)) if s == "\x03"));
        shell
            .0
            .parser
            .lock()
            .unwrap()
            .process(b"\x1b[31mtest\x1b[m\r\n".repeat(30).as_slice());
        ctx.input.pointer = Some((100., 100.));
        ctx.input.scroll = -40.;
        ctx.frame(&mut target, &mut shell);
        assert_eq!(shell.0.parser.lock().unwrap().screen().scrollback(), 2);
    }
}
