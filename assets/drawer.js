(() => {
  const ROOT_TAG = 'agent-theme-studio-root';
  const STYLE_ID = 'ats-injected-theme';
  const STORAGE_KEY = 'ats_drawer_geometry';
  const DEFAULT_WIDTH = 300;
  const DEFAULT_HEIGHT = 460;
  const DEFAULT_TOP = 48;
  const DEFAULT_RIGHT = 16;
  const MIN_WIDTH = 260;
  const MAX_WIDTH = 540;
  const MIN_HEIGHT = 260;
  const VISIBLE_MARGIN = 48;

  let host = document.querySelector(ROOT_TAG);
  if (!host) {
    host = document.createElement(ROOT_TAG);
    host.style.position = 'fixed';
    host.style.inset = '0';
    host.style.pointerEvents = 'none';
    host.style.zIndex = '2147483647';
    document.documentElement.appendChild(host);
  }

  const shadow = host.shadowRoot || host.attachShadow({ mode: 'open' });
  if (!shadow.getElementById('ats-drawer-panel') || !shadow.querySelector('.ats-resizer')) {
    shadow.innerHTML = `
      <style>
        :host {
          all: initial;
          font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
        }
        .ats-panel {
          position: fixed;
          top: 0;
          left: 0;
          width: 300px;
          height: 460px;
          background: rgba(14, 18, 26, 0.90);
          color: #f3f5f9;
          border: 1px solid rgba(255, 255, 255, 0.12);
          border-radius: 14px;
          box-shadow: 0 16px 40px rgba(0, 0, 0, 0.6);
          display: flex;
          flex-direction: column;
          box-sizing: border-box;
          z-index: 2147483647;
          overflow: hidden;
          opacity: 0;
          visibility: hidden;
          pointer-events: none;
          will-change: transform;
          transition: opacity 140ms ease, visibility 140ms ease;
        }
        .ats-panel.open {
          opacity: 1;
          visibility: visible;
          pointer-events: auto;
        }
        .ats-panel.interacting {
          transition: none !important;
          user-select: none !important;
        }
        .ats-header {
          display: flex;
          align-items: center;
          justify-content: space-between;
          padding: 11px 14px;
          border-bottom: 1px solid rgba(255, 255, 255, 0.10);
          cursor: grab;
          user-select: none;
          flex-shrink: 0;
          touch-action: none;
        }
        .ats-header:active,
        .ats-panel.dragging .ats-header {
          cursor: grabbing;
        }
        .ats-title-wrap {
          display: flex;
          align-items: center;
          gap: 7px;
          pointer-events: none;
        }
        .ats-grip {
          width: 10px;
          height: 10px;
          border-radius: 50%;
          background: linear-gradient(135deg, #7aa2f7, #bb9af7);
          flex-shrink: 0;
        }
        .ats-title {
          font-size: 12.5px;
          font-weight: 600;
          letter-spacing: 0.02em;
          color: #f8fafc;
        }
        .ats-close {
          background: rgba(255, 255, 255, 0.06);
          border: 1px solid rgba(255, 255, 255, 0.14);
          color: #cbd5e1;
          border-radius: 7px;
          width: 24px;
          height: 24px;
          cursor: pointer;
          font-size: 14px;
          line-height: 1;
          display: flex;
          align-items: center;
          justify-content: center;
        }
        .ats-close:hover {
          background: rgba(255, 255, 255, 0.14);
          color: #ffffff;
        }
        .ats-tabs {
          display: grid;
          grid-template-columns: repeat(3, 1fr);
          gap: 4px;
          padding: 8px 12px;
          border-bottom: 1px solid rgba(255, 255, 255, 0.08);
          flex-shrink: 0;
        }
        .ats-tab {
          background: rgba(255, 255, 255, 0.04);
          border: 1px solid transparent;
          color: #94a3b8;
          padding: 6px 6px;
          border-radius: 7px;
          font-size: 11.5px;
          font-weight: 500;
          cursor: pointer;
          transition: background 120ms ease, color 120ms ease;
        }
        .ats-tab.active {
          background: rgba(122, 162, 247, 0.20);
          border-color: rgba(122, 162, 247, 0.45);
          color: #f8fafc;
        }
        .ats-body {
          flex: 1;
          min-height: 0;
          overflow-y: auto;
          padding: 12px 14px;
          font-size: 12px;
          scrollbar-width: thin;
          scrollbar-color: rgba(255, 255, 255, 0.18) transparent;
        }
        .ats-body::-webkit-scrollbar { width: 5px; }
        .ats-body::-webkit-scrollbar-thumb {
          background: rgba(255, 255, 255, 0.18);
          border-radius: 999px;
        }
        .ats-pane { display: none; }
        .ats-pane.active { display: block; }
        .ats-field { margin-bottom: 12px; }
        .ats-field:last-child { margin-bottom: 4px; }
        .ats-label {
          display: flex;
          justify-content: space-between;
          align-items: center;
          color: #cbd5e1;
          margin-bottom: 5px;
          font-size: 11.5px;
          font-weight: 500;
        }
        .ats-input, .ats-select {
          width: 100%;
          box-sizing: border-box;
          background: rgba(9, 12, 18, 0.85);
          color: #f8fafc;
          border: 1px solid rgba(255, 255, 255, 0.14);
          border-radius: 7px;
          padding: 6px 9px;
          font-size: 11.5px;
          outline: none;
        }
        .ats-input:focus, .ats-select:focus {
          border-color: rgba(122, 162, 247, 0.65);
        }
        .ats-dropzone {
          position: relative;
          display: flex;
          align-items: center;
          gap: 10px;
          padding: 8px;
          background: rgba(9, 12, 18, 0.72);
          border: 1px dashed rgba(255, 255, 255, 0.22);
          border-radius: 9px;
          cursor: pointer;
          transition: border-color 120ms ease, background 120ms ease;
        }
        .ats-dropzone.dragover {
          border-color: #7aa2f7;
          background: rgba(122, 162, 247, 0.14);
        }
        .ats-dropzone input[type="file"] {
          position: absolute;
          inset: 0;
          opacity: 0;
          cursor: pointer;
        }
        .ats-thumb {
          width: 44px;
          height: 32px;
          border-radius: 5px;
          object-fit: cover;
          background: rgba(255, 255, 255, 0.06);
          border: 1px solid rgba(255, 255, 255, 0.12);
          flex-shrink: 0;
        }
        .ats-drop-text {
          font-size: 11px;
          color: #94a3b8;
          line-height: 1.35;
          overflow: hidden;
          text-overflow: ellipsis;
          white-space: nowrap;
        }
        .ats-swatches {
          display: grid;
          grid-template-columns: repeat(2, 1fr);
          gap: 6px;
        }
        .ats-swatch {
          display: flex;
          align-items: center;
          gap: 7px;
          padding: 5px 8px;
          background: rgba(9, 12, 18, 0.78);
          border: 1px solid rgba(255, 255, 255, 0.10);
          border-radius: 7px;
          font-size: 11px;
        }
        .ats-dot {
          width: 12px;
          height: 12px;
          border-radius: 50%;
          border: 1px solid rgba(255, 255, 255, 0.25);
          flex-shrink: 0;
        }
        .ats-range {
          width: 100%;
          accent-color: #7aa2f7;
          cursor: pointer;
          margin: 0;
        }
        .ats-mode-grid {
          display: grid;
          grid-template-columns: repeat(3, 1fr);
          gap: 6px;
        }
        .ats-mode-btn {
          background: rgba(9, 12, 18, 0.8);
          color: #cbd5e1;
          border: 1px solid rgba(255, 255, 255, 0.14);
          border-radius: 7px;
          padding: 7px 6px;
          font-size: 11.5px;
          cursor: pointer;
        }
        .ats-mode-btn.active {
          background: #2563eb;
          border-color: #60a5fa;
          color: #ffffff;
        }
        .ats-preset-grid {
          display: grid;
          grid-template-columns: repeat(2, 1fr);
          gap: 6px;
        }
        .ats-preset-btn {
          background: rgba(9, 12, 18, 0.8);
          color: #cbd5e1;
          border: 1px solid rgba(255, 255, 255, 0.14);
          border-radius: 7px;
          padding: 6px 8px;
          font-size: 11px;
          font-weight: 500;
          text-align: left;
          cursor: pointer;
          transition: border-color 120ms ease, background 120ms ease;
        }
        .ats-preset-btn:hover {
          border-color: rgba(122, 162, 247, 0.55);
        }
        .ats-preset-btn.active {
          background: rgba(37, 99, 235, 0.28);
          border-color: #60a5fa;
          color: #ffffff;
        }
        .ats-prompt {
          background: rgba(9, 12, 18, 0.85);
          border: 1px solid rgba(255, 255, 255, 0.12);
          border-radius: 7px;
          padding: 7px 8px;
          color: #93c5fd;
          font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
          font-size: 10.5px;
          word-break: break-all;
          user-select: all;
        }
        .ats-footer {
          padding: 10px 14px;
          border-top: 1px solid rgba(255, 255, 255, 0.08);
          background: rgba(10, 14, 21, 0.94);
          flex-shrink: 0;
        }
        .ats-btn-danger {
          width: 100%;
          background: rgba(127, 29, 29, 0.85);
          color: #fecaca;
          border: 1px solid rgba(239, 68, 68, 0.65);
          border-radius: 7px;
          padding: 7px 10px;
          font-size: 11.5px;
          font-weight: 600;
          cursor: pointer;
        }
        .ats-btn-danger:hover {
          background: #991b1b;
        }
        .ats-hint {
          color: #94a3b8;
          font-size: 10.5px;
          line-height: 1.35;
          margin-top: 4px;
        }
        .ats-resizer {
          position: absolute;
          z-index: 10;
          touch-action: none;
        }
        .ats-resizer-l {
          top: 8px;
          bottom: 8px;
          left: 0;
          width: 8px;
          cursor: ew-resize;
        }
        .ats-resizer-r {
          top: 8px;
          bottom: 8px;
          right: 0;
          width: 8px;
          cursor: ew-resize;
        }
        .ats-resizer-b {
          left: 8px;
          right: 8px;
          bottom: 0;
          height: 8px;
          cursor: ns-resize;
        }
        .ats-resizer-bl {
          left: 0;
          bottom: 0;
          width: 10px;
          height: 10px;
          cursor: nesw-resize;
        }
        .ats-resizer-br {
          right: 0;
          bottom: 0;
          width: 10px;
          height: 10px;
          cursor: nwse-resize;
        }
      </style>
      <aside id="ats-drawer-panel" class="ats-panel" role="dialog" aria-label="AgentTheme Studio">
        <div id="ats-header" class="ats-header" title="Drag to move • Double-click to reset">
          <div class="ats-title-wrap">
            <span class="ats-grip"></span>
            <span class="ats-title">AgentTheme Studio</span>
          </div>
          <button id="ats-close-btn" class="ats-close" type="button" aria-label="Close">×</button>
        </div>

        <div class="ats-tabs">
          <button class="ats-tab active" data-tab="image" type="button">Image</button>
          <button class="ats-tab" data-tab="lighting" type="button">Lighting</button>
          <button class="ats-tab" data-tab="code" type="button">Protected</button>
        </div>

        <div class="ats-body">
          <section class="ats-pane active" data-pane="image">
            <div class="ats-field">
              <div class="ats-label"><span>Wallpaper Image</span></div>
              <div id="ats-dropzone" class="ats-dropzone">
                <img id="ats-thumb" class="ats-thumb" alt="Preview" />
                <div id="ats-drop-text" class="ats-drop-text">Drop image or click to pick</div>
                <input id="ats-file-picker" type="file" accept="image/*" />
              </div>
            </div>
            <div class="ats-field">
              <div class="ats-label"><span>Image Path</span></div>
              <input id="ats-image-path" class="ats-input" type="text" placeholder="C:\\path\\to\\wallpaper.jpg" />
            </div>
            <div class="ats-field">
              <div class="ats-label"><span>OKLCH Palette</span></div>
              <div class="ats-swatches">
                <div class="ats-swatch"><span id="ats-sw-accent" class="ats-dot"></span><span>Accent: <b id="ats-val-accent">#7aa2f7</b></span></div>
                <div class="ats-swatch"><span id="ats-sw-tint" class="ats-dot"></span><span>Surface Tint</span></div>
              </div>
            </div>
            <div class="ats-field">
              <div class="ats-label"><span>Quick Presets</span><span id="ats-preset-val">Sharp Dark</span></div>
              <div id="ats-preset-grid" class="ats-preset-grid">
                <button class="ats-preset-btn active" data-preset="sharp-dark" type="button">Sharp Dark</button>
                <button class="ats-preset-btn" data-preset="cinematic-dim" type="button">Cinematic Dim</button>
                <button class="ats-preset-btn" data-preset="soft-frosted" type="button">Soft Frosted</button>
                <button class="ats-preset-btn" data-preset="clean-light" type="button">Clean Light</button>
                <button class="ats-preset-btn" data-preset="high-contrast-code" type="button" style="grid-column: span 2;">High-Contrast Code</button>
              </div>
            </div>
            <div class="ats-field">
              <div class="ats-label"><span>Prompt Command</span></div>
              <div id="ats-prompt-preview" class="ats-prompt">apply_image_theme</div>
            </div>
          </section>

          <section class="ats-pane" data-pane="lighting">
            <div class="ats-field">
              <div class="ats-label"><span>Lighting Mode</span></div>
              <div class="ats-mode-grid">
                <button class="ats-mode-btn active" data-mode="dark" type="button">Dark</button>
                <button class="ats-mode-btn" data-mode="frosted" type="button">Frosted</button>
                <button class="ats-mode-btn" data-mode="light" type="button">Light</button>
              </div>
            </div>
            <div class="ats-field">
              <div class="ats-label"><span>Blur Radius</span><span id="ats-blur-val">0px</span></div>
              <input id="ats-blur-range" class="ats-range" type="range" min="0" max="60" step="1" value="0" />
              <div class="ats-hint">0px = Native sharp wallpaper. &gt;0px = Pre-baked O(1) StackBlur.</div>
            </div>
          </section>

          <section class="ats-pane" data-pane="code">
            <div class="ats-field">
              <div class="ats-label"><span>Chat Opacity</span><span id="ats-opacity-val">52%</span></div>
              <input id="ats-opacity-range" class="ats-range" type="range" min="40" max="100" step="1" value="52" />
            </div>
            <div class="ats-field">
              <div class="ats-label"><span>Code Block Opacity</span><span id="ats-code-opacity-val">62%</span></div>
              <input id="ats-code-opacity-range" class="ats-range" type="range" min="30" max="100" step="1" value="62" />
            </div>
            <div class="ats-field">
              <div class="ats-label"><span>Syntax Theme</span></div>
              <select id="ats-code-theme" class="ats-select">
                <option value="native">Native</option>
                <option value="one-dark">One Dark</option>
                <option value="catppuccin">Catppuccin</option>
                <option value="github-light">GitHub Light</option>
              </select>
            </div>
          </section>
        </div>

        <div class="ats-footer">
          <button id="ats-reset-btn" class="ats-btn-danger" type="button">Reset Default</button>
        </div>

        <div class="ats-resizer ats-resizer-l" data-dir="l"></div>
        <div class="ats-resizer ats-resizer-r" data-dir="r"></div>
        <div class="ats-resizer ats-resizer-b" data-dir="b"></div>
        <div class="ats-resizer ats-resizer-bl" data-dir="bl"></div>
        <div class="ats-resizer ats-resizer-br" data-dir="br"></div>
      </aside>
    `;

    const panel = shadow.getElementById('ats-drawer-panel');
    const header = shadow.getElementById('ats-header');
    const closeBtn = shadow.getElementById('ats-close-btn');
    const tabBtns = Array.from(shadow.querySelectorAll('.ats-tab'));
    const panes = Array.from(shadow.querySelectorAll('.ats-pane'));
    const modeBtns = Array.from(shadow.querySelectorAll('.ats-mode-btn'));
    const presetBtns = Array.from(shadow.querySelectorAll('.ats-preset-btn'));
    const presetVal = shadow.getElementById('ats-preset-val');
    const pathInput = shadow.getElementById('ats-image-path');
    const dropzone = shadow.getElementById('ats-dropzone');
    const thumbImg = shadow.getElementById('ats-thumb');
    const dropText = shadow.getElementById('ats-drop-text');
    const filePicker = shadow.getElementById('ats-file-picker');
    const blurRange = shadow.getElementById('ats-blur-range');
    const blurVal = shadow.getElementById('ats-blur-val');
    const opacityRange = shadow.getElementById('ats-opacity-range');
    const opacityVal = shadow.getElementById('ats-opacity-val');
    const codeOpacityRange = shadow.getElementById('ats-code-opacity-range');
    const codeOpacityVal = shadow.getElementById('ats-code-opacity-val');
    const codeSelect = shadow.getElementById('ats-code-theme');
    const resetBtn = shadow.getElementById('ats-reset-btn');
    const promptPreview = shadow.getElementById('ats-prompt-preview');
    const resizers = Array.from(shadow.querySelectorAll('.ats-resizer'));

    const PRESETS = {
      'sharp-dark': { label: 'Sharp Dark', mode: 'dark', blur_radius: 0, chat_opacity: 0.52, code_opacity: 0.62, code_theme: 'native' },
      'cinematic-dim': { label: 'Cinematic Dim', mode: 'dark', blur_radius: 12, chat_opacity: 0.60, code_opacity: 0.68, code_theme: 'one-dark' },
      'soft-frosted': { label: 'Soft Frosted', mode: 'frosted', blur_radius: 22, chat_opacity: 0.56, code_opacity: 0.64, code_theme: 'catppuccin' },
      'clean-light': { label: 'Clean Light', mode: 'light', blur_radius: 10, chat_opacity: 0.78, code_opacity: 0.85, code_theme: 'github-light' },
      'high-contrast-code': { label: 'High-Contrast Code', mode: 'dark', blur_radius: 0, chat_opacity: 0.72, code_opacity: 0.88, code_theme: 'one-dark' },
    };

    let currentMode = 'dark';
    let currentPreset = 'sharp-dark';
    let thumbBlobUrl = null;
    let debounceTimer = null;

    function maxHeightPx() {
      return Math.max(MIN_HEIGHT, Math.round(window.innerHeight * 0.85));
    }

    function clampGeometry(g) {
      const width = Math.min(MAX_WIDTH, Math.max(MIN_WIDTH, Math.round(g.width || DEFAULT_WIDTH)));
      const height = Math.min(maxHeightPx(), Math.max(MIN_HEIGHT, Math.round(g.height || DEFAULT_HEIGHT)));
      const minX = VISIBLE_MARGIN - width;
      const maxX = Math.max(minX, window.innerWidth - VISIBLE_MARGIN);
      const minY = 0;
      const maxY = Math.max(minY, window.innerHeight - VISIBLE_MARGIN);
      const x = Math.min(maxX, Math.max(minX, Math.round(g.x)));
      const y = Math.min(maxY, Math.max(minY, Math.round(g.y)));
      return { x, y, width, height };
    }

    function defaultGeometry() {
      return clampGeometry({
        x: window.innerWidth - DEFAULT_WIDTH - DEFAULT_RIGHT,
        y: DEFAULT_TOP,
        width: DEFAULT_WIDTH,
        height: DEFAULT_HEIGHT,
      });
    }

    function loadGeometry() {
      try {
        const raw = localStorage.getItem(STORAGE_KEY);
        if (raw) {
          const parsed = JSON.parse(raw);
          if (parsed && typeof parsed.x === 'number' && typeof parsed.y === 'number') {
            return clampGeometry(parsed);
          }
        }
      } catch (_e) {}
      return defaultGeometry();
    }

    function saveGeometry(g) {
      try {
        localStorage.setItem(STORAGE_KEY, JSON.stringify(g));
      } catch (_e) {}
    }

    let geo = loadGeometry();

    function applyGeometry(g) {
      geo = clampGeometry(g);
      panel.style.width = `${geo.width}px`;
      panel.style.height = `${geo.height}px`;
      panel.style.transform = `translate3d(${geo.x}px, ${geo.y}px, 0)`;
    }

    applyGeometry(geo);

    function scheduleBackendSync() {
      clearTimeout(debounceTimer);
      debounceTimer = setTimeout(() => {
        const payload = {
          image_path: pathInput.value.trim(),
          preset: currentPreset,
          mode: currentMode,
          blur_radius: Number(blurRange.value),
          chat_opacity: Number((Number(opacityRange.value) / 100).toFixed(2)),
          code_opacity: Number((Number(codeOpacityRange.value) / 100).toFixed(2)),
          code_theme: codeSelect.value,
        };
        window.dispatchEvent(new CustomEvent('ats-theme-update', { detail: payload }));
        if (typeof window.__ATS_SYNC__ === 'function') {
          try { window.__ATS_SYNC__(payload); } catch (_e) {}
        }
      }, 60);
    }

    function setTab(tab) {
      const target = ['image', 'lighting', 'code'].includes(tab) ? tab : 'image';
      tabBtns.forEach((b) => b.classList.toggle('active', b.dataset.tab === target));
      panes.forEach((p) => p.classList.toggle('active', p.dataset.pane === target));
    }

    function refreshPrompt() {
      const img = pathInput.value.trim() || '<image_path>';
      const blur = blurRange.value;
      promptPreview.textContent = `Apply theme image="${img}" preset=${currentPreset} mode=${currentMode} blur=${blur}`;
    }

    function selectPreset(presetId) {
      const preset = PRESETS[presetId];
      if (!preset) return;
      currentPreset = presetId;
      currentMode = preset.mode;
      presetVal.textContent = preset.label;
      presetBtns.forEach((b) => b.classList.toggle('active', b.dataset.preset === presetId));
      modeBtns.forEach((b) => b.classList.toggle('active', b.dataset.mode === currentMode));

      const clampedBlur = Math.min(60, Math.max(0, preset.blur_radius));
      blurRange.value = String(clampedBlur);
      blurVal.textContent = `${clampedBlur}px`;

      const chatPct = Math.round(preset.chat_opacity * 100);
      opacityRange.value = String(chatPct);
      opacityVal.textContent = `${chatPct}%`;
      document.documentElement.style.setProperty('--ats-chat-opacity', preset.chat_opacity.toFixed(2));

      const codePct = Math.round(preset.code_opacity * 100);
      codeOpacityRange.value = String(codePct);
      codeOpacityVal.textContent = `${codePct}%`;
      document.documentElement.style.setProperty('--ats-code-opacity', preset.code_opacity.toFixed(2));

      codeSelect.value = preset.code_theme;
      refreshPrompt();
      scheduleBackendSync();
    }

    function handlePickedFile(file) {
      if (!file) return;
      pathInput.value = file.path || file.name;
      dropText.textContent = file.name;
      if (thumbBlobUrl) {
        try { URL.revokeObjectURL(thumbBlobUrl); } catch (_e) {}
      }
      thumbBlobUrl = URL.createObjectURL(file);
      thumbImg.src = thumbBlobUrl;
      refreshPrompt();
      scheduleBackendSync();
    }

    function applyState(state) {
      if (!state || typeof state !== 'object') {
        shadow.getElementById('ats-sw-accent').style.background = '#7aa2f7';
        shadow.getElementById('ats-val-accent').textContent = '#7aa2f7';
        shadow.getElementById('ats-sw-tint').style.background = 'rgba(20, 24, 34, 0.68)';
        thumbImg.removeAttribute('src');
        dropText.textContent = 'Drop image or click to pick';
        refreshPrompt();
        return;
      }
      if (state.image_path) {
        pathInput.value = state.image_path;
        const parts = String(state.image_path).split(/[\\/]/);
        dropText.textContent = parts[parts.length - 1] || state.image_path;
      }
      if (window.__ATS_BG_BLOB_URL__) {
        thumbImg.src = window.__ATS_BG_BLOB_URL__;
      }
      if (state.mode) {
        currentMode = state.mode;
        modeBtns.forEach((b) => b.classList.toggle('active', b.dataset.mode === currentMode));
      }
      if (typeof state.blur_radius === 'number') {
        const b = Math.min(60, Math.max(0, state.blur_radius));
        blurRange.value = String(b);
        blurVal.textContent = `${b}px`;
      }
      if (typeof state.chat_opacity === 'number') {
        const pct = Math.min(100, Math.max(40, Math.round(state.chat_opacity * 100)));
        opacityRange.value = String(pct);
        opacityVal.textContent = `${pct}%`;
      }
      if (typeof state.code_opacity === 'number') {
        const pct = Math.min(100, Math.max(30, Math.round(state.code_opacity * 100)));
        codeOpacityRange.value = String(pct);
        codeOpacityVal.textContent = `${pct}%`;
      }
      if (state.code_theme) codeSelect.value = state.code_theme;
      if (state.accent_hex) {
        shadow.getElementById('ats-sw-accent').style.background = state.accent_hex;
        shadow.getElementById('ats-val-accent').textContent = state.accent_hex;
      }
      if (state.surface_tint_rgba) {
        shadow.getElementById('ats-sw-tint').style.background = state.surface_tint_rgba;
      }
      refreshPrompt();
    }

    // Header Drag (Pointer Events + translate3d 60fps)
    header.addEventListener('pointerdown', (e) => {
      if (e.target === closeBtn || closeBtn.contains(e.target) || e.button !== 0) return;
      e.preventDefault();
      header.setPointerCapture(e.pointerId);
      panel.classList.add('interacting', 'dragging');
      const startX = e.clientX;
      const startY = e.clientY;
      const originX = geo.x;
      const originY = geo.y;

      const onMove = (ev) => {
        applyGeometry({
          x: originX + (ev.clientX - startX),
          y: originY + (ev.clientY - startY),
          width: geo.width,
          height: geo.height,
        });
      };

      const onUp = (ev) => {
        if (header.hasPointerCapture(ev.pointerId)) {
          header.releasePointerCapture(ev.pointerId);
        }
        panel.classList.remove('interacting', 'dragging');
        header.removeEventListener('pointermove', onMove);
        header.removeEventListener('pointerup', onUp);
        header.removeEventListener('pointercancel', onUp);
        saveGeometry(geo);
      };

      header.addEventListener('pointermove', onMove);
      header.addEventListener('pointerup', onUp);
      header.addEventListener('pointercancel', onUp);
    });

    header.addEventListener('dblclick', (e) => {
      if (e.target === closeBtn || closeBtn.contains(e.target)) return;
      const def = defaultGeometry();
      applyGeometry(def);
      saveGeometry(def);
    });

    // Multi-edge & Corner Resize
    resizers.forEach((handle) => {
      handle.addEventListener('pointerdown', (e) => {
        if (e.button !== 0) return;
        e.preventDefault();
        e.stopPropagation();
        handle.setPointerCapture(e.pointerId);
        panel.classList.add('interacting');

        const dir = handle.dataset.dir || '';
        const startX = e.clientX;
        const startY = e.clientY;
        const startGeo = { ...geo };
        const maxH = maxHeightPx();

        const onMove = (ev) => {
          const dx = ev.clientX - startX;
          const dy = ev.clientY - startY;
          let nextX = startGeo.x;
          let nextW = startGeo.width;
          let nextH = startGeo.height;

          if (dir.includes('r')) {
            nextW = Math.min(MAX_WIDTH, Math.max(MIN_WIDTH, startGeo.width + dx));
          }
          if (dir.includes('l')) {
            const clampedW = Math.min(MAX_WIDTH, Math.max(MIN_WIDTH, startGeo.width - dx));
            nextX = startGeo.x + (startGeo.width - clampedW);
            nextW = clampedW;
          }
          if (dir.includes('b')) {
            nextH = Math.min(maxH, Math.max(MIN_HEIGHT, startGeo.height + dy));
          }

          applyGeometry({ x: nextX, y: startGeo.y, width: nextW, height: nextH });
        };

        const onUp = (ev) => {
          if (handle.hasPointerCapture(ev.pointerId)) {
            handle.releasePointerCapture(ev.pointerId);
          }
          panel.classList.remove('interacting');
          handle.removeEventListener('pointermove', onMove);
          handle.removeEventListener('pointerup', onUp);
          handle.removeEventListener('pointercancel', onUp);
          saveGeometry(geo);
        };

        handle.addEventListener('pointermove', onMove);
        handle.addEventListener('pointerup', onUp);
        handle.addEventListener('pointercancel', onUp);
      });
    });

    tabBtns.forEach((btn) => btn.addEventListener('click', () => setTab(btn.dataset.tab)));
    closeBtn.addEventListener('click', () => panel.classList.remove('open'));
    pathInput.addEventListener('input', () => {
      refreshPrompt();
      scheduleBackendSync();
    });

    filePicker.addEventListener('change', (e) => {
      const f = e.target.files && e.target.files[0];
      if (f) handlePickedFile(f);
    });
    dropzone.addEventListener('dragover', (e) => {
      e.preventDefault();
      dropzone.classList.add('dragover');
    });
    dropzone.addEventListener('dragleave', () => dropzone.classList.remove('dragover'));
    dropzone.addEventListener('drop', (e) => {
      e.preventDefault();
      dropzone.classList.remove('dragover');
      const f = e.dataTransfer && e.dataTransfer.files && e.dataTransfer.files[0];
      if (f) handlePickedFile(f);
    });

    presetBtns.forEach((btn) => {
      btn.addEventListener('click', () => {
        if (btn.dataset.preset) selectPreset(btn.dataset.preset);
      });
    });
    modeBtns.forEach((btn) => {
      btn.addEventListener('click', () => {
        currentMode = btn.dataset.mode || 'dark';
        modeBtns.forEach((b) => b.classList.toggle('active', b === btn));
        refreshPrompt();
        scheduleBackendSync();
      });
    });
    blurRange.addEventListener('input', () => {
      blurVal.textContent = `${blurRange.value}px`;
      refreshPrompt();
      scheduleBackendSync();
    });
    opacityRange.addEventListener('input', () => {
      const pct = Number(opacityRange.value);
      opacityVal.textContent = `${pct}%`;
      document.documentElement.style.setProperty('--ats-chat-opacity', (pct / 100).toFixed(2));
      scheduleBackendSync();
    });
    codeOpacityRange.addEventListener('input', () => {
      const pct = Number(codeOpacityRange.value);
      codeOpacityVal.textContent = `${pct}%`;
      document.documentElement.style.setProperty('--ats-code-opacity', (pct / 100).toFixed(2));
      scheduleBackendSync();
    });
    codeSelect.addEventListener('change', () => {
      refreshPrompt();
      scheduleBackendSync();
    });
    resetBtn.addEventListener('click', () => {
      const styleEl = document.getElementById(STYLE_ID);
      if (styleEl) styleEl.remove();
      document.documentElement.style.removeProperty('--ats-chat-opacity');
      document.documentElement.style.removeProperty('--ats-code-opacity');
      applyState(null);
      window.dispatchEvent(new CustomEvent('ats-theme-reset'));
    });

    window.__ATS_DRAWER__ = {
      open(opts) {
        if (opts && opts.tab) setTab(opts.tab);
        if (opts && 'state' in opts) applyState(opts.state);
        applyGeometry(geo);
        panel.classList.add('open');
      },
      close() {
        panel.classList.remove('open');
      },
      toggle() {
        if (panel.classList.contains('open')) {
          panel.classList.remove('open');
        } else {
          applyGeometry(geo);
          panel.classList.add('open');
        }
      },
      updateState(state) {
        applyState(state);
      },
    };

    if (!window.__ATS_KEYBIND_BOUND__) {
      window.__ATS_KEYBIND_BOUND__ = true;

      window.addEventListener('resize', () => {
        applyGeometry(geo);
      });

      window.addEventListener(
        'keydown',
        (e) => {
          const isToggle =
            e.ctrlKey && e.shiftKey && !e.altKey && !e.metaKey && e.key && e.key.toLowerCase() === 't';
          if (isToggle) {
            e.preventDefault();
            e.stopPropagation();
            if (window.__ATS_DRAWER__ && typeof window.__ATS_DRAWER__.toggle === 'function') {
              window.__ATS_DRAWER__.toggle();
            }
            return;
          }
          if (e.key === 'Escape' && panel.classList.contains('open')) {
            e.preventDefault();
            e.stopPropagation();
            window.__ATS_DRAWER__.close();
          }
        },
        true
      );

      window.addEventListener(
        'pointerdown',
        (e) => {
          if (!panel.classList.contains('open')) return;
          const path = typeof e.composedPath === 'function' ? e.composedPath() : [];
          if (!path.includes(host)) {
            window.__ATS_DRAWER__.close();
          }
        },
        true
      );
    }
  }
})();
