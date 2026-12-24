//! Virtual audio driver detection (used by the Windows wizard).
//!
//! The matching is pure string work, so it is compiled and tested on every
//! platform; only the device names come from the host. We never write or sign a
//! kernel driver. The wizard detects a user-installed, signed virtual audio
//! driver and routes the processed audio into its virtual speaker; applications
//! then record from its virtual microphone:
//!
//! - primary: [Virtual Audio Driver](https://github.com/VirtualDrivers/Virtual-Audio-Driver) (MIT, signed)
//! - fallback: VB-CABLE, installed by the user from the official site (never bundled)
//!
//! Detection is pure string matching over the device names, so it is unit-tested
//! on Linux with typical device lists and confirmed on real hardware by MT-14.

/// Which virtual audio driver a device belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriverKind {
    /// VirtualDrivers/Virtual-Audio-Driver (MIT, signed).
    VirtualAudioDriver,
    /// VB-Audio Virtual Cable.
    VbCable,
    /// Voicemeeter (a virtual mixer with the same cable endpoints).
    Voicemeeter,
    /// Any other virtual audio endpoints (Virtual Audio Cable "Line 1",
    /// SteelSeries Sonar, generic virtual microphones/speakers).
    GenericVirtual,
}

impl DriverKind {
    /// Human-readable driver name.
    pub fn label(self) -> &'static str {
        match self {
            Self::VirtualAudioDriver => "Virtual Audio Driver",
            Self::VbCable => "VB-CABLE",
            Self::Voicemeeter => "Voicemeeter",
            Self::GenericVirtual => "Virtual audio device",
        }
    }

    /// Where the user gets the driver, and what to do after installing it.
    pub fn setup_hint(self) -> &'static str {
        match self {
            Self::VirtualAudioDriver => {
                "Install Virtual Audio Driver from https://github.com/VirtualDrivers/Virtual-Audio-Driver \
                 (signed, MIT), reboot, restart SafiMic, then select the Virtual Audio Driver \
                 speaker as SafiMic's output device."
            }
            Self::VbCable => {
                "Install VB-CABLE from https://vb-audio.com/Cable/ (official site only), reboot, \
                 then restart SafiMic."
            }
            Self::Voicemeeter => {
                "Voicemeeter is already installed; select its virtual input as SafiMic's output."
            }
            Self::GenericVirtual => {
                "A virtual audio device is installed; select its speaker/line playback as \
                 SafiMic's output device and apps will record from its microphone."
            }
        }
    }
}

/// A detected virtual device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VirtualDevice {
    /// Full device name as reported by the audio host.
    pub name: String,
    /// Driver family.
    pub kind: DriverKind,
}

/// Classifies a device name, case-insensitively.
pub fn classify(name: &str) -> Option<DriverKind> {
    let lower = name.to_lowercase();
    if lower.contains("virtual audio driver") || lower.contains("virtual speakers") {
        Some(DriverKind::VirtualAudioDriver)
    } else if lower.contains("vb-audio virtual cable")
        || lower.contains("cable input")
        || lower.contains("cable output")
    {
        Some(DriverKind::VbCable)
    } else if lower.contains("voicemeeter") {
        Some(DriverKind::Voicemeeter)
    } else if lower.contains("virtual audio cable")
        || lower.contains("steelseries sonar")
        || lower.contains("virtual microphone")
        || (lower.contains("line") && lower.contains("virtual"))
    {
        // Virtual Audio Cable ("Line 1 (Virtual Audio Cable)"), SteelSeries
        // Sonar ("SteelSeries Sonar - AUX") and generic virtual endpoints.
        Some(DriverKind::GenericVirtual)
    } else {
        None
    }
}

/// First virtual device of `devices`, if any.
pub fn find(devices: &[String]) -> Option<VirtualDevice> {
    devices.iter().find_map(|name| {
        classify(name).map(|kind| VirtualDevice {
            name: name.clone(),
            kind,
        })
    })
}

/// The playback device SafiMic renders into, given the host's output devices.
pub fn find_playback(outputs: &[String]) -> Option<VirtualDevice> {
    find(outputs)
}

/// The recording device applications should select, given the host's input devices.
pub fn find_recording(inputs: &[String]) -> Option<VirtualDevice> {
    find(inputs)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Typical Windows endpoint names. They must be confirmed on a real machine
    // (MT-14); the matcher only relies on the driver-name substrings.
    fn vb_cable() -> Vec<String> {
        vec![
            "Speakers (Realtek(R) Audio)".to_string(),
            "CABLE Input (VB-Audio Virtual Cable)".to_string(),
            "Microphone (Realtek(R) Audio)".to_string(),
        ]
    }

    #[test]
    fn classifies_known_drivers() {
        assert_eq!(
            classify("CABLE Input (VB-Audio Virtual Cable)"),
            Some(DriverKind::VbCable)
        );
        assert_eq!(
            classify("Virtual Audio Driver"),
            Some(DriverKind::VirtualAudioDriver)
        );
        assert_eq!(classify("Voicemeeter Input"), Some(DriverKind::Voicemeeter));
        assert_eq!(
            classify("Line 1 (Virtual Audio Cable)"),
            Some(DriverKind::GenericVirtual)
        );
        assert_eq!(
            classify("SteelSeries Sonar - AUX"),
            Some(DriverKind::GenericVirtual)
        );
        assert_eq!(classify("Speakers (Realtek(R) Audio)"), None);
        assert_eq!(classify("Line In (Realtek(R) Audio)"), None);
    }

    #[test]
    fn finds_the_virtual_playback_endpoint() {
        let device = find_playback(&vb_cable()).expect("virtual cable");
        assert_eq!(device.kind, DriverKind::VbCable);
        assert!(device.name.starts_with("CABLE Input"));
        assert!(find_playback(&["Speakers (Realtek(R) Audio)".to_string()]).is_none());
    }

    #[test]
    fn finds_the_virtual_recording_endpoint() {
        let inputs = vec![
            "Microphone (Realtek(R) Audio)".to_string(),
            "CABLE Output (VB-Audio Virtual Cable)".to_string(),
        ];
        let device = find_recording(&inputs).expect("virtual cable");
        assert!(device.name.starts_with("CABLE Output"));
    }

    #[test]
    fn every_driver_has_a_hint() {
        for kind in [
            DriverKind::VirtualAudioDriver,
            DriverKind::VbCable,
            DriverKind::Voicemeeter,
            DriverKind::GenericVirtual,
        ] {
            assert!(!kind.label().is_empty());
            assert!(!kind.setup_hint().is_empty());
        }
    }
}
