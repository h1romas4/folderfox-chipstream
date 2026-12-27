use std::cell::RefCell;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;

pub struct Fixtures {
    directory: PathBuf,
    files: RefCell<Vec<PathBuf>>,
}

impl Fixtures {
    pub fn new() -> Self {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory =
            std::env::temp_dir().join(format!("folderfox-test-{}-{unique}", std::process::id()));
        std::fs::create_dir(&directory).unwrap();
        Self {
            directory,
            files: RefCell::new(Vec::new()),
        }
    }

    pub fn write(&self, name: &str, data: &[u8]) -> PathBuf {
        let path = self.directory.join(name);
        std::fs::write(&path, data).unwrap();
        self.files.borrow_mut().push(path.clone());
        path
    }
}

impl Drop for Fixtures {
    fn drop(&mut self) {
        for path in self.files.get_mut() {
            let _ = std::fs::remove_file(path);
        }
        let _ = std::fs::remove_dir(&self.directory);
    }
}

pub fn path_string(path: &Path) -> &str {
    path.to_str().unwrap()
}

pub fn run_plugin(requests: impl IntoIterator<Item = Value>) -> Vec<Value> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_folderfox-chipstream"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    for request in requests {
        writeln!(stdin, "{request}").unwrap();
    }
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}
