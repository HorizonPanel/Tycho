//! Horizon Widgets API v1, one connection per widget.
use serde::{Deserialize, Serialize};
use std::{
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    time::{Duration, Instant},
};
use windows_sys::Win32::Storage::FileSystem::SECURITY_IDENTIFICATION;

const PIPE: &str = r"\\.\pipe\Horizon.Widgets.v1";
const LIMIT: usize = 65536;

#[derive(Serialize)]
pub struct Image {
    pub width: usize,
    pub height: usize,
    pub rgba: String,
}
#[derive(Serialize)]
pub struct Canvas {
    pub width: usize,
    pub height: usize,
    pub token: u64,
    pub action: &'static str,
}
#[derive(Serialize)]
pub struct Widget {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub canvas: Option<Canvas>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<Image>,
    pub id: String,
    pub title: String,
    pub icon: String,
    pub value: String,
    pub body: String,
    pub color: Option<String>,
    pub buttons: Vec<Button>,
}
#[derive(Serialize)]
pub struct Button {
    pub id: String,
    pub label: String,
}
#[derive(Deserialize, Debug)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMessage {
    Registered,
    Event {
        action: String,
        #[serde(default)]
        text: String,
    },
    Error {
        code: String,
        message: String,
    },
}

fn frame(buf: &mut Vec<u8>) -> io::Result<Option<ServerMessage>> {
    if let Some(i) = buf.iter().position(|&b| b == b'\n') {
        let msg = serde_json::from_slice(&buf[..i])?;
        buf.drain(..=i);
        return Ok(Some(msg));
    }
    if buf.len() >= LIMIT {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(None)
}
fn send(w: &mut impl Write, widget: &Widget, register: bool) -> io::Result<()> {
    let mut data = serde_json::json!({"type":"update","widget":widget});
    if register {
        data["type"] = "register".into();
        data["version"] = 1.into();
    }
    let mut bytes = serde_json::to_vec(&data)?;
    bytes.push(b'\n');
    if bytes.len() > LIMIT {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    w.write_all(&bytes)
}
fn registration_error(code: String, message: String) -> io::Error {
    if code == "invalid_request"
        && (message.starts_with("unknown field `image`")
            || message.starts_with("unknown field `canvas`"))
    {
        return io::Error::new(io::ErrorKind::Unsupported, message);
    }
    io::Error::other(format!("{code}: {message}"))
}
fn negotiate<T>(
    mut widget: Widget,
    mut register: impl FnMut(&Widget) -> io::Result<T>,
) -> io::Result<T> {
    loop {
        match register(&widget) {
            Err(e)
                if e.kind() == io::ErrorKind::Unsupported
                    && e.to_string().starts_with("unknown field `canvas`")
                    && widget.canvas.is_some() =>
            {
                widget.canvas = None;
            }
            Err(e)
                if e.kind() == io::ErrorKind::Unsupported
                    && e.to_string().starts_with("unknown field `image`")
                    && widget.image.is_some() =>
            {
                widget.image = None;
            }
            result => return result,
        }
    }
}
pub struct Client {
    writer: File,
    pending: Vec<u8>,
    graphics: bool,
    canvas: bool,
}
impl Client {
    pub fn connect(widget: Widget) -> io::Result<Self> {
        negotiate(widget, Self::register)
    }
    fn register(widget: &Widget) -> io::Result<Self> {
        let until = Instant::now() + Duration::from_secs(3);
        let mut writer = loop {
            match OpenOptions::new()
                .read(true)
                .write(true)
                .security_qos_flags(SECURITY_IDENTIFICATION)
                .open({
                    #[cfg(test)]
                    let pipe = std::env::var("TYCHO_TEST_PIPE").unwrap_or_else(|_| PIPE.into());
                    #[cfg(not(test))]
                    let pipe = PIPE;
                    pipe
                }) {
                Err(e) if e.raw_os_error() == Some(231) && Instant::now() < until => {
                    std::thread::sleep(Duration::from_millis(20))
                }
                other => break other?,
            }
        };
        send(&mut writer, widget, true)?;
        let mut client = Self {
            writer,
            pending: Vec::new(),
            graphics: widget.image.is_some(),
            canvas: widget.canvas.is_some(),
        };
        loop {
            match client.try_recv()? {
                Some(ServerMessage::Registered) => return Ok(client),
                Some(ServerMessage::Error { code, message }) => {
                    return Err(registration_error(code, message));
                }
                Some(_) => return Err(io::ErrorKind::InvalidData.into()),
                None if Instant::now() >= until => return Err(io::ErrorKind::TimedOut.into()),
                None => std::thread::sleep(Duration::from_millis(10)),
            }
        }
    }
    pub fn try_recv(&mut self) -> io::Result<Option<ServerMessage>> {
        use std::ptr::null_mut;
        use windows_sys::Win32::System::Pipes::PeekNamedPipe;
        if !self.pending.contains(&b'\n') {
            let mut available = 0;
            // Keep the handle alive and request only the available byte count.
            if unsafe {
                PeekNamedPipe(
                    self.writer.as_raw_handle(),
                    null_mut(),
                    0,
                    null_mut(),
                    &mut available,
                    null_mut(),
                )
            } == 0
            {
                return Err(io::Error::last_os_error());
            }
            if available == 0 {
                return Ok(None);
            }
            let mut buf = [0; 4096];
            let size = (available as usize)
                .min(buf.len())
                .min(LIMIT - self.pending.len());
            let n = self.writer.read(&mut buf[..size])?;
            if n == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            self.pending.extend_from_slice(&buf[..n]);
        }
        frame(&mut self.pending)
    }
    pub fn update(&mut self, mut widget: Widget) -> io::Result<()> {
        if !self.canvas {
            widget.canvas = None;
        }
        if !self.graphics {
            widget.image = None;
        }
        send(&mut self.writer, &widget, false)
    }
}

#[test]
fn protocol() {
    let mut reader =
        b"{\"type\":\"registered\"}\n{\"type\":\"event\",\"action\":\"toggle\",\"text\":\"\"}\n"
            .to_vec();
    assert!(matches!(
        frame(&mut reader),
        Ok(Some(ServerMessage::Registered))
    ));
    assert!(
        matches!(frame(&mut reader),Ok(Some(ServerMessage::Event{action,..})) if action=="toggle")
    );
    assert!(frame(&mut reader).unwrap().is_none());
    assert!(frame(&mut vec![b'x'; LIMIT]).is_err());
    for first in [true, false] {
        let mut bytes = Vec::new();
        send(&mut bytes, &crate::widget(1718928000, None, false), first).unwrap();
        assert_eq!(bytes.last(), Some(&b'\n'));
        let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(v["type"], if first { "register" } else { "update" });
        assert_eq!(v["version"].as_u64(), first.then_some(1));
        assert_eq!(v["widget"]["id"], crate::ID);
    }
}

#[test]
fn fallback_is_limited_to_legacy_hosts() {
    for (code, message, retry) in [
        (
            "invalid_request",
            "unknown field `image`, expected ...",
            true,
        ),
        ("denied", "unknown field `image`", false),
        ("invalid_request", "invalid image dimensions", false),
        ("duplicate_id", "duplicate widget id", false),
    ] {
        let mut calls = 0;
        let result = negotiate(crate::widget(1718928000, None, false), |w| {
            calls += 1;
            if calls == 1 {
                assert!(w.image.is_some());
                Err(registration_error(code.into(), message.into()))
            } else {
                assert!(w.image.is_none() && !w.icon.is_empty());
                Ok(())
            }
        });
        assert_eq!(result.is_ok(), retry);
        assert_eq!(calls, if retry { 2 } else { 1 });
    }
}
#[test]
fn legacy_canvas_fallback() {
    let mut w = crate::widget(1718928000, None, false);
    w.canvas = Some(Canvas {
        width: 520,
        height: 676,
        token: 1,
        action: "moon",
    });
    negotiate(w, |w| {
        if w.canvas.is_some() {
            return Err(registration_error(
                "invalid_request".into(),
                "unknown field `canvas`".into(),
            ));
        }
        assert!(w.image.is_some());
        Ok(())
    })
    .unwrap();
}
#[test]
#[ignore = "requires isolated Widgets API host"]
fn isolated_provider() {
    assert!(std::env::var("TYCHO_TEST_PIPE")
        .unwrap()
        .starts_with(r"\\.\pipe\Horizon.Widgets.Test."));
    let _ = crate::run();
}
