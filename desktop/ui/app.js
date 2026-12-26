// SafiMic desktop UI.
// Talks to the Rust backend through Tauri commands (window.__TAURI__.core.invoke).

const invoke = window.__TAURI__.core.invoke;

const I18N = {
  en: {
    input: "Input",
    output: "Output",
    source: "Source",
    sourceMic: "Microphone",
    sourcePhone: "Phone",
    phoneHint: "Open the SafiMic app on your phone, tap \"Scan QR code\" and point it at this code.",
    phoneHost: "Computer address",
    phoneUsb: "USB cable",
    phoneWifi: "Wi-Fi",
    phoneNewCode: "New code",
    phoneShowLink: "Show pairing link",
    phoneWaiting: "Waiting for the phone",
    phoneOnline: "Phone connected",
    phoneOff: "Link off",
    phoneAdbMissing: "adb is not installed on this computer.",
    listen: "Before / after",
    microphone: "Microphone",
    outputDevice: "Output",
    strength: "Strength",
    virtualMic: "Virtual microphone",
    setup: "Setup",
    advanced: "Advanced",
    ready: "Ready",
    off: "Off",
    on: "On",
    starting: "Starting...",
    running: "Running",
    stopped: "Stopped",
    error: "Error",
    "preset.meeting": "Meeting",
    "preset.gaming": "Gaming",
    "preset.podcast": "Podcast",
    "preset.noisyRoom": "Noisy room",
    "stage.highpass": "High-pass",
    "stage.denoise": "Denoise",
    "stage.dereverb": "De-reverb",
    "stage.gate": "Gate",
    "stage.eq": "Equalizer",
    "stage.deesser": "De-esser",
    "stage.compressor": "Compressor",
    "stage.agc": "Auto gain",
    "stage.limiter": "Limiter",
    "vmic.ok": "Ready",
    "vmic.check": "Check setup",
    "vmic.created": "Created",
    "wizard.devicesTitle": "Choose your audio devices",
    "wizard.devicesBody": "Pick the microphone you speak into and where SafiMic should send the cleaned audio.",
    "wizard.vmicTitle": "Virtual microphone",
    "wizard.vmicBody": "Apps like Discord, Zoom and OBS will record from the SafiMic virtual microphone.",
    "wizard.vmicLinux": "SafiMic creates it automatically with PipeWire when you turn the app on.",
    "wizard.vmicWindows": "Install a signed virtual audio driver, then restart SafiMic. SafiMic never bundles it.",
    "wizard.testTitle": "Test it",
    "wizard.testBody": "Speak - the input meter should move, and the output meter only when SafiMic is on.",
    "wizard.skip": "Skip",
    "wizard.back": "Back",
    "wizard.next": "Next",
    "wizard.finish": "Finish",
    "lang": "العربية",
  },
  ar: {
    input: "الإدخال",
    output: "الإخراج",
    source: "المصدر",
    sourceMic: "الميكروفون",
    sourcePhone: "الهاتف",
    phoneHint: "افتح تطبيق SafiMic على هاتفك، اضغط \"مسح رمز QR\" ووجّه الكاميرا نحو هذا الرمز.",
    phoneHost: "عنوان الحاسوب",
    phoneUsb: "كابل USB",
    phoneWifi: "واي فاي",
    phoneNewCode: "رمز جديد",
    phoneShowLink: "إظهار رابط الاقتران",
    phoneWaiting: "في انتظار الهاتف",
    phoneOnline: "الهاتف متصل",
    phoneOff: "الرابط متوقف",
    phoneAdbMissing: "adb غير مثبّت على هذا الحاسوب.",
    listen: "قبل / بعد",
    microphone: "الميكروفون",
    outputDevice: "مخرج الصوت",
    strength: "قوة التنقية",
    virtualMic: "الميكروفون الافتراضي",
    setup: "الإعداد",
    advanced: "إعدادات متقدمة",
    ready: "جاهز",
    off: "متوقف",
    on: "يعمل",
    starting: "جارٍ التشغيل...",
    running: "يعمل",
    stopped: "متوقف",
    error: "خطأ",
    "preset.meeting": "اجتماع",
    "preset.gaming": "ألعاب",
    "preset.podcast": "بودكاست",
    "preset.noisyRoom": "غرفة صاخبة",
    "stage.highpass": "فلتر الترددات المنخفضة",
    "stage.denoise": "إزالة الضجيج",
    "stage.dereverb": "إزالة الصدى",
    "stage.gate": "بوابة الصوت",
    "stage.eq": "موازن الصوت",
    "stage.deesser": "مخفف الصفير",
    "stage.compressor": "ضاغط الصوت",
    "stage.agc": "التحكم التلقائي بالصوت",
    "stage.limiter": "محدد الذروة",
    "vmic.ok": "جاهز",
    "vmic.check": "تحقق من الإعداد",
    "vmic.created": "تم الإنشاء",
    "wizard.devicesTitle": "اختر أجهزة الصوت",
    "wizard.devicesBody": "اختر الميكروفون الذي تتحدث فيه والمكان الذي يُرسل إليه الصوت المنقى.",
    "wizard.vmicTitle": "الميكروفون الافتراضي",
    "wizard.vmicBody": "ستسجل تطبيقات مثل ديسكورد وZoom وOBS من ميكروفون SafiMic الافتراضي.",
    "wizard.vmicLinux": "ينشئه SafiMic تلقائيًا عبر PipeWire عند التشغيل.",
    "wizard.vmicWindows": "ثبّت برنامج تشغيل صوتي افتراضي موقّعًا ثم أعد تشغيل SafiMic. لا يضمّنه SafiMic أبدًا.",
    "wizard.testTitle": "جرّبه",
    "wizard.testBody": "تحدّث - يجب أن يتحرك مؤشر الإدخال، ومؤشر الإخراج فقط عندما يكون SafiMic قيد التشغيل.",
    "wizard.skip": "تخطٍ",
    "wizard.back": "رجوع",
    "wizard.next": "التالي",
    "wizard.finish": "إنهاء",
    checkSetup: "فحص الإعداد",
    diagTitle: "فحص الإعداد",
    diagSub: "شغّل هذه الفحوصات لمعرفة سبب عدم عمل الميكروفون.",
    runChecks: "تشغيل الفحص",
    copyDiagnostics: "نسخ التشخيص",
    openLogs: "فتح مجلد السجلات",
    close: "إغلاق",
    copied: "تم النسخ",
    "diag.audio_backend": "نظام الصوت",
    "diag.audio_server": "خادم الصوت",
    "diag.virtual_mic_source": "الميكروفون الافتراضي",
    "diag.virtual_driver": "برنامج التشغيل الافتراضي",
    "diag.output_selected": "توجيه الإخراج",
    "diag.engine": "المحرّك",
    "diag.signal": "إشارة الدخل",
    "diag.phone_link": "ربط الهاتف",
    "diag.network_port": "منفذ الشبكة",
    lang: "English",
    themeToggle: "تبديل المظهر",
    langToggle: "تبديل اللغة",
  },
};

const STAGES = [
  "highpass",
  "denoise",
  "dereverb",
  "gate",
  "eq",
  "deesser",
  "compressor",
  "agc",
  "limiter",
];

const state = {
  settings: null,
  devices: { inputs: [], outputs: [] },
  vmic: null,
  running: false,
  mode: 0,
  lang: "en",
  theme: "dark",
  busy: false,
  wizardStep: 0,
  phone: null,
  source: "mic",
  phoneTimer: 0,
};

// Maps technical backend errors to one plain sentence (EN/AR).
function friendlyError(message) {
  const text = String(message);
  const rules = [
    [/no default input device|no .*input device/i, { en: "No microphone found. Connect one and try again.", ar: "لم يُعثر على ميكروفون. وصّل واحدًا وحاول مجددًا." }],
    [/no default output device|no .*output device/i, { en: "No speakers or headphones found. Connect one and try again.", ar: "لم يُعثر على سماعة. وصّل واحدة وحاول مجددًا." }],
    [/cannot run at .* Hz|sample rate/i, { en: "This device cannot run at the required sample rate. Pick another device in Settings.", ar: "هذا الجهاز لا يعمل بمعدل العينات المطلوب. اختر جهازًا آخر من الإعدادات." }],
    [/pactl|PipeWire|PulseAudio/i, { en: "The virtual microphone is unavailable: install PipeWire (with pipewire-pulse) or run without it.", ar: "الميكروفون الافتراضي غير متاح: ثبّت PipeWire (مع pipewire-pulse) أو شغّل بدونه." }],
    [/busy|in use/i, { en: "The device is in use by another app. Close it or pick another device.", ar: "الجهاز مستخدم في تطبيق آخر. أغلقه أو اختر جهازًا آخر." }],
  ];
  for (const [pattern, message] of rules) {
    if (pattern.test(text)) return message[state.lang] || message.en;
  }
  return text;
}

function t(key) {
  return (I18N[state.lang] && I18N[state.lang][key]) || I18N.en[key] || key;
}

function applyLanguage() {
  document.documentElement.lang = state.lang;
  document.documentElement.dir = state.lang === "ar" ? "rtl" : "ltr";
  document.querySelectorAll("[data-i18n]").forEach((el) => {
    el.textContent = t(el.dataset.i18n);
  });
  document.querySelectorAll("[data-i18n-aria]").forEach((el) => {
    el.setAttribute("aria-label", t(el.dataset.i18nAria));
  });
  document.getElementById("lang-toggle").textContent = t("lang");
  document.getElementById("power-label").textContent = state.running ? t("on") : t("off");
  renderPresets();
  renderStages();
  renderSource();
}

function applyTheme() {
  document.documentElement.dataset.theme = state.theme;
}

function setStatus(text, kind = "") {
  const line = document.getElementById("status-line");
  line.textContent = text;
  line.dataset.kind = kind;
}

function fillSelect(select, values, selected) {
  select.innerHTML = "";
  const none = document.createElement("option");
  none.value = "";
  none.textContent = "Default";
  select.appendChild(none);
  for (const value of values) {
    const option = document.createElement("option");
    option.value = value;
    option.textContent = value;
    if (value === selected) option.selected = true;
    select.appendChild(option);
  }
}

function renderDevices() {
  fillSelect(document.getElementById("input-device"), state.devices.inputs, state.settings.input_device);
  fillSelect(document.getElementById("output-device"), state.devices.outputs, state.settings.output_device);
  fillSelect(document.getElementById("wizard-input"), state.devices.inputs, state.settings.input_device);
  fillSelect(document.getElementById("wizard-output"), state.devices.outputs, state.settings.output_device);
}

function renderPresets() {
  document.querySelectorAll("#presets .chip").forEach((chip) => {
    chip.classList.toggle("active", chip.dataset.preset === state.settings.config.preset);
  });
}

function renderStages() {
  const host = document.getElementById("stages");
  host.innerHTML = "";
  for (const name of STAGES) {
    const entry = state.settings.config[name];
    if (!entry) continue;
    const label = document.createElement("label");
    label.className = "stage";
    const text = document.createElement("span");
    text.textContent = t(`stage.${name}`);
    const input = document.createElement("input");
    input.type = "checkbox";
    input.checked = entry.enabled;
    input.addEventListener("change", () => setStage(name, input.checked));
    label.append(text, input);
    host.appendChild(label);
  }
}

function renderPower() {
  const power = document.getElementById("power");
  power.setAttribute("aria-pressed", String(state.running));
  document.getElementById("power-label").textContent = state.running ? t("on") : t("off");
}

function renderVirtualMic() {
  const chip = document.getElementById("vmic-status");
  const name = document.getElementById("vmic-name");
  if (!state.vmic || !state.vmic.available) {
    chip.textContent = t("vmic.check");
    chip.className = "chip status warn";
    if (state.vmic) name.textContent = state.vmic.name;
    return;
  }
  chip.textContent = state.vmic.created ? t("vmic.created") : t("vmic.ok");
  chip.className = "chip status ok";
  name.textContent = state.vmic.name;
}

async function refreshVirtualMic() {
  try {
    state.vmic = await invoke("virtual_mic_info");
  } catch (err) {
    state.vmic = { available: false, name: "SafiMic Microphone", detail: String(err) };
  }
  renderVirtualMic();
}

function meter(element, peak) {
  const db = 20 * Math.log10(Math.max(peak, 1e-6));
  const percent = Math.max(0, Math.min(100, ((db + 60) / 60) * 100));
  element.style.width = `${percent}%`;
}

async function poll() {
  if (state.running) {
    try {
      const status = await invoke("engine_status");
      meter(document.getElementById("in-meter"), status.in_peak);
      meter(document.getElementById("out-meter"), status.out_peak);
      meter(document.getElementById("wizard-in-meter"), status.in_peak);
      meter(document.getElementById("wizard-out-meter"), status.out_peak);
      state.running = status.running;
      state.mode = status.mode;
      renderPower();
    } catch (err) {
      setStatus(String(err), "error");
    }
  }
  window.setTimeout(poll, 120);
}

async function saveSettings() {
  await invoke("save_settings", { settings: state.settings });
}

async function restartIfRunning() {
  if (!state.running) return;
  await invoke("restart_engine", { settings: state.settings });
}

async function togglePower() {
  if (state.busy) return;
  state.busy = true;
  try {
    if (state.running) {
      await invoke("stop_engine");
      state.running = false;
      setStatus(t("stopped"));
    } else {
      setStatus(t("starting"));
      await invoke("start_engine", { settings: state.settings });
      state.running = true;
      setStatus(t("running"));
    }
    renderPower();
    await refreshVirtualMic();
  } catch (err) {
    setStatus(friendlyError(err), "error");
  } finally {
    state.busy = false;
  }
}

async function toggleAB() {
  state.mode = state.mode === 0 ? 2 : 0;
  document.getElementById("ab").setAttribute("aria-pressed", String(state.mode !== 0));
  try {
    await invoke("set_monitor_mode", { mode: state.mode });
  } catch (err) {
    setStatus(String(err), "error");
  }
}

async function applyPreset(name) {
  try {
    state.settings.config = await invoke("apply_preset", { preset: name });
    renderPresets();
    renderStages();
    document.getElementById("strength").value = state.settings.config.strength;
    document.getElementById("strength-value").textContent = state.settings.config.strength;
    await saveSettings();
    await restartIfRunning();
  } catch (err) {
    setStatus(String(err), "error");
  }
}

async function setStage(name, enabled) {
  try {
    state.settings.config = await invoke("set_stage", { name, enabled });
    await saveSettings();
    await restartIfRunning();
  } catch (err) {
    setStatus(String(err), "error");
  }
}

async function setStrength(value) {
  document.getElementById("strength-value").textContent = value;
  state.settings.config = await invoke("set_strength", { value: Number(value) });
  await saveSettings();
}

async function onDeviceChange() {
  state.settings.input_device = document.getElementById("input-device").value || null;
  state.settings.output_device = document.getElementById("output-device").value || null;
  await saveSettings();
  await restartIfRunning();
}

function openWizard() {
  state.wizardStep = 0;
  showWizardStep();
  document.getElementById("wizard").showModal();
}

function showWizardStep() {
  document.querySelectorAll(".wizard-step").forEach((step) => {
    step.hidden = Number(step.dataset.step) !== state.wizardStep;
  });
  document.querySelectorAll(".wizard-dots .dot").forEach((dot, index) => {
    dot.classList.toggle("active", index === state.wizardStep);
  });
  document.getElementById("wizard-back").disabled = state.wizardStep === 0;
  document.getElementById("wizard-next").textContent =
    state.wizardStep === 2 ? t("wizard.finish") : t("wizard.next");
  const body = document.getElementById("wizard-vmic-body");
  const hint = document.getElementById("wizard-vmic-hint");
  if (state.wizardStep === 1) {
    body.textContent = t("wizard.vmicBody");
    const isWindows = (state.vmic && state.vmic.platform === "windows") || /windows/i.test(navigator.userAgent);
    hint.textContent = isWindows ? t("wizard.vmicWindows") : t("wizard.vmicLinux");
    if (state.vmic && state.vmic.detail) hint.textContent += `\n${state.vmic.detail}`;
  }
  if (state.wizardStep === 2 && !state.running) {
    togglePower();
  }
}

async function wizardNext() {
  if (state.wizardStep < 2) {
    state.wizardStep += 1;
    showWizardStep();
    return;
  }
  state.settings.first_run_done = true;
  await saveSettings();
  document.getElementById("wizard").close();
}


function renderSource() {
  const phone = state.source === "phone";
  document.getElementById("source-mic").classList.toggle("active", !phone);
  document.getElementById("source-phone").classList.toggle("active", phone);
  document.getElementById("mic-panel").hidden = phone;
  document.getElementById("phone-panel").hidden = !phone;
}

async function refreshPhoneHosts() {
  if (state.phoneHostsLoaded) return;
  state.phoneHostsLoaded = true;
  const select = document.getElementById("phone-host");
  if (!select) return;
  let addresses = [];
  try {
    addresses = (await invoke("phone_addresses")) || [];
  } catch (err) {
    addresses = [];
  }
  const options = addresses.length ? addresses : [""];
  select.replaceChildren(
    ...options.map((addr) => {
      const opt = document.createElement("option");
      opt.value = addr;
      opt.textContent = addr || "127.0.0.1";
      return opt;
    })
  );
  const wanted = state.settings.phone_host || "";
  select.value = options.includes(wanted) ? wanted : options[0];
}

async function changePhoneHost() {
  const select = document.getElementById("phone-host");
  state.settings.phone_host = select ? select.value : "";
  await saveSettings();
  if (state.source === "phone") {
    try {
      renderPhone(await invoke("phone_start", { usbMode: !!state.settings.phone_usb }));
      await restartIfRunning();
    } catch (err) {
      setStatus(friendlyError(err), "error");
    }
  }
}

function renderPhone(info) {
  if (!info) return;
  state.phone = info;
  const chip = document.getElementById("phone-state");
  if (!info.running) {
    chip.textContent = t("phoneOff");
    chip.className = "chip status warn";
  } else if (info.connected) {
    chip.textContent = t("phoneOnline");
    chip.className = "chip status ok";
  } else {
    chip.textContent = t("phoneWaiting");
    chip.className = "chip status warn";
  }
  document.getElementById("phone-clients").textContent = info.client
    ? `${info.client}${info.address ? " · " + info.address : ""}`
    : "";
  document.getElementById("phone-qr").innerHTML = info.qr_svg || "";
  document.getElementById("phone-uri").textContent = info.uri || "";
  document.getElementById("phone-detail").textContent = info.detail || "";
  document.getElementById("phone-usb").textContent = info.usb ? t("phoneWifi") : t("phoneUsb");
  if (info.running) refreshPhoneHosts();
}

async function selectSource(source) {
  if (state.source === source) return;
  state.source = source;
  state.settings.source = source;
  renderSource();
  await saveSettings();
  try {
    if (source === "phone") {
      renderPhone(await invoke("phone_start", { usbMode: state.settings.phone_usb }));
    } else {
      renderPhone(await invoke("phone_stop"));
    }
  } catch (err) {
    setStatus(friendlyError(err), "error");
  }
  await restartIfRunning();
}

async function togglePhoneUsb() {
  state.settings.phone_usb = !(state.phone && state.phone.usb);
  try {
    renderPhone(await invoke("phone_start", { usbMode: state.settings.phone_usb }));
    await saveSettings();
    await restartIfRunning();
  } catch (err) {
    setStatus(friendlyError(err), "error");
  }
}

async function newPairing() {
  try {
    renderPhone(await invoke("phone_new_pairing"));
    // The new pairing restarts the link server, so a running engine must be
    // restarted too or it would keep reading from the old server's buffer.
    await restartIfRunning();
  } catch (err) {
    setStatus(friendlyError(err), "error");
  }
}

async function pollPhone() {
  if (state.source === "phone") {
    try {
      renderPhone(await invoke("phone_info"));
    } catch (err) {
      // The panel keeps its last state; the status line shows the error.
    }
  }
  window.setTimeout(pollPhone, 1000);
}

let lastDiagText = "";

function renderDiagnostics(report) {
  const box = document.getElementById("diag-results");
  box.innerHTML = "";
  const checks = (report && report.checks) || [];
  lastDiagText = (report && report.text) || "";
  for (const c of checks) {
    const row = document.createElement("div");
    row.className = "diag-row " + (c.ok ? "ok" : "fail");
    const head = document.createElement("div");
    head.className = "diag-head";
    const badge = document.createElement("span");
    badge.className = "diag-badge " + (c.ok ? "ok" : "fail");
    badge.textContent = c.ok ? "OK" : "!";
    const name = document.createElement("span");
    name.textContent = t("diag." + c.id) || c.id;
    head.appendChild(badge);
    head.appendChild(name);
    const detail = document.createElement("div");
    detail.className = "diag-detail";
    detail.textContent = c.detail || "";
    row.appendChild(head);
    row.appendChild(detail);
    if (!c.ok && c.fix) {
      const fix = document.createElement("div");
      fix.className = "diag-fix";
      fix.textContent = c.fix;
      row.appendChild(fix);
    }
    box.appendChild(row);
  }
}

async function runDiagnostics() {
  const box = document.getElementById("diag-results");
  box.innerHTML = "<div class='muted'>...</div>";
  try {
    const report = await invoke("diagnostics_report");
    renderDiagnostics(report);
  } catch (err) {
    box.innerHTML = "";
    const row = document.createElement("div");
    row.className = "diag-row fail";
    row.textContent = friendlyError(err);
    box.appendChild(row);
  }
}

function registerEvents() {
  document.getElementById("power").addEventListener("click", togglePower);
  document.getElementById("ab").addEventListener("click", toggleAB);
  document.getElementById("theme-toggle").addEventListener("click", () => {
    state.theme = state.theme === "dark" ? "light" : "dark";
    applyTheme();
    state.settings.theme = state.theme;
    saveSettings();
  });
  document.getElementById("lang-toggle").addEventListener("click", () => {
    state.lang = state.lang === "en" ? "ar" : "en";
    state.settings.language = state.lang;
    applyLanguage();
    saveSettings();
  });
  document.querySelectorAll("#presets .chip").forEach((chip) => {
    chip.addEventListener("click", () => applyPreset(chip.dataset.preset));
  });
  document.getElementById("strength").addEventListener("input", (event) => {
    document.getElementById("strength-value").textContent = event.target.value;
  });
  document.getElementById("strength").addEventListener("change", (event) => setStrength(event.target.value));
  document.getElementById("input-device").addEventListener("change", onDeviceChange);
  document.getElementById("source-mic").addEventListener("click", () => selectSource("mic"));
  document.getElementById("source-phone").addEventListener("click", () => selectSource("phone"));
  document.getElementById("phone-usb").addEventListener("click", togglePhoneUsb);
  document.getElementById("phone-new").addEventListener("click", newPairing);
  document.getElementById("phone-host").addEventListener("change", changePhoneHost);
  document.getElementById("output-device").addEventListener("change", onDeviceChange);
  document.getElementById("wizard-open").addEventListener("click", openWizard);
  document.getElementById("wizard-next").addEventListener("click", wizardNext);
  document.getElementById("wizard-back").addEventListener("click", () => {
    if (state.wizardStep > 0) {
      state.wizardStep -= 1;
      showWizardStep();
    }
  });
  document.getElementById("wizard-cancel").addEventListener("click", () =>
    document.getElementById("wizard").close()
  );
  document.getElementById("diag-open").addEventListener("click", async () => {
    document.getElementById("diag").showModal();
    await runDiagnostics();
  });
  document.getElementById("diag-run").addEventListener("click", runDiagnostics);
  document.getElementById("diag-close").addEventListener("click", () => document.getElementById("diag").close());
  document.getElementById("diag-copy").addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(lastDiagText || "");
      setStatus(t("copied"));
    } catch (_) {
      // fallback
      const ta = document.createElement("textarea");
      ta.value = lastDiagText || "";
      document.body.appendChild(ta); ta.select(); document.execCommand("copy"); ta.remove();
      setStatus(t("copied"));
    }
  });
  document.getElementById("diag-logs").addEventListener("click", async () => {
    try { await invoke("open_logs_folder"); } catch (err) { setStatus(friendlyError(err), "error"); }
  });
}

async function init() {
  try {
    state.settings = await invoke("get_settings");
    state.devices = await invoke("list_devices");
    state.vmic = await invoke("virtual_mic_info");
    state.lang = state.settings.language === "ar" ? "ar" : "en";
    state.source = state.settings.source === "phone" ? "phone" : "mic";
    state.theme = state.settings.theme === "light" ? "light" : "dark";
    document.getElementById("strength").value = state.settings.config.strength;
    document.getElementById("strength-value").textContent = state.settings.config.strength;
    applyTheme();
    applyLanguage();
    renderDevices();
    renderSource();
    renderPresets();
    renderStages();
    renderVirtualMic();
    renderPower();
    registerEvents();
    if (window.__TAURI__ && window.__TAURI__.event) {
      window.__TAURI__.event.listen("tray-toggle", () => togglePower());
      window.__TAURI__.event.listen("device-lost", (event) => {
        state.running = false;
        renderPower();
        setStatus(friendlyError(event.payload), "error");
      });
      window.__TAURI__.event.listen("device-restarted", () => {
        setStatus(t("running"));
      });
    }
    poll();
    pollPhone();
    if (state.source === "phone") {
      try {
        renderPhone(await invoke("phone_start", { usbMode: !!state.settings.phone_usb }));
      } catch (err) {
        setStatus(friendlyError(err), "error");
      }
    }
    if (!state.settings.first_run_done) openWizard();
  } catch (err) {
    setStatus(String(err), "error");
  }
}

init();
