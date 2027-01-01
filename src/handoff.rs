//! Gives a screenshot from the capture program to the editor, which is another process.
//! It goes through a pipe, so that no picture is left on the disk.

use std::io::{self, Read, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use crate::annotation::Document;
use crate::geometry::Rect;
use crate::platform::Pixels;
use serde::{Deserialize, Serialize};

const ARGUMENT: &str = "--from-capture";
const TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Serialize, Deserialize)]
pub struct Header {
    /// Where the picture is on the virtual desktop. The drawings use the same coordinates.
    pub area: Rect,
    /// Where the editor should appear.
    pub monitor: Rect,
    /// The size of a logical pixel on that monitor.
    pub scale: f32,
    pub document: Document,
}

pub struct Handoff {
    pub header: Header,
    /// The picture without the drawings.
    pub picture: Pixels,
}

impl Handoff {
    /// Starts the editor and waits until its window is visible.
    pub fn open(self) -> Result<(), String> {
        let failed = |e: io::Error| format!("The editor could not be started: {e}");
        let program = std::env::current_exe()
            .map_err(failed)?
            .with_file_name(format!("respectacle-editor{}", std::env::consts::EXE_SUFFIX));
        let mut editor = Command::new(program)
            .arg(ARGUMENT)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(failed)?;
        let (stdin, stdout) = (editor.stdin.take(), editor.stdout.take());

        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let run = || {
                let (Some(mut stdin), Some(mut stdout)) = (stdin, stdout) else {
                    return Err(io::ErrorKind::BrokenPipe.into());
                };
                self.write(&mut stdin)?;
                drop(stdin);
                stdout.read_exact(&mut [0])
            };
            let _ = sender.send(run());
        });
        let result = receiver.recv_timeout(TIMEOUT).unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into()));
        result.map_err(|e| {
            let _ = editor.kill();
            failed(e)
        })
    }

    /// The screenshot given to this process, or `None` if it was started by hand.
    pub fn receive() -> Option<io::Result<Self>> {
        // Without the argument nobody writes, and reading could wait forever
        std::env::args().any(|a| a == ARGUMENT).then(|| Self::read(&mut io::stdin().lock()))
    }

    /// Tells the capture program that the overlay can close.
    pub fn confirm() {
        let mut stdout = io::stdout();
        let _ = stdout.write_all(&[1]).and_then(|()| stdout.flush());
    }

    fn write(&self, to: &mut impl Write) -> io::Result<()> {
        let header = toml::to_string(&self.header).map_err(io::Error::other)?;
        to.write_all(&(header.len() as u64).to_le_bytes())?;
        to.write_all(header.as_bytes())?;
        to.write_all(self.picture.as_bytes())
    }

    fn read(from: &mut impl Read) -> io::Result<Self> {
        let mut length = [0; 8];
        from.read_exact(&mut length)?;
        let mut header = String::new();
        from.take(u64::from_le_bytes(length)).read_to_string(&mut header)?;
        let header: Header = toml::from_str(&header).map_err(io::Error::other)?;
        let mut picture = Pixels::new(header.area.w as u32, header.area.h as u32);
        from.read_exact(picture.make_mut_bytes())?;
        Ok(Self { header, picture })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotation::{Canvas, Font, Modifiers, Style, TextKey, Tool};
    use crate::geometry::Point;

    #[test]
    fn everything_arrives_unchanged() {
        let mut canvas = Canvas::new(Vec::new(), Vec::new(), Document::default());
        for tool in Tool::ALL {
            let style = Style { width: 3, color: [1, 2, 3], fill: Some([4, 5, 6]) };
            canvas.press(tool, style, &Font::default(), Point { x: -7, y: 3 }, 1.75);
            canvas.press_text_key(&TextKey::Insert("\"Two\"\nlines".into()));
            canvas.continue_to(Point { x: 12, y: 40 });
            canvas.set_modifiers(Modifiers { snap: true, center: true }, Point { x: 15, y: 41 });
            canvas.continue_to(Point { x: 15, y: 41 });
            canvas.finish();
            canvas.set_modifiers(Modifiers::default(), Point::default());
        }
        canvas.undo();
        canvas.redo();
        canvas.undo();
        let document = canvas.document().clone();
        assert!(document.can_undo() && document.can_redo());
        let mut picture = Pixels::new(3, 2);
        picture.make_mut_bytes().iter_mut().enumerate().for_each(|(i, b)| *b = i as u8);
        let area = Rect::new(-5, 1, 3, 2);
        let sent = Handoff { header: Header { area, monitor: area, scale: 1.75, document }, picture };

        let mut pipe = Vec::new();
        sent.write(&mut pipe).unwrap();
        let received = Handoff::read(&mut pipe.as_slice()).unwrap();
        assert_eq!(received.picture.as_bytes(), sent.picture.as_bytes());
        assert_eq!((received.header.area, received.header.scale), (area, 1.75));
        assert_eq!(received.header.document, sent.header.document);
    }
}
