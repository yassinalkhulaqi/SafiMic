//! Virtual microphone on PipeWire (with PulseAudio compatibility) via `pactl`.
//!
//! A null sink plus a remap of its monitor creates a source that any app can
//! record from. The app plays the cleaned audio into the sink; applications
//! (Discord, Zoom, OBS, browsers) pick "SafiMic Microphone" as their input.
//!
//! Module ids are also written to a state file: if the process is killed
//! (where `Drop` cannot run) the next start unloads the stale modules first.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use crate::Error;

/// Name of the null sink (the app's output device).
pub const SINK_NAME: &str = "SafiMic";
/// Name of the virtual source applications record from.
pub const SOURCE_NAME: &str = "SafiMic_Microphone";
/// Human-readable descriptions shown by audio apps.
const SINK_DESCRIPTION: &str = "SafiMic";
const SOURCE_DESCRIPTION: &str = "SafiMic Microphone";

/// Runs an external command. Tests replace it with a mock.
pub trait CommandRunner: Send {
    /// Runs `program args...` and returns its stdout.
    fn run(&self, program: &str, args: &[&str]) -> Result<String, Error>;
}

/// Runs real commands with [`std::process::Command`].
pub struct ShellRunner;

impl CommandRunner for ShellRunner {
    fn run(&self, program: &str, args: &[&str]) -> Result<String, Error> {
        let output = Command::new(program)
            .args(args)
            .output()
            .map_err(|e| Error::Device(format!("cannot run {program}: {e}")))?;
        if !output.status.success() {
            return Err(Error::Device(format!(
                "{program} {} failed: {}",
                args.join(" "),
                String::from_utf8_lossy(&output.stderr).trim()
            )));
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }
}

fn state_file() -> PathBuf {
    std::env::temp_dir().join("safimic-virtmic-modules")
}

fn parse_module_id(output: &str) -> Result<u32, Error> {
    output
        .trim()
        .parse()
        .map_err(|_| Error::Device(format!("unexpected pactl output: {output:?}")))
}

/// True when a PipeWire (or PulseAudio) server answers `pactl info`.
pub fn server_running(runner: &dyn CommandRunner) -> bool {
    runner.run("pactl", &["info"]).is_ok()
}

/// True when the server is specifically PipeWire.
pub fn is_pipewire(runner: &dyn CommandRunner) -> bool {
    runner
        .run("pactl", &["info"])
        .map(|info| info.to_lowercase().contains("pipewire"))
        .unwrap_or(false)
}

/// True when a source with this name is visible to applications.
pub fn source_exists(runner: &dyn CommandRunner, name: &str) -> bool {
    runner
        .run("pactl", &["list", "short", "sources"])
        .map(|list| list.lines().any(|line| line.split('\t').any(|f| f == name)))
        .unwrap_or(false)
}

/// A created virtual microphone; unloads its modules on drop.
pub struct VirtualMic {
    runner: Box<dyn CommandRunner>,
    sink_module: u32,
    source_module: u32,
}

impl VirtualMic {
    /// Creates the null sink and the remap source.
    ///
    /// Stale modules from a previous crashed run are unloaded first.
    pub fn create(runner: Box<dyn CommandRunner>) -> Result<Self, Error> {
        Self::cleanup_stale(runner.as_ref());
        let sink = parse_module_id(&runner.run(
            "pactl",
            &[
                "load-module",
                "module-null-sink",
                &format!("sink_name={SINK_NAME}"),
                &format!("sink_properties=device.description={SINK_DESCRIPTION}"),
            ],
        )?)?;
        let source = match runner.run(
            "pactl",
            &[
                "load-module",
                "module-remap-source",
                &format!("master={SINK_NAME}.monitor"),
                &format!("source_name={SOURCE_NAME}"),
                &format!("source_properties=device.description={SOURCE_DESCRIPTION}"),
            ],
        ) {
            Ok(output) => parse_module_id(&output)?,
            Err(e) => {
                // Do not leak the sink module if the source cannot be created.
                let _ = runner.run("pactl", &["unload-module", &sink.to_string()]);
                return Err(e);
            }
        };
        let _ = fs::write(state_file(), format!("{sink} {source}"));
        Ok(Self {
            runner,
            sink_module: sink,
            source_module: source,
        })
    }

    fn cleanup_stale(runner: &dyn CommandRunner) {
        let path = state_file();
        if let Ok(contents) = fs::read_to_string(&path) {
            for id in contents.split_whitespace() {
                let _ = runner.run("pactl", &["unload-module", id]);
            }
            let _ = fs::remove_file(&path);
        }
    }

    /// Id of the null-sink module.
    pub fn sink_module(&self) -> u32 {
        self.sink_module
    }

    /// Id of the remap-source module.
    pub fn source_module(&self) -> u32 {
        self.source_module
    }

    /// Unloads both modules (also called by `Drop`).
    pub fn close(&mut self) {
        if self.source_module != 0 {
            let _ = self
                .runner
                .run("pactl", &["unload-module", &self.source_module.to_string()]);
            self.source_module = 0;
        }
        if self.sink_module != 0 {
            let _ = self
                .runner
                .run("pactl", &["unload-module", &self.sink_module.to_string()]);
            self.sink_module = 0;
        }
        let _ = fs::remove_file(state_file());
    }
}

impl Drop for VirtualMic {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct MockRunner {
        calls: Arc<Mutex<Vec<String>>>,
        next_id: Arc<Mutex<u32>>,
        fail: Option<&'static str>,
    }

    impl CommandRunner for MockRunner {
        fn run(&self, program: &str, args: &[&str]) -> Result<String, Error> {
            let line = format!("{program} {}", args.join(" "));
            self.calls.lock().unwrap().push(line.clone());
            if let Some(fail) = self.fail {
                if line.contains(fail) {
                    return Err(Error::Device(format!("{fail} failed in the mock")));
                }
            }
            if args.first() == Some(&"load-module") {
                let mut id = self.next_id.lock().unwrap();
                *id += 1;
                return Ok(format!("{id}\n"));
            }
            if args.first() == Some(&"info") {
                return Ok("Server Name: PulseAudio (on PipeWire 1.0)\n".to_string());
            }
            if args.first() == Some(&"list") {
                return Ok(
                    "1\tSafiMic_Microphone\tmodule-remap-source\tfloat32le 1ch\n".to_string(),
                );
            }
            Ok(String::new())
        }
    }

    fn mock(fail: Option<&'static str>) -> (Box<MockRunner>, Arc<Mutex<Vec<String>>>) {
        let runner = Box::new(MockRunner {
            calls: Arc::default(),
            next_id: Arc::new(Mutex::new(0)),
            fail,
        });
        let calls = runner.calls.clone();
        (runner, calls)
    }

    #[test]
    fn creates_sink_then_source_and_unloads_both() {
        let (runner, calls) = mock(None);
        {
            let mic = VirtualMic::create(runner).unwrap();
            assert_eq!(mic.sink_module(), 1);
            assert_eq!(mic.source_module(), 2);
        }
        let calls = calls.lock().unwrap();
        assert!(calls[0].contains("module-null-sink"));
        assert!(calls[0].contains("sink_name=SafiMic"));
        assert!(calls[1].contains("module-remap-source"));
        assert!(calls[1].contains("master=SafiMic.monitor"));
        assert_eq!(calls[calls.len() - 2], "pactl unload-module 2".to_string());
        assert_eq!(calls[calls.len() - 1], "pactl unload-module 1".to_string());
    }

    #[test]
    fn failed_source_unloads_the_sink() {
        let (runner, calls) = mock(Some("module-remap-source"));
        assert!(VirtualMic::create(runner).is_err());
        let calls = calls.lock().unwrap();
        assert!(calls.iter().any(|c| c == "pactl unload-module 1"));
    }

    #[test]
    fn stale_modules_are_cleaned_up_first() {
        let path = state_file();
        fs::write(&path, "41 42").unwrap();
        let (runner, calls) = mock(None);
        let _mic = VirtualMic::create(runner).unwrap();
        let calls = calls.lock().unwrap();
        assert_eq!(calls[0], "pactl unload-module 41");
        assert_eq!(calls[1], "pactl unload-module 42");
        drop(calls);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn detects_the_server_and_the_source() {
        let (runner, _calls) = mock(None);
        assert!(server_running(runner.as_ref()));
        assert!(is_pipewire(runner.as_ref()));
        assert!(source_exists(runner.as_ref(), "SafiMic_Microphone"));
        assert!(!source_exists(runner.as_ref(), "Other_Microphone"));
    }
}
