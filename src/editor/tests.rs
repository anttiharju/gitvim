use super::*;
use tempfile::tempdir;

#[test]
fn rapid_escape_before_command_returns_to_normal_mode() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("COMMIT_EDITMSG");
    fs::write(&path, "").unwrap();
    let mut editor = Editor::open(&path).unwrap();
    keys(&mut editor, "iSubject");
    editor.handle(Event::Key(KeyEvent::new(KeyCode::Char(':'), KeyModifiers::ALT)));
    assert_eq!(keys(&mut editor, "wq\n"), Some(ExitCode::SUCCESS));
    assert_eq!(fs::read_to_string(path).unwrap(), "Subject\n");
}

#[test]
fn screen_wraps_wide_characters_and_escapes_control_bytes() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("COMMIT_EDITMSG");
    fs::write(&path, "abc界\n# \x1b[2J\n").unwrap();
    let mut editor = Editor::open(&path).unwrap();
    keys(&mut editor, "$");
    let mut frame = Vec::new();
    crate::screen::draw(&mut editor, (8, 8), &mut frame).unwrap();
    let screen = String::from_utf8(frame).unwrap();
    assert!(screen.contains("  1 "));
    assert!(screen.contains("  2 "));
    assert!(!screen.contains("\x1b[2J"));
    assert!(screen.ends_with("\x1b[2;5H\x1b[?25h"));
}

fn keys(editor: &mut Editor, input: &str) -> Option<ExitCode> {
    input.chars().find_map(|c| {
        let code = match c {
            '\n' => KeyCode::Enter,
            '\x1b' => KeyCode::Esc,
            _ => KeyCode::Char(c),
        };
        editor.handle(Event::Key(KeyEvent::from(code)))
    })
}

#[test]
fn enter_at_end_of_new_message_preserves_blank_line() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("COMMIT_EDITMSG");
    fs::write(&path, "").unwrap();
    let mut editor = Editor::open(&path).unwrap();
    assert_eq!(keys(&mut editor, "iSubject\n\nBody\n\x1b:wq\n"), Some(ExitCode::SUCCESS));
    assert_eq!(fs::read_to_string(path).unwrap(), "Subject\n\nBody\n\n");
}

#[test]
fn commit_preserves_comments_and_wraps_typed_text() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("COMMIT_EDITMSG");
    fs::write(&path, "\n# comment\n").unwrap();
    let mut editor = Editor::open(&path).unwrap();
    let line = "word ".repeat(14);
    assert_eq!(keys(&mut editor, &format!("iFix 界\n\n{line}last\x1b:wq\n")), Some(ExitCode::SUCCESS));
    assert_eq!(
        fs::read_to_string(path).unwrap(),
        format!("Fix 界\n\n{}\nlast\n# comment\n", line.trim_end())
    );
}

#[test]
fn rebase_changes_action_and_preserves_crlf() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("git-rebase-todo");
    fs::write(&path, "pick abc first\r\npick def second\r\n").unwrap();
    let mut editor = Editor::open(&path).unwrap();
    assert_eq!(keys(&mut editor, "jciwfixup\x1bZZ"), Some(ExitCode::SUCCESS));
    assert_eq!(fs::read_to_string(path).unwrap(), "pick abc first\r\nfixup def second\r\n");
}

#[test]
fn quit_protects_changes_and_abort_returns_failure() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("MERGE_MSG");
    fs::write(&path, "initial\n").unwrap();
    let mut editor = Editor::open(&path).unwrap();
    assert_eq!(keys(&mut editor, "A!\x1b:w\nA?\x1b:q\n"), None);
    assert!(editor.message.contains("E37"));
    assert_eq!(keys(&mut editor, ":q!\n"), Some(ExitCode::SUCCESS));
    let mut editor = Editor::open(&path).unwrap();
    assert_eq!(keys(&mut editor, "dd:cq\n"), Some(ExitCode::FAILURE));
    assert_eq!(fs::read_to_string(path).unwrap(), "initial!\n");
}

#[test]
fn failed_write_keeps_editor_open() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("COMMIT_EDITMSG");
    fs::write(&path, "").unwrap();
    let mut editor = Editor::open(&path).unwrap();
    fs::remove_file(path).unwrap();
    assert_eq!(keys(&mut editor, "iFix\x1b:wq\n"), None);
    assert!(editor.message.contains("Cannot write"));
    assert_eq!(editor.edit.text(), "Fix");
}
