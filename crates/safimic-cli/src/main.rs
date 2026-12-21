//! SafiMic command-line engine.

use safimic_core::{BLOCK_SIZE, SAMPLE_RATE};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--version") | Some("-V") => {
            println!("safimic-cli {}", env!("CARGO_PKG_VERSION"));
        }
        Some("--help") | Some("-h") | None => {
            println!(
                "safimic-cli {}\n\nusage:\n  safimic-cli --version\n\nDSP runs at {} Hz in blocks of {} samples.",
                env!("CARGO_PKG_VERSION"),
                SAMPLE_RATE,
                BLOCK_SIZE
            );
        }
        Some(other) => {
            eprintln!("unknown command: {other}");
            std::process::exit(2);
        }
    }
}
