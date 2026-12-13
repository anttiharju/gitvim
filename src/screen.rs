use crate::editor::Editor;
use crossterm::{
    cursor::{Hide, MoveTo, Show},
    queue,
    style::{Attribute, Color, Print, SetAttribute, SetForegroundColor},
    terminal::{Clear, ClearType},
};
use crossterm_vim::{Mode, VimBuffer};
use std::io::{self, Write};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};
use vimcore::ops::{span_from_visual, span_from_visual_block};

fn clipped(text: &str, width: usize) -> String {
    let mut left = width;
    text.chars()
        .map(|c| if c.is_control() { '?' } else { c })
        .take_while(|c| {
            let size = c.width().unwrap_or(0);
            if size > left {
                return false;
            }
            left -= size;
            true
        })
        .collect()
}

fn keep_end(text: &str, width: usize) -> String {
    let text = clipped(text, usize::MAX);
    if text.width() <= width {
        return text;
    }
    if width == 0 {
        return String::new();
    }
    let mut used = 1;
    let mut start = text.len();
    for (index, ch) in text.char_indices().rev() {
        used += ch.width().unwrap_or(0);
        if used > width {
            break;
        }
        start = index;
    }
    format!("<{}", &text[start..])
}

fn footer(editor: &Editor, width: usize, row: usize, col: usize, position: &str, out: &mut Vec<u8>) -> io::Result<Option<usize>> {
    let edit = &editor.edit;
    let modified = if editor.modified() { " [+]" } else { "" };
    let field = (width / 2).min(18).saturating_sub(3);
    let ruler = format!("{:<field$}{position:>3}", format!("{},{}", row + 1, col));
    let available = width.saturating_sub(ruler.len() + 1);
    let name = keep_end(&format!("{}{modified}", edit.host().name), available);
    let padding = width.saturating_sub(name.width() + ruler.len());
    queue!(
        out,
        SetAttribute(Attribute::Bold),
        SetAttribute(Attribute::Reverse),
        Print(name),
        Print(" ".repeat(padding)),
        Print(clipped(&ruler, width)),
        SetAttribute(Attribute::Reset)
    )?;
    Ok(if let Mode::CommandLine { prompt } = edit.mode() {
        let cmd = clipped(&format!("{prompt}{}", edit.vim().cmdline.buffer), width);
        queue!(out, Print("\r\n"), Print(&cmd))?;
        Some(cmd.width().min(width - 1))
    } else {
        let message = match edit.mode_indicator() {
            "" => editor.message.clone(),
            "V-LINE" => "-- VISUAL LINE --".into(),
            "V-BLOCK" => "-- VISUAL BLOCK --".into(),
            mode => format!("-- {mode} --"),
        };
        let showcmd = edit.showcmd();
        let message = if edit.mode_indicator().is_empty() && message.starts_with('"') {
            keep_end(&message, width.saturating_sub(12))
        } else {
            clipped(&message, width.saturating_sub(showcmd.width()))
        };
        let pad = width.saturating_sub(message.width() + 11);
        queue!(
            out,
            Print("\r\n"),
            Print(message),
            Print(" ".repeat(pad)),
            Print(clipped(&showcmd, 11.min(width)))
        )?;
        None
    })
}

fn rebase_colors(line: &str) -> Vec<Color> {
    let mut colors = vec![Color::Reset; line.len()];
    let action = line.split_whitespace().next().unwrap_or("");
    let comment = line.trim_start().starts_with('#');
    if comment {
        colors.fill(Color::DarkBlue);
    } else if line.starts_with(action) {
        colors[..action.len()].fill(match action {
            "p" | "pick" => Color::DarkGreen,
            "e" | "edit" | "b" | "break" => Color::DarkMagenta,
            "d" | "drop" | "noop" => Color::DarkBlue,
            "r" | "reword" | "s" | "squash" | "f" | "fixup" | "x" | "exec" | "m" | "merge" | "l" | "label" | "t" | "reset" => Color::DarkYellow,
            _ => Color::Reset,
        });
        if matches!(action, "exec" | "x") {
            return colors;
        }
    }
    let mut summary = false;
    let mut start = 0;
    for (end, separator) in line.char_indices().chain([(line.len(), ' ')]) {
        if separator.is_alphanumeric() || separator == '_' {
            continue;
        }
        let word = &line[start..end];
        if word.len() >= 7 && word.bytes().all(|b| b.is_ascii_hexdigit()) {
            colors[start..end].fill(Color::DarkCyan);
            if !comment && !summary {
                let rest = line[end..].trim_start();
                colors[line.len() - rest.len()..].fill(Color::DarkRed);
                summary = true;
            }
        }
        start = end + separator.len_utf8();
    }
    if summary && line.ends_with(" # empty") {
        colors[line.len() - "# empty".len()..].fill(Color::DarkBlue);
    }
    colors
}

pub fn draw(editor: &mut Editor, size: (u16, u16), out: &mut impl Write) -> io::Result<()> {
    let (width, height) = (size.0 as usize, size.1.saturating_sub(2) as usize);
    if height == 0 || width < 6 {
        return Ok(());
    }
    let edit = &mut editor.edit;
    let count = edit.buffer().lines().len();
    let gutter = (count.to_string().len() + 1).max(4).min(width - 2);
    edit.set_viewport_height(height);
    edit.set_viewport_width(width - gutter);
    let buf = edit.buffer();
    let cursor = edit.cursor_offset();
    let current = buf.offset_to_line(cursor);
    let top = edit.scroll_top().min(current).max((current + 1).saturating_sub(height));
    let selection = span_from_visual(edit.vim(), &*buf);
    let block = span_from_visual_block(edit.vim(), &*buf);
    let mut rows = Vec::new();
    let mut point = (gutter, 0);
    let mut last = top;
    let mut incomplete = false;
    for index in top..count {
        if rows.len() >= height && index > current {
            break;
        }
        last = index;
        let first_row = rows.len();
        let line = buf.line(index);
        let start = buf.line_start(index);
        let mut row = Vec::new();
        queue!(
            row,
            SetForegroundColor(Color::DarkYellow),
            Print(format!("{:>digits$} ", index + 1, digits = gutter - 1)),
            SetForegroundColor(Color::Reset)
        )?;
        let mut x = gutter;
        let mut column = 0;
        let mut style = (Color::Reset, false);
        let colors = editor.rebase.then(|| rebase_colors(line));
        let selected_bytes = if let Some(block) = &block {
            index.checked_sub(block.first_line).and_then(|n| block.rows.get(n)).cloned()
        } else {
            selection.as_ref().map(|s| s.start..s.end)
        };
        for (offset, c) in line.char_indices() {
            let byte = start + offset;
            let ch = if c.is_control() { '?' } else { c };
            let cells = if c == '\t' {
                (8 - column % 8).min(width - gutter)
            } else {
                ch.width().unwrap_or(0)
            };
            if x + cells > width {
                rows.push(row);
                row = Vec::new();
                x = gutter;
                queue!(
                    row,
                    SetForegroundColor(Color::DarkYellow),
                    Print(" ".repeat(gutter)),
                    SetForegroundColor(Color::Reset)
                )?;
                style = (Color::Reset, false);
            }
            if byte == cursor {
                point = (x, rows.len());
            }
            let color = if let Some(colors) = &colors {
                colors[offset]
            } else if line.starts_with('#') {
                Color::DarkCyan
            } else if index == 0 && column >= 50 {
                Color::Red
            } else {
                Color::Reset
            };
            let selected = selected_bytes.as_ref().is_some_and(|range| range.contains(&byte))
                || edit.host().current_highlight.as_ref().is_some_and(|range| range.contains(&byte));
            if style != (color, selected) {
                queue!(row, SetAttribute(Attribute::Reset), SetForegroundColor(color))?;
                if selected {
                    queue!(row, SetAttribute(Attribute::Reverse))?;
                }
                style = (color, selected);
            }
            if c == '\t' {
                row.extend_from_slice(&b"        "[..cells]);
            } else {
                write!(row, "{ch}")?;
            }
            x += cells;
            column += cells;
        }
        if index == current && cursor >= start + line.len() {
            if x == width {
                rows.push(row);
                row = Vec::new();
                x = gutter;
            }
            point = (x, rows.len());
        }
        rows.push(row);
        // Vim marks a line that cannot fit below the cursor instead of showing part of it.
        if index > current && rows.len() > height.max(point.1 + 1) {
            rows.truncate(first_row);
            incomplete = true;
            break;
        }
    }
    let skip = (point.1 + 1).saturating_sub(height);
    let position = match (top + skip == 0, last + 1 == count && !incomplete && rows.len() <= height + skip) {
        (true, true) => "All".into(),
        (true, false) => "Top".into(),
        (false, true) => "Bot".into(),
        _ => format!("{}%", top * 100 / count),
    };
    let mut frame = Vec::new();
    queue!(frame, Hide)?;
    for y in 0..height {
        queue!(frame, MoveTo(0, y as u16), Clear(ClearType::CurrentLine))?;
        if let Some(row) = rows.get(y + skip) {
            frame.extend_from_slice(row);
        } else {
            let marker = if incomplete { "@@@" } else { "~" };
            queue!(frame, SetForegroundColor(Color::Blue), Print(marker))?;
        }
        queue!(frame, SetAttribute(Attribute::Reset))?;
    }
    let col = if buf.line(current).is_empty() && edit.mode() == Mode::Normal {
        0
    } else {
        cursor - buf.line_start(current) + 1
    };
    queue!(frame, MoveTo(0, height as u16), Clear(ClearType::FromCursorDown))?;
    drop(buf);
    let (x, y) = match footer(editor, width, current, col, &position, &mut frame)? {
        Some(x) => (x, height + 1),
        None => (point.0, point.1 - skip),
    };
    queue!(frame, MoveTo(x as u16, y as u16), Show)?;
    out.write_all(&frame)?;
    out.flush()
}
