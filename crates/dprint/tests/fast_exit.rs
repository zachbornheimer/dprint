// The CLI exits without unwinding once `run()` returns (see `main`), so every
// durable effect has to be finished before that point: the written files, the
// incremental cache and the CLI output. Nothing may rely on a destructor to
// finish work. These tests run the built binary because the process exit is
// what is under test.
#![allow(clippy::disallowed_methods)] // standalone test binary; no Environment available

use std::path::Path;
use std::path::PathBuf;
use std::process::Command;
use std::process::Output;

/// The plugin the in-process tests use, resolved per filetype by extension
/// `txt`. Its `ending` option defaults to "formatted", so formatting `text`
/// produces `textformatted` — an observable write with no network access.
const TEST_PLUGIN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../test-plugin/test_plugin.wasm");

#[test]
fn fmt_writes_the_file_and_the_incremental_cache_before_exiting() {
  let run = Run::new();
  let file = run.write_file("a.txt", "text");

  let output = run.dprint(&["fmt", "a.txt"]);
  assert_eq!(output.status.code(), Some(0), "fmt failed: {}", String::from_utf8_lossy(&output.stderr));

  let written = std::fs::read_to_string(&file).unwrap();
  assert_eq!(written, "text_formatted", "the formatted text must be on disk after the process exits");
  assert!(
    run.incremental_cache_file_count() > 0,
    "the incremental cache is written inside the command; exiting without unwinding must not lose it"
  );
}

#[test]
fn check_reports_the_diff_and_keeps_its_exit_code() {
  let run = Run::new();
  run.write_file("b.txt", "text");

  let output = run.dprint(&["check", "b.txt"]);
  assert_eq!(output.status.code(), Some(20), "check must report unformatted files with exit code 20");

  let stdout = String::from_utf8_lossy(&output.stdout);
  assert!(!stdout.trim().is_empty(), "check output must be flushed before the process exits");
  assert!(stdout.contains("text_formatted"), "the diff must name the expected text, got: {}", stdout);
}

#[test]
fn a_run_that_formats_nothing_still_exits_zero() {
  let run = Run::new();
  run.write_file("c.txt", "text_formatted");

  let output = run.dprint(&["fmt", "c.txt"]);
  assert_eq!(output.status.code(), Some(0));
}

struct Run {
  temp_dir: tempfile::TempDir,
  cwd: PathBuf,
}

impl Run {
  fn new() -> Self {
    let temp_dir = tempfile::tempdir().unwrap();
    let cwd = temp_dir.path().join("cwd");
    std::fs::create_dir_all(&cwd).unwrap();
    std::fs::create_dir_all(temp_dir.path().join("cache")).unwrap();
    let config = format!(r#"{{ "plugins": ["{}"] }}"#, TEST_PLUGIN.replace('\\', "/"));
    std::fs::write(cwd.join("dprint.jsonc"), config).unwrap();
    Run { temp_dir, cwd }
  }

  fn write_file(&self, name: &str, text: &str) -> PathBuf {
    let path = self.cwd.join(name);
    std::fs::write(&path, text).unwrap();
    path
  }

  fn dprint(&self, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_dprint"))
      .args(args)
      .current_dir(&self.cwd)
      .env("DPRINT_CACHE_DIR", self.temp_dir.path().join("cache"))
      .output()
      .unwrap()
  }

  /// Counts the files the incremental cache keeps under the cache directory,
  /// wherever the current layout puts them.
  fn incremental_cache_file_count(&self) -> usize {
    fn walk(dir: &Path, found: &mut usize) {
      let Ok(entries) = std::fs::read_dir(dir) else {
        return;
      };
      for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
          walk(&path, found);
        } else if path.components().any(|component| component.as_os_str() == "incremental") {
          *found += 1;
        }
      }
    }
    let mut found = 0;
    walk(&self.temp_dir.path().join("cache"), &mut found);
    found
  }
}
