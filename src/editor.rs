use crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use host::Host;
use std::{
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};
use tempfile::NamedTempFile;
use unicode_width::UnicodeWidthStr;
use vimcore::{Ctx, Key, KeyResult, Mode, RegisterKind, VimBuffer, VimBufferMut, VimState, registers::UNNAMED};

mod host;

pub struct Editor {
    pub edit: VimState,
    pub host: Host,
    pub message: String,
    pub rebase: bool,
    path: PathBuf,
    saved: String,
    crlf: bool,
}

#[cfg(test)]
mod tests;

impl Editor {
    pub fn open(path: &Path) -> io::Result<Self> {
        let file = fs::read_to_string(path)?;
        let crlf = file.contains("\r\n") && file.lines().count() == file.matches("\r\n").count();
        let bytes = file.len();
        let saved = if crlf { file.replace("\r\n", "\n") } else { file };
        let mut edit = VimState::new();
        let name = path.file_name().and_then(|s| s.to_str());
        let commit = matches!(
            name,
            Some("COMMIT_EDITMSG" | "MERGE_MSG" | "TAG_EDITMSG" | "NOTES_EDITMSG" | "SQUASH_MSG")
        );
        let options = edit.options_mut();
        options.number = true;
        options.showcmd = true;
        options.tabstop = 8;
        options.shiftwidth = 8;
        options.expandtab = false;
        options.textwidth = if commit { 72 } else { 0 };
        options.hlsearch = false;
        options.ignorecase = false;
        options.smartcase = false;
        options.scrolloff = 1;
        let display = env::home_dir()
            .and_then(|home| path.strip_prefix(home).ok())
            .map_or_else(|| path.to_owned(), |relative| Path::new("~").join(relative));
        let display_name = path.strip_prefix(env::current_dir()?).unwrap_or(&display).display().to_string();
        let message = format!("\"{}\" {}L, {}B", display.display(), saved.lines().count(), bytes);
        Ok(Self {
            edit,
            host: Host::new(display_name, saved.clone()),
            message,
            rebase: name == Some("git-rebase-todo"),
            path: path.canonicalize()?,
            saved,
            crlf,
        })
    }

    pub fn modified(&self) -> bool {
        *self.host.buffer.text() != self.saved
    }

    fn save(&mut self) -> io::Result<()> {
        let permissions = fs::metadata(&self.path)?.permissions();
        if permissions.readonly() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let text = self.host.buffer.text().to_owned();
        let mut output = if self.crlf { text.replace('\n', "\r\n") } else { text.clone() };
        if !output.is_empty() && !output.ends_with('\n') {
            output.push_str(if self.crlf { "\r\n" } else { "\n" });
        }
        let mut tmp = NamedTempFile::new_in(self.path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
        tmp.write_all(output.as_bytes())?;
        tmp.as_file().set_permissions(permissions)?;
        tmp.persist(&self.path)?;
        self.saved = text;
        self.message = format!("\"{}\" {}L, {}B written", self.host.name, output.lines().count(), output.len());
        Ok(())
    }

    fn wrap_word(&mut self) {
        let width = self.edit.options.textwidth;
        if width == 0 {
            return;
        }
        let cursor = self.edit.cursor_offset();
        let buf = &mut self.host.buffer;
        let row = buf.offset_to_line(cursor);
        let start = buf.line_start(row);
        let line = buf.line_content(row);
        let Some(prefix) = line.get(..cursor - start) else { return };
        if prefix.width() <= width || prefix.ends_with(char::is_whitespace) {
            return;
        }
        let Some(space) = prefix.rfind([' ', '\t']) else { return };
        let end = prefix[..space].trim_end().len();
        if end == 0 {
            return;
        }
        buf.replace_range(start + end..start + space + 1, "\n");
        // The normal-mode cursor setter clamps the position to the last character.
        self.edit.cursor.offset = cursor - (space - end);
    }

    pub fn handle(&mut self, event: Event) -> Option<ExitCode> {
        match event {
            Event::Paste(text) => {
                self.message.clear();
                let text = text.replace("\r\n", "\n").replace('\r', "\n");
                if matches!(self.edit.mode(), Mode::Insert | Mode::Replace) {
                    self.insert(&text);
                } else if !text.is_empty() {
                    self.edit.registers.lock().unwrap().store(UNNAMED, text, RegisterKind::Charwise);
                    self.process(Key::char('p'));
                }
                None
            }
            Event::Key(mut key) if key.kind != KeyEventKind::Release => {
                // Terminals encode a rapid Esc followed by a character as Alt+character.
                if key.modifiers.contains(KeyModifiers::ALT) {
                    key.modifiers.remove(KeyModifiers::ALT);
                    return self.key(KeyEvent::from(KeyCode::Esc)).or_else(|| self.key(key));
                }
                self.key(key)
            }
            _ => None,
        }
    }

    fn insert(&mut self, text: &str) {
        let mut buf = self.host.buffer.clone();
        self.edit.record_typed_text(text);
        self.edit.insert_text_at_cursor(
            &mut Ctx {
                buf: &mut buf,
                host: &mut self.host,
            },
            text,
        );
    }

    fn process(&mut self, key: Key) {
        let mut buf = self.host.buffer.clone();
        self.host.cursor = self.edit.cursor_offset();
        let printable = key.printable_char();
        if self.edit.handle_key(
            &mut Ctx {
                buf: &mut buf,
                host: &mut self.host,
            },
            key,
        ) == KeyResult::Unknown
            && let Some(c) = printable
        {
            self.insert(&c.to_string());
        }
    }

    fn key(&mut self, event: KeyEvent) -> Option<ExitCode> {
        self.message.clear();
        let key = terminal_key(event)?;
        let enter = key == Key::enter();
        let command = if enter && self.edit.mode() == (Mode::CommandLine { prompt: ':' }) {
            self.edit.cmdline.buffer.trim()
        } else {
            ""
        };
        if matches!(command.trim_end_matches('!'), "cq" | "cqu" | "cqui" | "cquit") {
            return Some(ExitCode::FAILURE);
        }
        let write_even_if_clean = command.starts_with('w');
        // Keep the final line terminator distinct from a new, empty line.
        let buf = &mut self.host.buffer;
        if enter && self.edit.mode() == Mode::Insert && !buf.text().ends_with('\n') {
            buf.insert_text(buf.len(), "\n");
        }
        let typed = self.edit.mode() == Mode::Insert && matches!(event.code, KeyCode::Char(_));
        self.process(key);
        if typed && self.edit.mode() == Mode::Insert {
            self.wrap_word();
        }
        if let Some(status) = self.host.status.take() {
            self.message = status;
        }
        let close = self.host.close.take();
        if std::mem::take(&mut self.host.save_requested)
            && (close.is_none() || write_even_if_clean || self.modified())
            && let Err(error) = self.save()
        {
            self.message = format!("Cannot write the file: {error}");
            return None;
        }
        if let Some(forced) = close {
            if forced || !self.modified() {
                return Some(ExitCode::SUCCESS);
            }

            self.message = "E37: No write since last change (add ! to override)".into();
        }
        None
    }
}

fn terminal_key(event: KeyEvent) -> Option<Key> {
    let control = event.modifiers.contains(KeyModifiers::CONTROL);
    let mut key = match event.code {
        KeyCode::Char(c) if control => match c.to_ascii_lowercase() {
            'm' => return Some(Key::enter()),
            'h' => return Some(Key::backspace()),
            '[' => return Some(Key::escape()),
            c => Key::char(c),
        },
        KeyCode::Char(c) => Key::char(c),
        KeyCode::Enter => Key::enter(),
        KeyCode::Esc => Key::escape(),
        KeyCode::Backspace => Key::backspace(),
        KeyCode::Tab | KeyCode::BackTab => Key::tab(),
        KeyCode::Delete => Key::named("delete"),
        KeyCode::Insert => Key::named("insert"),
        KeyCode::Left => Key::named("left"),
        KeyCode::Right => Key::named("right"),
        KeyCode::Up => Key::named("up"),
        KeyCode::Down => Key::named("down"),
        KeyCode::Home => Key::named("home"),
        KeyCode::End => Key::named("end"),
        KeyCode::PageUp => Key::named("pageup"),
        KeyCode::PageDown => Key::named("pagedown"),
        KeyCode::F(n) => Key::named(&format!("f{n}")),
        _ => return None,
    };
    key.modifiers.control = control;
    key.modifiers.shift = !control && event.modifiers.contains(KeyModifiers::SHIFT);
    key.modifiers.platform = event.modifiers.intersects(KeyModifiers::SUPER | KeyModifiers::HYPER | KeyModifiers::META);
    Some(key)
}
