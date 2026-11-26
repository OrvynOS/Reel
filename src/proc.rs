//! Starting programs (Chromium, ffmpeg) with a clean environment, optionally inside a wrapper such
//! as a sandbox (`Wrap { prefix: ["bwrap", ...args, "--"] }`).

use std::ffi::OsString;
use std::path::Path;
use std::process::Command;

/// A command prefix every program is started through (empty: run directly).
#[derive(Clone, Debug, Default)]
pub struct Wrap {
    pub prefix: Vec<OsString>,
    /// Extra environment for the program.
    pub env: Vec<(OsString, OsString)>,
}

impl Wrap {
    pub fn none() -> Self {
        Self::default()
    }

    /// `program args...`, through the prefix, in `cwd`, with only PATH/HOME/LANG (+ `env`).
    pub fn command(&self, program: &Path, args: &[OsString], cwd: &Path) -> Command {
        let mut cmd = match self.prefix.split_first() {
            Some((first, rest)) => {
                let mut c = Command::new(first);
                c.args(rest).arg(program);
                c
            }
            None => Command::new(program),
        };
        cmd.args(args).current_dir(cwd).env_clear();
        for key in ["PATH", "SYSTEMROOT", "WINDIR", "LANG", "TZ"] {
            if let Some(v) = std::env::var_os(key) {
                cmd.env(key, v);
            }
        }
        cmd.env("HOME", cwd);
        if cfg!(windows) {
            cmd.env("TEMP", cwd).env("TMP", cwd).env("LOCALAPPDATA", cwd);
        }
        for (k, v) in &self.env {
            cmd.env(k, v);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        cmd
    }
}

/// The last `n` lines of some output, for error messages.
pub fn tail(text: &str, n: usize) -> String {
    let lines: Vec<&str> = text.trim().lines().collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}
