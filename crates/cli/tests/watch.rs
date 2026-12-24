//! Commands that run again after changes, and commands that are interrupted.

use std::{
    error::Error,
    fs, io,
    io::{BufRead as _, BufReader},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::Duration,
};

use tempfile::TempDir;

type Result<Value = ()> = std::result::Result<Value, Box<dyn Error>>;

const TIMEOUT: Duration = Duration::from_secs(30);

const PATIENCE: Duration = Duration::from_millis(700);

struct Session {
    folder: TempDir,
    child: Child,
    lines: Receiver<io::Result<String>>,
}

impl Session {
    fn start(arguments: &[&str], files: &[(&str, &str)]) -> Result<Self> {
        let folder = TempDir::new()?;
        let root = folder.path().join("project");
        fs::create_dir(&root)?;

        for (name, text) in files {
            fs::write(root.join(name), text)?;
        }

        let mut child = Command::new(env!("CARGO_BIN_EXE_instar"))
            .args(arguments)
            .current_dir(&root)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?;

        let stderr = child.stderr.take().ok_or("missing stderr")?;
        let (sender, lines) = mpsc::channel();

        thread::spawn(move || {
            BufReader::new(stderr)
                .lines()
                .try_for_each(|line| sender.send(line))
        });

        Ok(Self {
            folder,
            child,
            lines,
        })
    }

    fn write(&self, name: &str, text: &str) -> Result {
        Ok(fs::write(self.path(name), text)?)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.folder.path().join("project").join(name)
    }

    fn until(&self, end: &str) -> Result<String> {
        let mut output = String::new();

        loop {
            let line = self
                .lines
                .recv_timeout(TIMEOUT)
                .map_err(|error| format!("no `{end}`: {error}, after: {output}"))??;

            output.push_str(&line);
            output.push('\n');

            if line.contains(end) {
                return Ok(output);
            }
        }
    }

    fn pending(&self) -> Option<String> {
        self.lines.recv_timeout(PATIENCE).ok()?.ok()
    }

    fn next(&self) -> Result<String> {
        self.until("Watching for changes")
    }

    #[cfg(unix)]
    fn interrupt(mut self) -> Result<(Option<i32>, String)> {
        let status = Command::new("kill")
            .args(["-INT", &self.child.id().to_string()])
            .status()?;

        assert!(status.success());
        let output = self.until(".")?;

        Ok((self.child.wait()?.code(), output))
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _result = self.child.kill().and_then(|()| self.child.wait());
    }
}

#[test]
fn checks_follow_changes() -> Result {
    let session = Session::start(
        &["check", "--watch"],
        &[
            ("main.luau", "--!strict\nreturn require(\"./part\") + 1\n"),
            ("part.luau", "return 1\n"),
        ],
    )?;

    assert!(session.next()?.contains("No errors."));

    session.write("part.luau", "return {}\n")?;
    let output = session.next()?;
    assert!(output.contains("main.luau:2"), "{output}");

    session.write("part.luau", "return 2\n")?;
    assert!(session.next()?.contains("No errors."));

    session.write("new.luau", "local = 1\n")?;
    let output = session.next()?;
    assert!(output.contains("Checked 3 files"), "{output}");
    assert!(output.contains("new.luau:1"), "{output}");

    fs::remove_file(session.path("new.luau"))?;
    assert!(session.next()?.contains("Checked 2 files"));

    session.write("instar.toml", "exclude = [\"part.luau\"]\n")?;
    assert!(session.next()?.contains("Checked 1 file "));

    session.write("instar.toml", "exclude = 1\n")?;
    assert!(session.next()?.contains("instar.toml:1"));

    session.write("instar.toml", "")?;
    assert!(session.next()?.contains("Checked 2 files"));

    Ok(())
}

#[test]
fn unrelated_changes_are_ignored() -> Result {
    let session = Session::start(&["check", "--watch"], &[("main.luau", "return 1\n")])?;
    session.next()?;

    session.write("notes.txt", "Nothing.\n")?;
    session.write("main.luau", "return 1\n")?;
    assert_eq!(session.pending(), None);

    session.write("main.luau", "return 2\n")?;
    session.next()?;

    Ok(())
}

#[test]
fn files_outside_the_project_are_followed() -> Result {
    let session = Session::start(
        &["check", "--watch"],
        &[("main.luau", "--!strict\nreturn require(\"../part\") + 1\n")],
    )?;

    assert!(session.next()?.contains("1 error"));

    session.write("../part.luau", "return 1\n")?;
    assert!(session.next()?.contains("No errors."));

    session.write("../part.luau", "return {}\n")?;
    assert!(session.next()?.contains("1 error"));

    Ok(())
}

#[test]
fn written_files_do_not_run_again() -> Result {
    let session = Session::start(&["format", "--watch"], &[("main.luau", "return  1\n")])?;
    assert!(session.next()?.contains("1 file changed"));
    assert_eq!(session.pending(), None);

    session.write("main.luau", "return  2\n")?;
    assert!(session.next()?.contains("1 file changed"));
    assert_eq!(fs::read_to_string(session.path("main.luau"))?, "return 2\n");

    Ok(())
}

#[cfg(unix)]
#[test]
fn interrupts_end_commands() -> Result {
    let session = Session::start(&["check", "--watch"], &[("main.luau", "return 1\n")])?;
    session.next()?;
    let (status, output) = session.interrupt()?;
    assert_eq!(status, Some(0));
    assert!(output.contains("Stopped watching."), "{output}");

    let session = Session::start(&["format", "-", "--verbose"], &[])?;
    session.until("Workers")?;
    let (status, output) = session.interrupt()?;
    assert_eq!(status, Some(130));
    assert!(output.contains("Formatting interrupted."), "{output}");

    Ok(())
}
