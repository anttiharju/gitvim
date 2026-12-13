use std::{
    cell::{Ref, RefCell},
    collections::VecDeque,
    ops::Range,
    rc::Rc,
};
use vimcore::{VimBuffer, VimBufferMut, VimHost, host::ScrollAnchor};

// Vimcore calls the host to restore undo snapshots while it holds the buffer.
#[derive(Clone, Default)]
pub struct Buffer(Rc<RefCell<Document>>);

#[derive(Default)]
struct Document {
    text: String,
    starts: Vec<usize>,
}

impl Document {
    fn reindex(&mut self) {
        self.starts.clear();
        self.starts.push(0);
        self.starts
            .extend(self.text.match_indices('\n').map(|(i, _)| i + 1).filter(|&i| i < self.text.len()));
    }
}

impl Buffer {
    pub fn text(&self) -> Ref<'_, str> {
        Ref::map(self.0.borrow(), |doc| doc.text.as_str())
    }

    fn swap(&self, text: &mut String) {
        let mut doc = self.0.borrow_mut();
        std::mem::swap(&mut doc.text, text);
        doc.reindex();
    }
}

impl VimBuffer for Buffer {
    fn len(&self) -> usize {
        self.text().len()
    }

    fn line_count(&self) -> usize {
        self.0.borrow().starts.len()
    }

    fn char_at(&self, offset: usize) -> Option<char> {
        self.text().get(offset..)?.chars().next()
    }

    fn prev_char_offset(&self, offset: usize) -> Option<usize> {
        self.text().get(..offset)?.char_indices().next_back().map(|(i, _)| i)
    }

    fn line_range(&self, line: usize) -> Range<usize> {
        let doc = self.0.borrow();
        let start = |i| doc.starts.get(i).copied().unwrap_or(doc.text.len());
        start(line)..start(line.saturating_add(1))
    }

    fn offset_to_line(&self, offset: usize) -> usize {
        self.0.borrow().starts.partition_point(|&start| start <= offset) - 1
    }

    fn slice(&self, range: Range<usize>) -> String {
        self.text()[range].to_owned()
    }
}

impl VimBufferMut for Buffer {
    fn insert_text(&mut self, offset: usize, text: &str) -> bool {
        self.replace_range(offset..offset, text)
    }

    fn delete_range(&mut self, range: Range<usize>) -> bool {
        self.replace_range(range, "")
    }

    fn replace_range(&mut self, range: Range<usize>, text: &str) -> bool {
        let mut doc = self.0.borrow_mut();
        doc.text.replace_range(range, text);
        doc.reindex();
        true
    }
}

#[derive(Default)]
pub struct Host {
    pub buffer: Buffer,
    pub name: String,
    pub top: usize,
    pub height: usize,
    pub width: usize,
    pub current_highlight: Option<Range<usize>>,
    pub status: Option<String>,
    pub save_requested: bool,
    pub close: Option<bool>,
    pub cursor: usize,
    clipboard: Option<String>,
    group: Option<u64>,
    undo: VecDeque<(String, usize)>,
    redo: Vec<(String, usize)>,
}

impl Host {
    pub fn new(name: String, mut text: String) -> Self {
        let host = Self {
            name,
            height: 24,
            width: 80,
            ..Self::default()
        };
        host.buffer.swap(&mut text);
        host
    }
}

impl VimHost for Host {
    fn viewport(&self) -> (usize, usize) {
        (self.top, self.top + self.height - 1)
    }

    fn columns(&self) -> usize {
        self.width
    }

    fn scroll_to_line(&mut self, line: usize) {
        let margin = usize::from(self.height > 2);
        self.top = self
            .top
            .clamp((line + 1 + margin).saturating_sub(self.height), line.saturating_sub(margin))
            .min(self.buffer.line_count().saturating_sub(self.height));
    }

    fn scroll_to_line_anchored(&mut self, line: usize, anchor: ScrollAnchor) {
        self.top = match anchor {
            ScrollAnchor::Cursor => return self.scroll_to_line(line),
            ScrollAnchor::Top => line,
            ScrollAnchor::Center => line.saturating_sub(self.height / 2),
            ScrollAnchor::Bottom => (line + 1).saturating_sub(self.height),
        };
    }

    fn scroll_lines(&mut self, lines: i32) {
        self.top = self.top.saturating_add_signed(lines as isize).min(self.buffer.last_line());
    }

    fn clipboard_write(&mut self, text: &str) {
        self.clipboard = Some(text.to_owned());
    }

    fn clipboard_read(&self) -> Option<String> {
        self.clipboard.clone()
    }

    fn set_search_highlights(&mut self, _: &[Range<usize>], current: Option<Range<usize>>) {
        self.current_highlight = current;
    }

    fn begin_undo_group(&mut self, id: u64, cursor: usize) {
        if self.group.replace(id) != Some(id) {
            if self.undo.len() == 200 {
                self.undo.pop_front();
            }
            self.undo.push_back((self.buffer.text().to_owned(), cursor));
            self.redo.clear();
        }
    }

    fn undo(&mut self) -> Option<usize> {
        let (mut text, cursor) = self.undo.pop_back()?;
        self.buffer.swap(&mut text);
        self.redo.push((text, self.cursor));
        self.cursor = cursor;
        Some(cursor)
    }

    fn redo(&mut self) -> Option<usize> {
        let (mut text, cursor) = self.redo.pop()?;
        self.buffer.swap(&mut text);
        self.undo.push_back((text, self.cursor));
        self.cursor = cursor;
        Some(cursor)
    }

    fn save(&mut self) {
        self.save_requested = true;
    }

    fn request_close(&mut self) {
        self.request_close_forced(false);
    }

    fn request_close_forced(&mut self, forced: bool) {
        self.close = Some(forced);
    }

    fn status_message(&mut self, message: &str) {
        self.status = Some(message.to_owned());
    }

    fn buffer_name(&self) -> &str {
        &self.name
    }
}
