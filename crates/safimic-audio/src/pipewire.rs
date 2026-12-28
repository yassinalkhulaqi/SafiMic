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
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::Error;

/// Name of the null sink (the app's output device).
pub const SINK_NAME: &str = "SafiMic";
/// Name of the virtual source applications record from.
pub const SOURCE_NAME: &str = "SafiMic_Microphone";
/// Human-readable descriptions shown by audio apps.
const SINK_DESCRIPTION: &str = "SafiMic";
const SOURCE_DESCRIPTION: &str = "SafiMic Microphone";

fn quoted_description(value: &str) -> String {
    // module-args are space-delimited; quote the value so spaces survive.
    format!("\"device.description='{}'\"", value.replace('\'', ""))
}

/// Runs an external command. Tests replace it with a mock.
pub trait CommandRunner: Send {
    /// Runs `program args...` and returns its stdout.
    fn run(&self, program: &str, args: &[&str]) -> Result<String, Error>;
}

/// Runs real commands with [`std::process::Command`], killing them after a timeout.
pub struct ShellRunner {
    /// How long a command may run before it is killed.
    pub timeout: Duration,
}

impl Default for ShellRunner {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(5),
        }
    }
}

impl CommandRunner for ShellRunner {
    fn run(&self, program: &str, args: &[&str]) -> Result<String, Error> {
        let child = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| Error::Device(format!("cannot run {program}: {e}")))?;
        let deadline = Instant::now() + self.timeout;
        let mut child = child;
        loop {
            match child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) if Instant::now() >= deadline => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(Error::Device(format!(
                        "{program} timed out after {:?}",
                        self.timeout
                    )));
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(20)),
                Err(e) => return Err(Error::Device(format!("{program}: {e}"))),
            }
        }
        let output = child
            .wait_with_output()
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

fn stdout_contains(runner: &dyn CommandRunner, args: &[&str], needle: &str) -> bool {
    runner
        .run("pactl", args)
        .map(|out| out.to_lowercase().contains(&needle.to_lowercase()))
        .unwrap_or(false)
}

/// True when a PipeWire (or PulseAudio) server answers.
pub fn server_running(runner: &dyn CommandRunner) -> bool {
    runner.run("pactl", &["list", "short", "sinks"]).is_ok()
}

/// True when the server is specifically PipeWire.
///
/// `pactl info` can block on some minimal servers, so the pulse-protocol module
/// name is checked instead (pipewire-pulse exposes `module-protocol-pulse`).
pub fn is_pipewire(runner: &dyn CommandRunner) -> bool {
    stdout_contains(runner, &["list", "short", "modules"], "protocol-pulse")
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
    /// Default sink before SafiMic took over (restored on close).
    previous_sink: Option<String>,
    /// Default source before the virtual source appeared (restored on close).
    /// WirePlumber may switch the default source to a newly created source;
    /// leaving that as our own monitor would make the engine capture its own
    /// output and produce silence.
    previous_source: Option<String>,
}

impl VirtualMic {
    /// Creates the null sink and the remap source.
    ///
    /// Stale modules from a previous crashed run are unloaded first.
    pub fn create(runner: Box<dyn CommandRunner>) -> Result<Self, Error> {
        Self::cleanup_stale(runner.as_ref());
        let previous_sink = runner
            .run("pactl", &["get-default-sink"])
            .ok()
            .map(|name| name.trim().to_string())
            .filter(|name| !name.is_empty() && name != SINK_NAME);
        let previous_source = runner
            .run("pactl", &["get-default-source"])
            .ok()
            .map(|name| name.trim().to_string())
            .filter(|name| !name.is_empty() && name != SOURCE_NAME);
        let sink = parse_module_id(&runner.run(
            "pactl",
            &[
                "load-module",
                "module-null-sink",
                &format!("sink_name={SINK_NAME}"),
                &format!("sink_properties={}", quoted_description(SINK_DESCRIPTION)),
            ],
        )?)?;
        let source = match runner.run(
            "pactl",
            &[
                "load-module",
                "module-remap-source",
                &format!("master={SINK_NAME}.monitor"),
                &format!("source_name={SOURCE_NAME}"),
                &format!(
                    "source_properties={}",
                    quoted_description(SOURCE_DESCRIPTION)
                ),
            ],
        ) {
            Ok(output) => parse_module_id(&output)?,
            Err(e) => {
                // Do not leak the sink module if the source cannot be created.
                let _ = runner.run("pactl", &["unload-module", &sink.to_string()]);
                return Err(e);
            }
        };
        let _ = fs::write(
            state_file(),
            format!(
                "{sink} {source}\n{}\n{}\n",
                previous_sink.as_deref().unwrap_or(""),
                previous_source.as_deref().unwrap_or("")
            ),
        );
        // Make SafiMic the default sink so the processed audio (played by the
        // engine on the default device) reaches the virtual microphone. The
        // previous defaults are restored when the mic is closed.
        let _ = runner.run("pactl", &["set-default-sink", SINK_NAME]);
        // Creating a new source can make WirePlumber pick it as the default
        // capture device. That would route the engine's own output back into
        // its input (silence/feedback) and also break other apps' mic choice.
        if let Some(source_name) = previous_source.as_deref() {
            let _ = runner.run("pactl", &["set-default-source", source_name]);
        }
        Ok(Self {
            runner,
            sink_module: sink,
            source_module: source,
            previous_sink,
            previous_source,
        })
    }

    fn cleanup_stale(runner: &dyn CommandRunner) {
        let path = state_file();
        if let Ok(contents) = fs::read_to_string(&path) {
            let mut lines = contents.lines();
            if let Some(ids) = lines.next() {
                for id in ids.split_whitespace() {
                    let _ = runner.run("pactl", &["unload-module", id]);
                }
            }
            if let Some(previous) = lines.next() {
                let previous = previous.trim();
                if !previous.is_empty() {
                    let _ = runner.run("pactl", &["set-default-sink", previous]);
                }
            }
            if let Some(previous_source) = lines.next() {
                let previous_source = previous_source.trim();
                if !previous_source.is_empty() {
                    let _ = runner.run("pactl", &["set-default-source", previous_source]);
                }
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
        if let Some(previous) = self.previous_sink.take() {
            let _ = self.runner.run("pactl", &["set-default-sink", &previous]);
        }
        if let Some(previous) = self.previous_source.take() {
            let _ = self.runner.run("pactl", &["set-default-source", &previous]);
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
            if args.first() == Some(&"get-default-sink") {
                return Ok("alsa_output.pci-0000_00_1f.3.analog-stereo\n".to_string());
            }
            if args.first() == Some(&"get-default-source") {
                return Ok("alsa_input.usb-mic\n".to_string());
            }
            if args.first() == Some(&"info") {
                return Ok("Server Name: PulseAudio (on PipeWire 1.0)\n".to_string());
            }
            match *args {
                ["list", "short", "modules", ..] => {
                    return Ok("20\tmodule-protocol-pulse\tPipeWire\n".to_string())
                }
                ["list", "short", "sources", ..] => {
                    return Ok(
                        "1\tSafiMic_Microphone\tmodule-remap-source\tfloat32le 1ch\n".to_string(),
                    )
                }
                ["list", "short", "sinks", ..] => {
                    return Ok("0\tSafiMic\tPipeWire\tfloat32le 2ch\n".to_string())
                }
                _ => {}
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
        let sink_call = calls
            .iter()
            .position(|c| c.contains("module-null-sink"))
            .expect("sink module loaded");
        let source_call = calls
            .iter()
            .position(|c| c.contains("module-remap-source"))
            .expect("source module loaded");
        assert!(sink_call < source_call);
        assert!(calls[sink_call].contains("sink_name=SafiMic"));
        assert!(calls[source_call].contains("master=SafiMic.monitor"));
        // Description must keep spaces (quoted) so apps show a friendly name.
        assert!(
            calls[source_call].contains("device.description='SafiMic Microphone'"),
            "source description not quoted: {}",
            calls[source_call]
        );
        assert!(calls.contains(&"pactl set-default-sink SafiMic".to_string()));
        // Creating the source can steal the default source; it must be restored.
        assert!(calls.contains(&"pactl set-default-source alsa_input.usb-mic".to_string()));
        assert!(calls.contains(
            &"pactl set-default-sink alsa_output.pci-0000_00_1f.3.analog-stereo".to_string()
        ));
        let unload2 = calls
            .iter()
            .rposition(|c| c == "pactl unload-module 2")
            .unwrap();
        let unload1 = calls
            .iter()
            .rposition(|c| c == "pactl unload-module 1")
            .unwrap();
        let restore_sink = calls
            .iter()
            .rposition(|c| c == "pactl set-default-sink alsa_output.pci-0000_00_1f.3.analog-stereo")
            .unwrap();
        let restore_source = calls
            .iter()
            .rposition(|c| c == "pactl set-default-source alsa_input.usb-mic")
            .unwrap();
        assert!(unload2 < unload1);
        assert!(unload1 < restore_sink);
        assert!(restore_sink < restore_source);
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
        fs::write(&path, "41 42\nalsa_output.stale\nalsa_input.stale\n").unwrap();
        let (runner, calls) = mock(None);
        let _mic = VirtualMic::create(runner).unwrap();
        let calls = calls.lock().unwrap();
        assert_eq!(calls[0], "pactl unload-module 41");
        assert_eq!(calls[1], "pactl unload-module 42");
        assert_eq!(calls[2], "pactl set-default-sink alsa_output.stale");
        assert_eq!(calls[3], "pactl set-default-source alsa_input.stale");
        drop(calls);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn stale_modules_old_format_is_compatible() {
        // Older versions wrote only sink/source ids + previous sink.
        let path = state_file();
        fs::write(&path, "41 42\nalsa_output.stale\n").unwrap();
        let (runner, calls) = mock(None);
        let _mic = VirtualMic::create(runner).unwrap();
        let calls = calls.lock().unwrap();
        assert_eq!(calls[0], "pactl unload-module 41");
        assert_eq!(calls[1], "pactl unload-module 42");
        assert_eq!(calls[2], "pactl set-default-sink alsa_output.stale");
        drop(calls);
        let _ = fs::remove_file(path);
    }

    #[test]
    #[cfg(unix)]
    fn shell_runner_kills_a_hanging_command() {
        let runner = ShellRunner {
            timeout: Duration::from_millis(200),
        };
        let started = Instant::now();
        let result = runner.run("sleep", &["10"]);
        assert!(result.is_err());
        assert!(started.elapsed() < Duration::from_secs(3));
        // And a normal command still works.
        assert_eq!(runner.run("echo", &["ok"]).unwrap().trim(), "ok");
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
