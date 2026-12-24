use zed_extension_api::{self as zed, Command, Extension, LanguageServerId, Result, Worktree};

use super::install;

struct Instar;

impl Extension for Instar {
    fn new() -> Self {
        Self
    }

    fn language_server_command(
        &mut self,
        language_server_id: &LanguageServerId,
        worktree: &Worktree,
    ) -> Result<Command> {
        let command = match worktree.which("instar") {
            Some(command) => command,
            None => install::executable(language_server_id)?,
        };

        Ok(Command {
            command,
            args: vec!["server".to_owned()],
            env: worktree.shell_env(),
        })
    }
}

zed::register_extension!(Instar);
