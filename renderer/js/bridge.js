// =====================================================================
//  Ponte verso il guscio desktop (Tauri/Rust).
//  Espone window.api con le stesse funzioni usate da app.js.
//  Nel browser normale window.__TAURI__ non esiste e l'app usa
//  i fallback (apri file / download).
// =====================================================================
(function () {
  const T = window.__TAURI__;
  if (!T || !T.core) return;
  const inv = T.core.invoke;
  window.api = {
    isDesktop: true,
    defaultDir: () => inv('default_dir'),
    pickFolder: (start) => inv('pick_folder', { start: start || '' }),
    openAudio: async () => {
      const buf = await inv('open_audio');
      const u = new Uint8Array(buf);
      if (u.length < 4) return null;
      const n = new DataView(u.buffer, u.byteOffset, 4).getUint32(0, true);
      const name = new TextDecoder().decode(u.subarray(4, 4 + n));
      return { name, data: u.subarray(4 + n) };
    },
    dirStatus: (dir) => inv('dir_status', { dir: dir || '' }),
    saveWav: (dir, name, bytes) => inv('save_wav', bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes), {
      headers: { 'x-dir': encodeURIComponent(dir || ''), 'x-name': encodeURIComponent(name || '') },
    }),
    reveal: (path) => inv('reveal', { path }),
  };
})();
