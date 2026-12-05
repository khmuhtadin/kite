# Plan: Browser AI baru (codename **Kite**)

Tujuan: browser AI untuk macOS yang **lebih ringan dari Ask**, **seindah Ask**, dan **sekuat Aside** (akses file system + shell nyata), memakai **agent yang sudah terinstall** di laptop (Claude Code, Codex, Gemini, OpenCode), dengan sistem permission yang sederhana dan tidak buggy.

---

## 1. Hasil studi

### 1.1 Aside v2 (aside.com, `at.studio.AsideBrowser` 2.0.2649.138)

| Bagian | Isi |
|---|---|
| Engine | Fork Chromium penuh (app 1.8 GB) |
| UI agent | Extension bawaan dengan izin privat (`AsideAgentManager`, sidepanel React) |
| Otak | `Aside Daemon` (bun/Node, 165 MB) di `127.0.0.1:21420` (HTTP + tRPC + WebSocket, Bearer token). Loop agent buatan sendiri (fork pi-mono). |
| Model | Banyak provider. Claude Code dipakai **hanya sebagai transport model** (`tools:[]`, `maxTurns:1`, hook `PreToolUse` → "Aside owns tool execution"). Codex lewat OAuth ChatGPT. |
| Akses FS/shell | Tool milik sendiri: `bash`, `read_file`, `write_file`, `edit_file`, `bg_*`, `repl` lewat node-pty. Runtime bawaan 1.4 GB (Node, Python, rg). |
| Permission | Mode `read-only` / `guard` / `full-access`, rule deny/ask/allow per path |
| Skills | 37 `SKILL.md` bawaan: Gmail, Docs, 1Password, iMessage, computer-use, dll. Sebagian besar berupa "code mode" di atas sesi login web. |
| Memory | Binary Rust + embedding 147 MB. Memory disimpan sebagai Markdown di `~/.aside/u/0/memory/`. |
| Untuk agent lain | CLI `aside exec/repl/mcp` serta skill `aside-browser` yang dipasang ke `~/.claude/skills` |
| Fitur v2 | Task sidebar, Agent Activity live, sub-profiles, cloud agent 24/7, sinkronisasi terenkripsi |

**Kelemahan yang terukur:**
- RAM sekitar 2.3 GB.
- `~/.aside` sekitar **30 GB**: folder `tmp` sesi tidak pernah dibersihkan, satu sesi bisa 3–4 GB.
- Log 360 MB tanpa rotasi. 97% isinya spam `[CliBinding] resolve`.
- 960× "Extension bridge disconnected" dan sekitar 120× HTTP 500 pada bridge.
- Muncul error `ELOCKED` dan "Session not found".

### 1.2 Ask (thisisask.com, `dev.ask.browser` 0.1.61)

| Bagian | Isi |
|---|---|
| Engine | Rust + CEF 156 (app 606 MB) |
| UI | **zgx** (MIT, github.com/zeronsh/zgx): wgpu + taffy + cosmic-text + accesskit. Layar ditulis dalam **Luau** dengan hot-reload. Animasi memakai port anime.js. Ada sekitar 87 shader Metal. |
| Agent | "Code mode": satu tool `execute` yang menjalankan JS (deno_core/V8) dengan API `page`, `web`, `memory`, `workspace`, `computer`, `agents`, `automations`, `approval` |
| Agent terinstall | `claude -p ... --tools "" --strict-mcp-config --permission-mode dontAsk --allowedTools mcp__ask__*`. Codex dan Devin lewat ACP. |
| Akses FS | **Sengaja dimatikan.** Tool bawaan Claude Code dikosongkan (`--tools ""`) dan prompt-nya berbunyi "use them, not your own file, edit or shell tools, which Ask refuses". `workspace` hanya sandbox per chat di `AskBrowser/workspaces/<id>`. |

**Kelebihan visual yang perlu ditiru (token persis):**
- Durasi: fast 90 ms, base 140 ms, medium 200 ms, exit 100 ms (exit selalu lebih pendek dari enter), slide 160 ms.
- Easing: out `(.2,0,0,1)`, enter `(.16,1,.3,1)`, exit `(.4,0,1,1)`, move `(.65,0,.35,1)`.
- Spring: stiffness 520, damping 30. Tombol ditekan mengecil ke scale 0.94.
- Shader dither Bayer 8×8 di atas fbm noise dengan repaint dibatasi **12 fps**. Hanya parameter shader yang dianimasikan, tanpa layout ulang tiap frame.
- Orb status agent: idle, working, waiting (emas), question (biru), done (hijau), error.
- Ganti tema memakai snapshot + gelombang distorsi shader. Glass: blur 30, isi 0.8.
- Palet OKLab. Lint desain menolak warna yang di-hardcode.
- Reduce motion: semua durasi dipotong setengah dan dither dibekukan.

**Kelemahan yang terukur:**
- RAM sekitar 1.8 GB (proses utama 704 MB).
- Bug permission:
  1. Pemanggilan read-only dicap "destructive" dan tidak bisa di-remember.
  2. Agent membaca file lewat `page.goto('file://…')`, lalu tetap diminta izin "privileged".
  3. Halaman `ask://` miliknya sendiri diblokir.
- Error navigasi: `LOAD_DROPPED` 7×, "Tab is closed" 6×.
- Ada dua lapis approval: approval milik CLI ditambah approval Ask.

---

## 2. Prinsip desain Kite

1. **Satu proses utama + CEF yang dikurangi.** Pakai CEF (Chromium Embedded) untuk kompatibilitas penuh. Tanpa daemon terpisah. Fitur Chromium yang tidak perlu dimatikan, dan tab idle dibuang.
2. **Jangan bikin loop agent sendiri.** Agent terinstall (Claude Code, Codex, dll.) yang menjalankan tool-nya sendiri, termasuk file, edit, dan bash. Kite cukup:
   - menyediakan **tool browser lewat MCP**,
   - menjadi **satu-satunya UI approval**,
   - menentukan **folder kerja**.

   Dengan begitu akses FS jadi nyata, dan lapisan permission ganda ala Ask maupun loop berat ala Aside tidak diperlukan.
3. **Satu mesin permission, aturannya sederhana dan bisa dites.** Baca otomatis diizinkan. Tulis di dalam folder proyek otomatis diizinkan atau ditanya (bisa diatur). Tulis di luar folder proyek, shell berbahaya, kirim pesan, dan bayar **selalu ditanya**. Semua jawaban bisa di-"remember".
4. **Kebersihan disk sejak hari pertama.** Log dirotasi (maks 20 MB), tmp sesi dihapus saat sesi ditutup, ada batas ukuran total.
5. **Kode sederhana.** Tanpa fallback atau backward-compat yang tidak diminta.

---

## 3. Arsitektur

```
┌──────────────────────── Kite.app (satu proses Rust) ────────────────────────┐
│  Shell UI: zgx + Luau (tokens/animasi meniru Ask)                           │
│     │ host contract (state reaktif + actions)                               │
│  Core (Rust)                                                                │
│   ├─ tabs/spaces/history/bookmarks (SQLite)                                 │
│   ├─ web: CEF browser per tab (child NSView) ── helper GPU/net/renderer     │
│   ├─ automation: CDP internal (SendDevToolsMessage, tanpa port terbuka)     │
│   ├─ MCP server lokal (stdio+HTTP 127.0.0.1, token) → tool browser          │
│   ├─ agent host: spawn agent terinstall on-demand                           │
│   │     claude (stream-json) │ codex app-server │ ACP: gemini/opencode/...  │
│   ├─ permission engine (satu sumber kebenaran) → kartu approval di UI       │
│   └─ memory (SQLite FTS5 dulu; embedding opsional belakangan)               │
└─────────────────────────────────────────────────────────────────────────────┘
```

### 3.1 Engine web: CEF (diputuskan)

- Pakai CEF versi stabil terbaru (Ask memakai 156) lewat crate Rust `cef` (binding resmi chromiumembedded/cef-rs). Mode **Chrome runtime**, satu `CefBrowser` per tab.
- Tab dirender sebagai **child NSView (windowed)** yang ditempatkan di area konten jendela zgx, bukan off-screen rendering. Ini paling hemat CPU/GPU. Transisi sederhana pada area web (fade/scale/clip) dijalankan lewat layer Core Animation milik NSView tersebut.
- **Automation lewat CDP internal** (`CefBrowserHost::SendDevToolsMessage` dan observer-nya). Tidak ada `--remote-debugging-port` yang terbuka ke luar.
- **Supaya ringan (target jauh di bawah Ask yang sekitar 1.8 GB):**
  - Switch Chromium untuk mematikan yang tidak dipakai: optimization guide/on-device model, translate, Safe Browsing download protection, metrics, background networking, component updater yang tidak perlu.
  - `--renderer-process-limit` (misalnya 6) dan process-per-site.
  - Tab sleep: browser untuk tab yang idle lebih dari 20 menit ditutup, URL, scroll, dan screenshot-nya disimpan, lalu dibuka ulang saat diklik.
  - Hanya satu proses agent, dan hanya saat dibutuhkan. Tanpa daemon permanen seperti milik Aside.
- **Widevine:** butuh build yang ditandatangani VMP (castLabs EVS atau lisensi Google). Ditunda setelah MVP.
- **Ekstensi:** dukungan ekstensi di Chrome runtime CEF belum stabil, jadi masuk Fase 6 sebagai eksperimen. Ad block dibuat native (`adblock` crate + EasyList), meniru cara Ask.
- Bonus: jalur ke Windows tetap terbuka (CEF + zgx sama-sama mendukung Windows).

### 3.2 UI: zgx + Luau

- Ini engine yang sama dengan Ask (MIT), jadi animasinya bisa setara.
- zgx tidak meng-embed CEF sendiri. Kite yang menempelkan NSView CEF ke jendela zgx dan menyelaraskan bounds-nya dengan layout. Ini cara yang sama dengan Ask.
- Risiko: masih pra-1.0 dan API-nya berubah-ubah. Mitigasinya: pin satu commit dan vendor sebagai submodule.

### 3.3 Integrasi agent

| Agent | Cara | Akses FS/shell | Approval |
|---|---|---|---|
| Claude Code | `claude -p --input-format stream-json --output-format stream-json --verbose --include-partial-messages --mcp-config kite.json --add-dir <folder> --permission-prompt-tool mcp__kite__approve`. **Tool bawaan tetap hidup.** | Read/Write/Edit/Bash asli | Lewat `mcp__kite__approve`, masuk ke engine Kite |
| Codex | `codex app-server` (JSON-RPC stdio), `thread/start` lalu `turn/start`, ditambah MCP Kite di config | shell/patch asli | Request `commandExecution`/`fileChange` masuk ke engine Kite |
| Gemini, OpenCode, Copilot, Kimi, … | ACP (`gemini --acp`, `opencode acp`, …). `session/new` membawa `mcpServers`, `cwd` diisi folder proyek. | `fs/*` dan `terminal/*` dilayani Kite, atau tool milik agent sendiri | `session/request_permission` masuk ke engine Kite |

| Provider OpenAI-compatible (OpenRouter, Ollama, LM Studio, endpoint kustom) | Loop agent mini di `kite-agents` (Rust): `/v1/chat/completions` + tool calling, streaming | Tool Kite sendiri: `read_file`, `write_file`, `edit_file`, `list`, `grep`, `bash` (cwd = folder proyek) + tool browser | Langsung ke `kite-perm` |

- Loop mini sengaja dibuat sederhana: kirim pesan, jalankan tool call satu per satu lewat `kite-perm`, lalu kirim hasilnya kembali sampai tidak ada tool call lagi (batas 50 putaran). Tidak ada subagent atau planner. Provider disimpan di `providers.json` (`base_url`, `api_key` di Keychain, `model`).
- Deteksi otomatis CLI yang terinstall (PATH, Homebrew, `~/.local/bin`, nvm) beserta status login-nya. Agent di-spawn hanya saat dibutuhkan dan dimatikan setelah idle 5 menit.

### 3.4 Tool browser (MCP `kite`)

Tool yang disediakan:
- `tabs`, `open`, `navigate`, `snapshot`, `click`, `type`, `fill`, `select`, `press`, `scroll`, `hover`, `wait`, `eval`, `screenshot`, `text`, `download`, `upload`, `back/forward`.
- `snapshot` mengembalikan pohon aksesibilitas dengan ref id (`e12`). Ref tetap stabil selama DOM tidak dibuang.
- Setiap aksi langsung mengembalikan apa yang berubah, sehingga agent tidak perlu snapshot ulang.

Catatan teknis:
- Snapshot memakai `Accessibility.getFullAXTree` + `DOM.resolveNode` untuk ref id. Klik dan ketik memakai `Input.dispatchMouseEvent`/`Input.dispatchKeyEvent` sehingga dihitung sebagai event *trusted* dan berjalan juga di tab di belakang.
- Navigasi memakai retry yang jelas (tunggu `didFinish`, lalu satu retry untuk `LOAD_DROPPED`). Ini menutup bug yang muncul di Ask.
- Halaman internal `kite://` boleh dibuka oleh agent.

### 3.5 Engine permission (satu file Rust, tabel aturan)

Kategori dan default:

| Kategori | Default |
|---|---|
| `read` (file di folder kerja, halaman web, snapshot) | izin |
| `write-in-project` | izin (bisa diubah ke "tanya") |
| `write-outside`, `shell` | tanya |
| `shell-destructive` (`rm -rf`, `git push --force`, `sudo`, …) | selalu tanya |
| `send` (email/pesan/post) | selalu tanya |
| `pay` | selalu tanya, tidak bisa di-remember |
| `signin` | tanya |

- Setiap kartu approval berisi: apa, di mana, nilai persis (path, perintah, jumlah uang), lalu tombol *Izinkan sekali*, *Izinkan untuk sesi/proyek*, dan *Tolak*.
- Aturan "remember" disimpan di `rules.json` per proyek.
- **Mode bypass CLI dilarang** (`bypassPermissions`, `--yolo`) supaya semua aksi lewat engine ini.
- **Full Access** (`kite.permission_mode` = "full", untuk testing): engine tetap mengklasifikasi tapi semua aksi diizinkan tanpa kartu; flag CLI agen tetap sama (approver Kite langsung menjawab izin). Hanya sandbox Codex dilebarkan ke `danger-full-access` (berlaku di sesi berikutnya).
- Klasifikasi diuji dengan tabel tes (input berupa tool + argumen, lalu dibandingkan dengan kategori yang diharapkan). Ini mencegah bug Ask "read dicap destructive".

### 3.6 Data dan footprint

- Semua data disimpan di `~/Library/Application Support/Kite/`: `kite.db` (SQLite: tabs, history, bookmarks, chats, memory FTS5), `logs/` (dirotasi), `sessions/<id>/` (dihapus saat sesi selesai, kecuali yang dipin).
- **Target:**

| Ukuran | Target |
|---|---|
| App | < 350 MB (Ask 606 MB, Aside 1.8 GB) |
| RAM idle, 5 tab | < 900 MB total (Ask sekitar 1.8 GB, Aside sekitar 2.3 GB) |
| Proses utama | < 250 MB (Ask 704 MB) |
| Cold start | < 400 ms ke jendela pertama |
| Data selain cache web | < 1 GB |

---

## 4. Struktur repo

```
kite/
  Cargo.toml                 # workspace
  zgx/                       # submodule, di-pin
  crates/
    kite-app/                # main, window, host contract, bundling
    kite-web/                # CEF: browser per tab, NSView, CDP client, tab sleep
    kite-mcp/                # MCP server (tool browser + approve)
    kite-agents/             # deteksi & spawn: claude, codex, acp
    kite-perm/               # klasifikasi + rules + tes tabel
    kite-store/              # SQLite: history, bookmarks, chats, memory
  ui/                        # Luau: kit/ (tokens, button, menu, orb, shaders), features/, shell.luau
  assets/automation/*.js     # snapshot.js, actions.js (di-inject ke halaman)
  scripts/bundle-macos.sh    # .app + sign + notarize + Sparkle
```

---

## 5. Fase eksekusi

Setiap fase selesai kalau kriteria-nya lolos dan bisa didemokan.

### Fase 0: Fondasi (1–2 hari)
- Workspace Cargo, submodule zgx yang di-pin, jendela kosong zgx + Luau dengan hot-reload.
- `kit/tokens.luau` berisi token motion dan warna di atas (OKLab, Geist).
- **Selesai kalau:** jendela terbuka < 400 ms dan mengubah file Luau langsung me-reload UI.

### Fase 1: Browser inti (4–6 hari)
- Integrasi CEF: download CEF lewat script, helper app (GPU/Renderer/Plugin/Alerts), satu `CefBrowser` per tab di dalam layout zgx, omnibox, back/forward/reload, progress bar (kurva "connecting").
- Sidebar tab vertikal, spaces, pin, split view, find in page, zoom, unduhan, history dan bookmarks (SQLite).
- Import dari Chrome/Arc/Aside/Ask: bookmarks dan history (cookie menyusul di Fase 6).
- Tab sleep: webview tab yang idle lebih dari 30 menit dibuang, snapshot-nya disimpan.
- **Selesai kalau:** bisa dipakai browsing harian, 5 tab < 900 MB, dan tidak crash dalam 1 jam pemakaian.

### Fase 2: Animasi dan visual setara Ask (3–4 hari)
- Kit: button (scale 0.94 saat ditekan), menu/popover/tooltip (enter 200 ms, exit 100 ms, delay 500 ms), toast, dialog.
- Shader WGSL dither (orb, loading, skeleton, aura) dengan repaint dibatasi 12 fps, glass blur, dan transisi tema berupa sapuan shader.
- Animasi list tab (layout width, enter/exit), drag-reorder dengan spring 520/30.
- Reduce motion dihormati.
- **Selesai kalau:** semua transisi ≥ 60 fps (diukur), CPU idle < 1%, dan perbandingan video berdampingan dengan Ask terlihat setara.

### Fase 3: Tool browser + MCP (4–5 hari)
- `snapshot.js` menghasilkan pohon a11y ringkas dengan ref. `actions.js` menangani click/type/fill/select/press/scroll/wait.
- Server MCP `kite` (stdio dan HTTP lokal ber-token), plus perintah `kite mcp` untuk agent lain (setara `aside mcp`).
- **Selesai kalau:** Claude Code dari terminal (`claude mcp add kite -- kite mcp`) bisa membuka situs, login yang sudah tersimpan, mengisi form, dan mengambil teks. Suite tes fixture lokal lolos 100%.

### Fase 4: Agent terinstall + akses FS (5–7 hari)
- Deteksi CLI: claude, codex, gemini, opencode, copilot. Tampilkan status login di Settings.
- Driver Claude (stream-json + `--add-dir` + `--permission-prompt-tool`), driver Codex (app-server), driver ACP generik.
- Panel chat: streaming, trace tool (tool apa, argumennya, hasilnya), orb status, stop/steer.
- Pemilih **folder kerja** per chat/proyek: drag folder ke chat atau buka dari dialog.
- **Selesai kalau:**
  - (a) "ringkas PDF di ~/Downloads lalu simpan ke catatan.md" berhasil dengan file asli,
  - (b) "cari harga X di 3 situs lalu tulis CSV ke folder proyek" berhasil,
  - (c) skenario yang sama berjalan di Claude Code dan Codex.

### Fase 4b: Provider OpenAI-compatible (3–4 hari)
- Settings provider: base URL, API key (Keychain), model, dan tombol tes koneksi. Preset untuk OpenRouter, Ollama (`:11434`), dan LM Studio (`:1234`).
- Loop mini plus tool FS/shell Kite (`read_file`, `write_file`, `edit_file`, `list`, `grep`, `bash`) dengan tool browser yang sama.
- **Selesai kalau:** skenario (a) dan (b) di Fase 4 berhasil dengan model lewat OpenRouter dan Ollama lokal.

### Fase 5: Permission engine (3–4 hari, paralel dengan Fase 4)
- `kite-perm`: klasifikasi, rules, remember, dan larangan mode bypass. Kartu approval yang indah dengan nilai persis.
- Tes tabel minimal 80 kasus: read, write in/out, shell aman/berbahaya, kirim, bayar.
- **Selesai kalau:** semua tes lolos, operasi read tidak pernah ditanya, operasi bayar tidak bisa di-remember, dan tidak ada approval ganda.

### Fase 6: Fitur kelas Aside (bertahap)
1. Memory: catatan Markdown + SQLite FTS5 yang di-expose sebagai tool MCP `memory_search` dan `memory_write`.
2. Skills: folder `SKILL.md` (format Claude) yang diinjeksi ke agent lewat `--add-dir` atau `.claude/skills`.
3. Ekstensi (eksperimen): Chrome runtime CEF, sideload folder unpacked. Uji 1Password dan Bitwarden lebih dulu.
4. Import cookie dan sesi dari Chrome/Arc. Passkey dan autofill sistem.
5. Automations: rutinitas terjadwal yang menjalankan agent dengan prompt tertentu.
6. Computer use (opsional): AX API + CGEvent sebagai tool MCP.

### Fase 7: Rilis (2–3 hari)
- Bundle, codesign, notarize, Sparkle, ikon, onboarding singkat (pilih agent dan folder default).
- Rotasi log, pembersihan sesi, dan crash reporter lokal.
- **Selesai kalau:** DMG terinstall di Mac bersih dan semua target footprint di §3.6 tercapai.

Estimasi total MVP (Fase 0–5, 4b, dan 7): sekitar **5–6 minggu** kerja fokus. Fase 6 menyusul.

---

## 6. Strategi eksekusi dengan multi-agent

- Fase 0 dikerjakan oleh satu agent dulu (fondasi harus konsisten).
- Setelah itu, jalur paralel di worktree terpisah:
  - A: `kite-web` + Fase 1
  - B: `ui/` + Fase 2
  - C: `kite-mcp` + `assets/automation`
  - D: `kite-perm` (+ tes)
  - E: `kite-agents`
- Integrasi dilakukan oleh agent utama di akhir setiap fase. Setiap jalur wajib menyertakan tes dan demo.

## 7. Risiko & mitigasi

| Risiko | Mitigasi |
|---|---|
| zgx API berubah | Pin commit dan vendor. Upgrade hanya dengan sengaja. |
| CEF berat dan update besar tiap rilis Chromium | Pin versi CEF, ikuti rilis stabil per bulan, ukur RAM di CI setiap upgrade |
| Widevine dan ekstensi belum ada di MVP | Widevine lewat castLabs EVS setelah MVP. Ekstensi sebagai eksperimen di Fase 6. |
| NSView CEF tidak ikut animasi shader zgx | Animasi berat hanya di chrome UI. Area web memakai transisi layer sederhana (cara yang sama dengan Ask: web view dijadikan "lubang"). |
| Adapter ACP untuk Claude/Codex tertinggal versi | Claude dan Codex memakai protokol langsung (stream-json / app-server), ACP hanya untuk agent lain |
| Perbedaan semantik permission antar agent | Semua diarahkan ke `kite-perm`, mode bypass dilarang, ditambah tes per driver |
| Passkey untuk browser pihak ketiga perlu entitlement Apple | Ajukan entitlement lebih awal. Sementara itu login biasa dulu. |

## 8. Keputusan yang perlu dikonfirmasi

1. ~~Engine~~ **Diputuskan:** CEF.
2. **Platform:** macOS dulu (Apple Silicon). Windows tetap mungkin nanti karena engine-nya CEF.
3. ~~Nama~~ **Diputuskan:** Kite (sementara).
4. ~~Provider model~~ **Diputuskan:** agent terinstall + provider OpenAI-compatible (Fase 4b).
