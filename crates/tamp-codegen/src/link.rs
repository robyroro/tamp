//! Invokes the platform linker to turn an object file into an executable.
//!
//! * Windows (MSVC): `link.exe`, located through the Visual Studio installation
//!   (via the `cc` crate's registry lookup), with the static C runtime.
//! * Other hosts: the C compiler driver `cc`, or the command named by the
//!   `TAMP_CC` environment variable.

use std::fmt;
use std::path::Path;
use std::process::Command;

#[derive(Debug)]
pub enum LinkError {
    NotFound(String),
    Failed { command: String, output: String },
    Spawn(String),
}

impl fmt::Display for LinkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LinkError::NotFound(m) => write!(f, "no linker found: {m}"),
            LinkError::Failed { command, output } => write!(f, "`{command}` failed:\n{output}"),
            LinkError::Spawn(m) => write!(f, "could not run the linker: {m}"),
        }
    }
}

impl std::error::Error for LinkError {}

/// Links `object` into the executable `exe`.
pub fn link_executable(object: &Path, exe: &Path) -> Result<(), LinkError> {
    let mut cmd = linker_command(object, exe)?;
    let shown = format!("{cmd:?}");
    let out = cmd
        .output()
        .map_err(|e| LinkError::Spawn(format!("{shown}: {e}")))?;
    if out.status.success() {
        Ok(())
    } else {
        let mut output = String::from_utf8_lossy(&out.stdout).into_owned();
        output.push_str(&String::from_utf8_lossy(&out.stderr));
        Err(LinkError::Failed {
            command: shown,
            output,
        })
    }
}

#[cfg(windows)]
fn linker_command(object: &Path, exe: &Path) -> Result<Command, LinkError> {
    let target = match target_lexicon::HOST.architecture {
        target_lexicon::Architecture::X86_64 => "x86_64-pc-windows-msvc",
        target_lexicon::Architecture::Aarch64(_) => "aarch64-pc-windows-msvc",
        other => {
            return Err(LinkError::NotFound(format!(
                "unsupported Windows architecture {other}"
            )));
        }
    };
    let tool = cc::windows_registry::find_tool(target, "link.exe").ok_or_else(|| {
        LinkError::NotFound(
            "link.exe was not found; install the Visual Studio Build Tools with the C++ workload".into(),
        )
    })?;
    let mut cmd = tool.to_command();
    cmd.arg("/NOLOGO")
        .arg("/SUBSYSTEM:CONSOLE")
        // 8 MiB stack: the 4 MiB budget of runtime::STACK_BUDGET plus headroom.
        .arg("/STACK:8388608")
        .arg("/OPT:REF")
        .arg(format!("/OUT:{}", exe.display()))
        .arg(object)
        .args(["libcmt.lib", "libucrt.lib", "libvcruntime.lib", "kernel32.lib"]);
    Ok(cmd)
}

#[cfg(not(windows))]
fn linker_command(object: &Path, exe: &Path) -> Result<Command, LinkError> {
    let driver = std::env::var("TAMP_CC").unwrap_or_else(|_| "cc".to_string());
    let mut cmd = Command::new(driver);
    cmd.arg("-o").arg(exe).arg(object);
    Ok(cmd)
}
