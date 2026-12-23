//! QR rendering for the pairing code.
//!
//! The desktop UI is HTML, so the code is rendered as inline SVG.

use qrcode::render::svg;
use qrcode::QrCode;

/// Renders `text` as an SVG QR code with a quiet zone.
pub fn qr_svg(text: &str) -> Result<String, String> {
    let code = QrCode::new(text.as_bytes()).map_err(|e| format!("QR code: {e}"))?;
    Ok(code
        .render::<svg::Color>()
        .min_dimensions(220, 220)
        .quiet_zone(true)
        .dark_color(svg::Color("#111111"))
        .light_color(svg::Color("#ffffff"))
        .build())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_svg() {
        let svg = qr_svg("safimic://pair?v=1&host=192.168.1.2&port=47820").unwrap();
        assert!(svg.contains("<svg"));
        assert!(svg.contains("</svg>"));
    }

    #[test]
    fn long_pairing_codes_fit() {
        let uri = format!(
            "safimic://pair?v=1&host=192.168.100.200&port=47820&fp={}&token={}&name=Yassin%20PC",
            "ab".repeat(32),
            "A".repeat(43)
        );
        assert!(qr_svg(&uri).is_ok());
    }
}
