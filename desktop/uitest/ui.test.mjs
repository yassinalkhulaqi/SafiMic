// UI tests for the SafiMic desktop frontend.
//
// They run against the static UI with a mocked Tauri bridge, so no desktop app
// or audio device is needed: `npm install && npm test` in desktop/ui.
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { expect, test } from "@playwright/test";

// A real QR code (rendered by the qrcode Python package) of a demo pairing
// URI, so the screenshot test shows a scannable code instead of a blank box.
const DEMO_QR = readFileSync(new URL("./test-qr.svg", import.meta.url), "utf8");

const CONFIG = {
  preset: "meeting",
  strength: 50,
  highpass: { enabled: true, cutoff_hz: 80 },
  denoise: { enabled: true, engine: "deep-filter-net", attenuation_db: 100 },
  dereverb: { enabled: false, amount: 0.5 },
  gate: { enabled: true, threshold_db: -48, open_threshold_db: -42, attack_ms: 2, release_ms: 120 },
  eq: { enabled: true, preset: "voice" },
  deesser: { enabled: false, threshold_db: -32, frequency_hz: 6500 },
  compressor: { enabled: true, threshold_db: -24, ratio: 2, attack_ms: 8, release_ms: 120, makeup_db: 2 },
  agc: { enabled: true, target_db: -18, max_gain_db: 6 },
  limiter: { enabled: true, ceiling_db: -1 },
};

async function mockBridge(page, { firstRun = false, failStart = false } = {}) {
  await page.addInitScript(
    ({ config, firstRun, failStart, demoQr }) => {
      window.__running = false;
      window.__saved = [];
      window.__TAURI__ = {
        core: {
          invoke: async (cmd, args = {}) => {
            switch (cmd) {
              case "get_settings":
                return {
                  config,
                  input_device: null,
                  output_device: null,
                  language: "en",
                  theme: "dark",
                  virtual_mic: true,
                  first_run_done: !firstRun,
                  source: "mic",
                  phone_port: 47820,
                  phone_usb: false,
                  phone_host: "",
                };
              case "list_devices":
                return { inputs: ["Mic A"], outputs: ["Speakers"] };
              case "virtual_mic_info":
                return { available: true, created: false, name: "SafiMic Microphone", detail: "", platform: "linux" };
              case "engine_status":
                return { running: window.__running, stats: {}, in_peak: 0.2, out_peak: 0.1, mode: 0 };
              case "start_engine":
                if (failStart) throw "no default input device";
                window.__running = true;
                return null;
              case "stop_engine":
                window.__running = false;
                return null;
              case "save_settings":
                window.__saved.push(args.settings);
                return null;
              case "apply_preset":
                return { ...config, preset: args.preset };
              case "set_strength":
                return { ...config, strength: args.value };
              case "set_stage":
                return config;
              case "phone_start":
              case "phone_new_pairing":
              case "phone_info":
                return {
                  running: true,
                  port: 47820,
                  usb: !!args.usbMode,
                  connected: false,
                  client: null,
                  address: null,
                  buffered_ms: 0,
                  stats: {},
                  qr_svg: demoQr,
                  uri: "safimic://pair?v=1&host=1.2.3.4&port=47820",
                  detail: "Wi-Fi mode.",
                  adb_available: true,
                  adb_devices: [],
                };
              case "phone_addresses":
                return ["192.168.1.10", "10.0.0.5"];
              case "phone_stop":
                return {
                  running: false,
                  port: 47820,
                  usb: false,
                  connected: false,
                  client: null,
                  address: null,
                  buffered_ms: 0,
                  stats: {},
                  qr_svg: "",
                  uri: "",
                  detail: "",
                  adb_available: true,
                  adb_devices: [],
                };
              default:
                return null;
            }
          },
        },
        event: { listen: async () => () => {} },
      };
    },
    { config: CONFIG, firstRun, failStart, demoQr: DEMO_QR }
  );
}

test.beforeEach(async ({ page }) => {
  await page.goto("/index.html");
});

// Run with SAFIMIC_SHOTS=1 to regenerate the README screenshot of the phone
// panel (the other screenshots are captured the same way).
async function shot(page, name) {
  if (!process.env.SAFIMIC_SHOTS) return;
  const path = fileURLToPath(new URL(`../../docs/screenshots/${name}.png`, import.meta.url));
  await page.screenshot({ path, fullPage: true });
}

test("power button starts and stops the engine", async ({ page }) => {
  await mockBridge(page);
  await page.reload();
  await expect(page.locator("#power-label")).toHaveText("Off");
  await page.click("#power");
  await expect(page.locator("#power-label")).toHaveText("On");
  await expect(page.locator("#power")).toHaveAttribute("aria-pressed", "true");
  await page.click("#power");
  await expect(page.locator("#power-label")).toHaveText("Off");
});

test("preset chips switch the active preset", async ({ page }) => {
  await mockBridge(page);
  await page.reload();
  await expect(page.locator('[data-preset="meeting"]')).toHaveClass(/active/);
  await page.click('[data-preset="gaming"]');
  await expect(page.locator('[data-preset="gaming"]')).toHaveClass(/active/);
  await expect(page.locator('[data-preset="meeting"]')).not.toHaveClass(/active/);
});

test("language toggle switches to Arabic and RTL", async ({ page }) => {
  await mockBridge(page);
  await page.reload();
  await page.click("#lang-toggle");
  await expect(page.locator("html")).toHaveAttribute("dir", "rtl");
  await expect(page.locator("#power-label")).toHaveText("متوقف");
});

test("theme toggle switches to the light theme", async ({ page }) => {
  await mockBridge(page);
  await page.reload();
  await page.click("#theme-toggle");
  await expect(page.locator("html")).toHaveAttribute("data-theme", "light");
});

test("technical engine errors are shown in plain language", async ({ page }) => {
  await mockBridge(page, { failStart: true });
  await page.reload();
  await page.click("#power");
  await expect(page.locator("#status-line")).toContainText("No microphone found");
});

test("first run opens the wizard", async ({ page }) => {
  await mockBridge(page, { firstRun: true });
  await page.reload();
  await expect(page.locator("#wizard")).toBeVisible();
  await page.click("#wizard-next");
  await expect(page.locator('[data-step="1"]')).toBeVisible();
  await page.click("#wizard-back");
  await expect(page.locator('[data-step="0"]')).toBeVisible();
});

test("phone source shows the pairing QR code", async ({ page }) => {
  await mockBridge(page);
  await page.reload();
  await expect(page.locator("#phone-panel")).toBeHidden();
  await page.click("#source-phone");
  await expect(page.locator("#phone-panel")).toBeVisible();
  await expect(page.locator("#phone-qr svg")).toBeVisible();
  await expect(page.locator("#phone-state")).toHaveText("Waiting for the phone");
  await expect(page.locator("#phone-host option")).toHaveCount(2);
  await expect(page.locator("#phone-host")).toHaveValue("192.168.1.10");
  await shot(page, "phone-pairing");
  await page.click("#source-mic");
  await expect(page.locator("#phone-panel")).toBeHidden();
});

test("USB mode switches the transport", async ({ page }) => {
  await mockBridge(page);
  await page.reload();
  await page.click("#source-phone");
  await expect(page.locator("#phone-usb")).toHaveText("USB cable");
  await page.click("#phone-usb");
  await expect(page.locator("#phone-usb")).toHaveText("Wi-Fi");
});
