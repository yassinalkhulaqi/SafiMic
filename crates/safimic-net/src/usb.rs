//! USB mode: the phone reaches the desktop through `adb reverse`, so no
//! network is involved and the same TLS link is reused on `127.0.0.1`.

use std::process::Command;

/// Runs a command; mocked in tests.
pub trait CommandRunner: Send + Sync {
    /// Runs `program` with `args`, returning stdout on success.
    fn run(&self, program: &str, args: &[&str]) -> Result<String, String>;
}

/// The real runner: `std::process::Command`.
#[derive(Default)]
pub struct SystemRunner;

impl CommandRunner for SystemRunner {
    fn run(&self, program: &str, args: &[&str]) -> Result<String, String> {
        let output = Command::new(program)
            .args(args)
            .output()
            .map_err(|e| format!("cannot run {program}: {e}"))?;
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        if output.status.success() {
            Ok(stdout)
        } else {
            Err(if stderr.is_empty() { stdout } else { stderr })
        }
    }
}

/// True when `adb` is installed and answers.
pub fn adb_available(runner: &dyn CommandRunner) -> bool {
    runner.run("adb", &["version"]).is_ok()
}

/// Authorized devices (`adb devices` minus the header and offline entries).
pub fn adb_devices(runner: &dyn CommandRunner) -> Result<Vec<String>, String> {
    let output = runner.run("adb", &["devices"])?;
    Ok(output
        .lines()
        .skip(1)
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let serial = parts.next()?;
            (parts.next() == Some("device")).then(|| serial.to_string())
        })
        .collect())
}

/// Forwards the phone's `127.0.0.1:port` to the desktop's `port`.
pub fn adb_reverse(runner: &dyn CommandRunner, port: u16) -> Result<(), String> {
    let spec = format!("tcp:{port}");
    runner
        .run("adb", &["reverse", &spec, &spec])
        .map(|_| ())
        .map_err(|e| format!("adb reverse failed: {e}"))
}

/// Removes the forward.
pub fn adb_reverse_remove(runner: &dyn CommandRunner, port: u16) -> Result<(), String> {
    let spec = format!("tcp:{port}");
    runner
        .run("adb", &["reverse", "--remove", &spec])
        .map(|_| ())
        .map_err(|e| format!("adb reverse --remove failed: {e}"))
}

/// Active reverse forwards as `(phone, desktop)` port pairs.
pub fn adb_reverse_list(runner: &dyn CommandRunner) -> Result<Vec<(u16, u16)>, String> {
    let output = runner.run("adb", &["reverse", "--list"])?;
    Ok(output
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let local = parts.next()?.strip_prefix("tcp:")?.parse().ok()?;
            let remote = parts.next()?.strip_prefix("tcp:")?.parse().ok()?;
            Some((local, remote))
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct MockRunner {
        calls: Mutex<Vec<(String, Vec<String>)>>,
        responses: Mutex<Vec<Result<String, String>>>,
    }

    impl MockRunner {
        fn with(responses: Vec<Result<&str, &str>>) -> Self {
            Self {
                calls: Mutex::new(Vec::new()),
                responses: Mutex::new(
                    responses
                        .into_iter()
                        .map(|r| r.map(|s| s.to_string()).map_err(|s| s.to_string()))
                        .collect(),
                ),
            }
        }
    }

    impl CommandRunner for MockRunner {
        fn run(&self, program: &str, args: &[&str]) -> Result<String, String> {
            self.calls.lock().unwrap().push((
                program.to_string(),
                args.iter().map(|a| a.to_string()).collect(),
            ));
            self.responses.lock().unwrap().remove(0)
        }
    }

    #[test]
    fn reverse_runs_adb_with_the_port() {
        let runner = MockRunner::with(vec![Ok("")]);
        adb_reverse(&runner, 47820).unwrap();
        let calls = runner.calls.lock().unwrap();
        assert_eq!(calls[0].0, "adb");
        assert_eq!(calls[0].1, ["reverse", "tcp:47820", "tcp:47820"]);
    }

    #[test]
    fn reverse_failure_is_reported() {
        let runner = MockRunner::with(vec![Err("no devices/emulators found")]);
        let err = adb_reverse(&runner, 47820).unwrap_err();
        assert!(err.contains("no devices"), "{err}");
    }

    #[test]
    fn devices_are_parsed() {
        let runner = MockRunner::with(vec![Ok(
            "List of devices attached\nabc123\tdevice\nxyz\tunauthorized\n\n",
        )]);
        assert_eq!(adb_devices(&runner).unwrap(), ["abc123"]);
    }

    #[test]
    fn reverse_list_is_parsed() {
        let runner = MockRunner::with(vec![Ok("tcp:47820 tcp:47820\n")]);
        assert_eq!(adb_reverse_list(&runner).unwrap(), [(47820, 47820)]);
        let runner = MockRunner::with(vec![Err("adb: not found")]);
        assert!(adb_reverse_remove(&runner, 47820).is_err());
    }

    #[test]
    fn adb_availability() {
        let runner = MockRunner::with(vec![Ok("Android Debug Bridge version 1.0.41")]);
        assert!(adb_available(&runner));
        let runner = MockRunner::with(vec![Err("command not found")]);
        assert!(!adb_available(&runner));
    }
}
