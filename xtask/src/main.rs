use std::error::Error;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::Value;

fn main() -> Result<(), Box<dyn Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .ok_or("xtask has no workspace parent")?;
    let output = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .current_dir(root)
        .args([
            "build",
            "--release",
            "--package",
            "folderfox-chipstream",
            "--message-format=json-render-diagnostics",
        ])
        .stderr(Stdio::inherit())
        .output()?;

    let mut executable = None;
    for line in output.stdout.split(|byte| *byte == b'\n') {
        if line.is_empty() {
            continue;
        }
        let message: Value = serde_json::from_slice(line)?;
        match message["reason"].as_str() {
            Some("compiler-message") => {
                if let Some(rendered) = message["message"]["rendered"].as_str() {
                    eprint!("{rendered}");
                }
            }
            Some("compiler-artifact")
                if message["target"]["name"].as_str() == Some("folderfox-chipstream") =>
            {
                if let Some(path) = message["executable"].as_str() {
                    executable = Some(PathBuf::from(path));
                }
            }
            _ => {}
        }
    }

    if !output.status.success() {
        return Err(format!("release build failed: {}", output.status).into());
    }
    let executable = executable.ok_or("Cargo did not report the release executable")?;
    let name = executable.file_name().ok_or("executable has no filename")?;
    let destination = root.join("plugin").join(name);
    std::fs::copy(&executable, &destination).map_err(|error| {
        io::Error::new(
            error.kind(),
            format!("failed to copy {}: {error}", executable.display()),
        )
    })?;
    println!("Copied release binary to {}", destination.display());
    Ok(())
}
