use crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use crossterm_vim::{Mode, VimBuffer, VimEdit, VimEditor};
use std::{
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};
use tempfile::NamedTempFile;
use unicode_width::UnicodeWidthStr;

pub struct Editor {
    pub edit: VimEdit,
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
        let mut edit = VimEdit::from_text(&saved);
        let name = path.file_name().and_then(|s| s.to_str());
        let commit = matches!(
            name,
            Some("COMMIT_EDITMSG" | "MERGE_MSG" | "TAG_EDITMSG" | "NOTES_EDITMSG" | "SQUASH_MSG")
        );
        let options = edit.vim_mut().options_mut();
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
        edit.host_mut().scrolloff = 1;
        let display = env::home_dir()
            .and_then(|home| path.strip_prefix(home).ok())
            .map_or_else(|| path.to_owned(), |relative| Path::new("~").join(relative));
        edit.host_mut().name = path.strip_prefix(env::current_dir()?).unwrap_or(&display).display().to_string();
        let message = format!("\"{}\" {}L, {}B", display.display(), saved.lines().count(), bytes);
        Ok(Self {
            edit,
            message,
            rebase: name == Some("git-rebase-todo"),
            path: path.canonicalize()?,
            saved,
            crlf,
        })
    }

    pub fn modified(&self) -> bool {
        self.edit.text() != self.saved
    }

    fn save(&mut self) -> io::Result<()> {
        let permissions = fs::metadata(&self.path)?.permissions();
        if permissions.readonly() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let text = self.edit.text();
        let mut output = if self.crlf { text.replace('\n', "\r\n") } else { text.clone() };
        if !output.is_empty() && !output.ends_with('\n') {
            output.push_str(if self.crlf { "\r\n" } else { "\n" });
        }
        let mut tmp = NamedTempFile::new_in(self.path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
        tmp.write_all(output.as_bytes())?;
        tmp.as_file().set_permissions(permissions)?;
        tmp.persist(&self.path)?;
        self.saved = text;
        self.message = format!("\"{}\" {}L, {}B written", self.edit.host().name, output.lines().count(), output.len());
        Ok(())
    }

    fn wrap_word(&mut self) {
        let width = self.edit.vim().options.textwidth;
        if width == 0 {
            return;
        }
        let cursor = self.edit.cursor_offset();
        let buf = self.edit.buffer();
        let row = buf.offset_to_line(cursor);
        let start = buf.line_start(row);
        let line = buf.line(row);
        let Some(prefix) = line.get(..cursor - start) else { return };
        if prefix.width() <= width || prefix.ends_with(char::is_whitespace) {
            return;
        }
        let Some(space) = prefix.rfind([' ', '\t']) else { return };
        let end = prefix[..space].trim_end().len();
        if end == 0 {
            return;
        }
        drop(buf);
        self.edit
            .with_vim_ctx(|_, ctx| ctx.buf.replace_range(start + end..start + space + 1, "\n"));
        // The normal-mode cursor setter clamps the position to the last character.
        self.edit.vim_mut().cursor.offset = cursor - (space - end);
    }

    pub fn handle(&mut self, event: Event) -> Option<ExitCode> {
        match event {
            Event::Paste(text) => {
                self.message.clear();
                self.edit.paste_text(&text.replace("\r\n", "\n").replace('\r', "\n"));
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

    fn key(&mut self, key: KeyEvent) -> Option<ExitCode> {
        self.message.clear();
        let command = if key.code == KeyCode::Enter && self.edit.mode() == (Mode::CommandLine { prompt: ':' }) {
            self.edit.vim().cmdline.buffer.trim()
        } else {
            ""
        };
        if matches!(command.trim_end_matches('!'), "cq" | "cqu" | "cqui" | "cquit") {
            return Some(ExitCode::FAILURE);
        }
        let write_even_if_clean = command.starts_with('w');
        // Keep the final line terminator distinct from a new, empty line.
        if key.code == KeyCode::Enter && self.edit.mode() == Mode::Insert && !self.edit.buffer().ends_with_newline() {
            self.edit.with_vim_ctx(|_, ctx| ctx.buf.insert_text(ctx.buf.len(), "\n"));
        }
        let typed = self.edit.mode() == Mode::Insert && matches!(key.code, KeyCode::Char(_));
        self.edit.process_keyevent(&key);
        if typed && self.edit.mode() == Mode::Insert {
            self.wrap_word();
        }
        if let Some(status) = self.edit.take_status() {
            self.message = status;
        }
        let close = self.edit.close_requested();
        if self.edit.take_save_requested()
            && (!close || write_even_if_clean || self.modified())
            && let Err(error) = self.save()
        {
            self.message = format!("Cannot write the file: {error}");
            return None;
        }
        if close {
            if self.edit.host().close_forced || !self.modified() {
                return Some(ExitCode::SUCCESS);
            }
            self.message = "E37: No write since last change (add ! to override)".into();
        }
        None
    }
}
