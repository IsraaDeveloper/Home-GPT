# HomeGPT — Desktop AI Client

Aplikasi chat AI desktop (Windows) tanpa akun. Koneksi ke provider custom lewat API
(OpenAI-compatible atau Anthropic), lengkap dengan agent tool-use (baca/tulis file,
terminal), memory, profil user, dan compact context.

Stack: **Tauri v2 + React 19 + TypeScript + Vite + Tailwind v4** (CSS-first theme) + **SQLite**.
Environment sudah diverifikasi: Node 24, Rust 1.100 (msvc), VS 2022 Build Tools, WebView2 159.

---

## 1. Prinsip desain

Dark mode oleh keputusan produk (app dipakai lama, malam, banyak kode) — bukan default.
Semua aturan di bawah adalah constraint keras; tiap milestone di-audit terhadap checklist
anti-slop di §2 sebelum dianggap selesai.

### 1.1 Token warna (semua lewat CSS variables, bukan class Tailwind default)

| Token | Value | Catatan |
|---|---|---|
| `--bg` | `#0F0F11` | off-black, bukan `#000`; netral sedikit hangat |
| `--surface-1` | `#161618` | sidebar, panel |
| `--surface-2` | `#1C1C1F` | card datar, input |
| `--surface-3` | `#232327` | popover, menu (level tertinggi = paling terang) |
| `--line` | `#2A2A2E` | hairline border default |
| `--line-strong` | `#3A3A40` | border fokus/seksi penting |
| `--text` | `#ECECEF` | off-white, ±13:1 terhadap `--bg` |
| `--text-2` | `#A7A7AE` | body sekunder, ±7:1 |
| `--text-3` | `#72727A` | metadata saja (timestamp, hint kecil) |
| `--accent` | `#C9682F` | burnt ochre. **Satu-satunya aksen.** Ramp: `accent-300 #E08B55`, `accent-500 #C9682F`, `accent-600 #A85423` |
| `--ok` | `#4E9A5F` | hijau warm, sudah diturunkan ke temperature palette |
| `--warn` | `#C9974B` | |
| `--err` | `#D9564B` | |
| `--sel` | `rgba(201,104,47,.22)` | warna selection teks |

- Aksen dipakai ±5–10% dari permukaan: tombol primer, link, indikator konteks, dot state.
- Larangan: hue 250–300 (indigo/violet/"vibecode purple"), cyan-on-black "terminal",
  cream+sage, gradien lintas-hue, warna semantik Tailwind mentah.
- Status state dibedakan dulu oleh teks/icon, warna sekunder.

### 1.2 Tipografi

- UI: **IBM Plex Sans** (self-host via `@fontsource`, offline). Mono: **IBM Plex Mono**
  untuk kode, output terminal, path, angka meter (pakai `font-variant-numeric: tabular-nums`).
- Skala: 12 (label) / 13 (UI default) / 14 (body chat) / 16 / 20 / 24. Jump antar step nyata.
- Heading 600–700 (bukan cuma 600 di semua tempat), **sentence case**, letter-spacing normal
  (tidak ada tracking-tight di bawah 20px, tidak ada uppercase-tracked eyebrow).
- Body chat `line-height: 1.65`, measure ±72ch. Tidak ada teks di dalam gradien, tidak ada
  text-shadow.

### 1.3 Radius, border, elevation

- Radius tunggal kecil: `4px` (kontrol, input, chip), `6px` (panel, code block), `8px` (modal/menu).
  Tidak ada `rounded-2xl` ke atas, tidak ada pill kecuali memang badge status.
- Sudut tidak bertabrakan: inner radius = outer − padding, atau elemen dalam kotak.
- Elevasi 3 level: (0) datar, (1) border hairline saja, (2) popover: border +
  `0 2px 8px rgba(0,0,0,.45)`, (3) modal: border + `0 10px 30px rgba(0,0,0,.55)`.
  Shadow selalu netral, tidak berwarna, tidak ada glow.
- Seksi dipisah pakai border hairline / perubahan warna surface / spasi — bukan bayangan,
  bukan stripe aksen, bukan divider dekoratif.

### 1.4 Icon

- **`@phosphor-icons/react`**, weight `regular` (16px untuk inline/UI, 20px untuk nav),
  warna `currentColor`. Tidak pernah dibungkus kotak/tile berwarna.
- **Tidak ada emoji** di mana pun: bukan untuk button, heading, list, state, nama provider,
  atau commit-message AI. "Delete" pakai icon `Trash`, "Model" pakai icon yang relevan, dst.
- Tidak ada icon sparkle/bintang "AI". Logo app: mark geometris sederhana satu warna.

### 1.5 Motion

- Hanya transisi `background-color`, `border-color`, `opacity`, `color`; 140ms
  `cubic-bezier(.2,.7,.3,1)`. Tidak ada `transform: scale`/`translate-y` hover, tidak ada
  spring, tidak ada animasi scroll-reveal, tidak ada pulse halo, tidak ada blob idle.
- Yang boleh beranimasi karena fungsional: caret streaming, spinner loading (statis-rotasi
  pelan), progress ring konteks, expand tool output (tinggi, 140ms).
- Hormati `prefers-reduced-motion`: semua non-fungsional mati.

### 1.6 Komponen & layout

- Shell 3 pane: rail ikon (48px) · daftar session (260px, resizable) · thread.
- Topbar compact 44px, custom titlebar frameless: drag region + kontrol window
  (min/max/close icon Phosphor), bukan traffic-light palsu.
- Pesan user: blok `--surface-2` datar rata kiri dengan label "Kamu" kecil.
  Pesan assistant: teks langsung tanpa kotak. Jangan membuat semua hal jadi card.
- Tool call = baris kompak bergaya list (icon + command mono + status) yang bisa di-expand
  ke panel output. Diff: prefix `+/-` dengan tint 8% + border kiri 2px satu warna.
- Empty state: 1–2 baris instruksi aksi berikutnya + tombol aksi nyata.
  Tidak ada icon outline besar di tengah dalam kotak dashed.
- Tidak ada glassmorphism/backdrop-blur (kecuali topbar sticky boleh solid, bukan blur),
  tidak ada badge "New/Beta", tidak ada skeleton shimmer (pakai state "Memuat…" biasa),
  tidak ada toast gradient.

### 1.7 Copy (Bahasa Indonesia)

- Sentence case untuk label, tombol, heading. Kalimat pendek, langsung ke aksi:
  "Simpan & masuk", "Tes koneksi", "Compact konteks", "Provider tidak mengembalikan model".
- Dilarang: puffery ("supercharge", "seamless"), "bukan sekadar X, tapi Y", triad ritmis,
  em-dash di string UI, emoji, helper text yang mengulang label, "Great question!".

---

## 2. Checklist audit anti-slop (jalankan tiap akhir milestone)

Screenshot tiap layar (onboarding, chat kosong, chat berisi + tool call, settings, memory,
compact banner), lalu cek:

1. Ada gradien / glow / shadow berwarna / blur dekoratif? → harus 0.
2. Ada hue 250–300 dipakai aksen? → 0.
3. Ada emoji sebagai icon? → 0.
4. Icon di dalam tile/wadah berwarna? → 0.
5. Radius > 8px atau campur 3+ skala? → 0.
6. Heading uppercase tracked / eyebrow dekoratif? → 0.
7. Hover mengubah scale/position? → 0 (hanya warna).
8. Kontras body ≥ 7:1, secondary ≥ 4.5:1? (ukur, bukan kira)
9. Card dalam card tanpa alasan semantik? → 0.
10. Divider/stripe dekoratif yang tidak membawa info? → 0.
11. Font Inter/Geist/Space Grotesk? → 0.
12. Copy puffering / title-case semua heading / em-dash? → 0.
13. `transition-all` atau durasi sama untuk semua? → property-specific, timing scale.
14. Empty state generik "No data yet" dengan icon besar? → ganti instruksi aksi.

Aturan: 1 temuan tak terjelaskan = perbaiki. Akumulasi temuan = milestone belum selesai.

---

## 3. Arsitektur

```
┌──────────────── WebView (React) ────────────────┐
│ UI · stores(zustand) · markdown · tool cards     │
│ invoke(commands) ◄──events── listen()            │
└───────────────────────┬──────────────────────────┘
┌───────────────────────┴── Rust (src-tauri) ──────┐
│ commands.rs   dispatcher IPC                      │
│ providers/    openai.rs · anthropic.rs · sse.rs   │
│ agent/        loop.rs · prompt.rs · tokens.rs     │
│               compact.rs                          │
│ tools/        registry.rs · fs.rs · shell.rs      │
│               web.rs · memory.rs · todos.rs       │
│ security.rs   allowed roots · path guard          │
│ db/           rusqlite + migrations               │
│ vault.rs      DPAPI encrypt/decrypt api key       │
└───────────────────────────────────────────────────┘
        SQLite: %APPDATA%\homegpt\homegpt.db
        Log:    %APPDATA%\homegpt\logs\
```

Prinsip: API key dan HTTP **tidak pernah** menyentuh WebView. Semua tool dieksekusi Rust.
Streaming pakai event Tauri, bukan polling.

### 3.1 Dependensi

- Rust: `tauri` 2, `rusqlite` (bundled, + FTS5), `reqwest` (rustls, stream), `tokio`,
  `serde`, `thiserror`, `uuid`, `chrono`, `tiktoken-rs`, `trash` (Recycle Bin),
  `windows` (DPAPI `CryptProtectData`), `dirs`, `globset`, `ignore` (walk grep cepat).
- JS: `react` 19, `typescript`, `vite`, `tailwindcss` 4, `zustand`,
  `@phosphor-icons/react`, `@fontsource/ibm-plex-sans` + `ibm-plex-mono`,
  `react-markdown`, `remark-gfm`, `@shikijs/rehype` (beban bundle dicek di M2; fallback
  `highlight.js`), `@tauri-apps/api`.

### 3.2 Skema DB (inti)

```sql
providers(id, name, protocol TEXT CHECK(protocol IN ('openai','anthropic')),
          base_url, api_key_enc BLOB, headers_json, created_at)
models   (id, provider_id FK, model_id, display_name,
          context_window INT, max_output INT, supports_vision BOOL, is_default BOOL)
sessions (id, title, model_id FK, created_at, updated_at,
          parent_session_id NULL FK, compacted_into NULL FK, status TEXT)  -- active|archived
messages (id, session_id FK, role, created_at, tokens_est INT, feedback INT NULL)
parts    (id, message_id FK, kind TEXT,                          -- text|reasoning|tool_call
          content TEXT, tool_status TEXT, tool_duration_ms INT)
memories (id, kind TEXT,              -- fact|preference|correction|project
          content TEXT, pinned BOOL, created_at, last_used_at, use_count INT)
memories_fts  (FTS5 virtual table, synced via trigger)
profile  (id=1, body TEXT, updated_at)
profile_versions (id, body, created_at, reason)
activity (id, session_id, ts, tool, args_json, ok BOOL, summary TEXT)
settings (key, value)
```

### 3.3 Kontrak IPC

Commands: `providers_{list,upsert,delete,test}` · `models_{list,upsert,delete}` ·
`sessions_{list,create,rename,delete,get}` · `messages_list` · `chat_send` · `chat_stop` ·
`chat_regenerate` · `compact_run` · `memories_{list,upsert,delete,search}` ·
`profile_{get,set,rollback}` · `activity_list` · `settings_{get,set}` ·
`pick_folder` · `reveal_in_explorer` · `token_count`.

Events: `chat:start {messageId}` · `chat:delta {text}` · `chat:reasoning {text}` ·
`chat:toolstart {id,tool,args}` · `chat:toolresult {id,ok,preview}` · `chat:done {usage}` ·
`chat:error {code,msg,retryable}` · `context:update {used,total,blocked}` ·
`session:compacted {oldId,newId}` · `activity:push`.

---

## 4. Provider & onboarding

- **Protokol**:
  - OpenAI-compatible: `POST {base}/chat/completions`, `Authorization: Bearer`,
    SSE `delta.content` / `delta.tool_calls` / `delta.reasoning_content`,
    `stream_options: {include_usage: true}` (fallback: estimasi lokal kalau provider menolak).
    Normalize base URL: buang trailing `/`, terima yang sudah `/v1`.
    Kompatibel untuk OpenRouter/Ollama/Groq/DeepSeek/local server.
  - Anthropic: `POST {base}/v1/messages`, header `x-api-key` + `anthropic-version: 2023-06-01`,
    SSE `content_block_delta` / `tool_use`, `max_tokens` wajib. Strip `/v1` ganda.
    Tool schema Anthropic: `input_schema` (json schema draft-compatible, tanpa field asing).
- **Onboarding wizard** (muncul hanya kalau DB kosong, bisa diakses ulang dari Settings):
  1. "Tambah provider" → pilih format: OpenAI-compatible / Anthropic (radio card datar).
  2. Nama provider + Base URL + API Key (input type password, toggle lihat, tersimpan
     terenkripsi DPAPI, tidak pernah dikirim ke renderer).
  3. Model: Model ID + nama tampilan + **Context window** + **Max output tokens**
     (input angka, default sehat mis. 128000/8192, validasi rentang).
     Ada tombol "Ambil daftar model" (OpenAI `GET /models`; Anthropic tidak punya endpoint
     ini → tombol disabled dengan keterangan, isi manual).
  4. "Tes koneksi" → request 1 token "Balas OK"; tampilkan latency + error asli bila gagal.
  5. "Simpan & masuk". Di langkah folder kerja, user pilih folder default untuk izin tool
     lihat §5.
- Multi-provider: Settings → daftar provider, tambah/edit/hapus/test, urut; model dari semua
  provider muncul di picker chat dengan grup nama provider. Ganti model per session.

## 5. Agent & tools (mode full auto)

- **Loop**: kirim pesan → kumpulkan stream (teks + tool calls) → eksekusi tool (read-only
  paralel, mutasi berurutan) → kirim hasil tool sebagai role tool/user → ulang.
  Batas 24 iterasi, stop manual membatalkan request + child process (kill process tree).
- **Tool list** (schema JSON → diterjemahkan per protokol):
  - fs: `read_file(path, offset?, limit?)`, `write_file`, `edit_file(path, old, new)`
    (return diff), `list_dir`, `glob`, `grep(pattern, path, include?)`, `create_dir`,
    `move_path`, `delete_path` (ke Recycle Bin via `trash`), `file_info`,
    `reveal_in_explorer`, `open_path_default`.
  - shell: `run_command(command, shell?, cwd?, timeout_s?)` default PowerShell, tangkap
    stdout+stderr, potong 40KB tengah-preserve, exit code; `start_process`, `poll_process`,
    `kill_process` untuk server.
  - web: `fetch_url` (teks, potong).
  - tugas: `set_todos(list)` → checklist terlihat di UI thread.
  - memori: `save_memory`, `forget_memory`, `read_profile`, `update_profile`, `memory_search`.
- **Guardrail full-auto** (`security.rs`):
  - **Root otomatis**: onboarding menawarkan folder kerja (default `D:\Project` kalau ada,
    fallback `%USERPROFILE%\Documents` / `Desktop`). Root itu jadi `allowed_roots`.
    User tidak perlu mengurus ini manual; bisa diubah di Settings → Folder diizinkan.
  - Di dalam root: langsung jalan. Di luar root: **baca diizinkan** untuk folder umum
    (Documents, Downloads, Desktop, drive data user) tanpa bertanya, sedangkan **tulis,
    hapus, move, dan terminal di luar root** minta izin sekali klik (event `tool:approve`,
    auto-tolak setelah 5 menit).
  - **Selalu ditolak** (tak bisa dibuka lewat UI): `C:\Windows`, `C:\Program Files*`,
    `C:\ProgramData`, hive Registry, folder app sendiri & `%APPDATA%\homegpt`,
    system volume info. Path di-resolve dulu (symlink/junction, `..`, canonicalize)
    sebelum dicek — anti path traversal.
  - Terminal: cek `cwd` terhadap aturan yang sama; command yang menyebut path sistem
    kritis ditolak; proses dijalankan lewat Job Object agar `stop` mematikan seluruh
    process tree.
  - Semua aksi dicatat ke `activity` dan tampil di halaman **Aktivitas** (filter tool/session).
  - Toggle global (Settings): `confirm_dangerous` default **off** (pilihan user), kalau on →
    hapus file & terminal minta konfirmasi.

## 6. Context window & compact

- **Sumber encoding**: `tiktoken-rs` dengan `o200k_base` + `cl100k_base` (dua yang dominan;
  `p50k`/`r50k` hanya untuk model lama dan otomatis jatuh ke estimator). Model yang tidak
  dikenali memakai estimator `chars/4 + 8` per pesan + overhead tools, lalu **dikoreksi**
  dengan `usage` asli provider tiap respons: `ratio = actual_prompt / estimated_prompt`
  disimpan per model (EMA) dan dipakai untuk request berikutnya. Jadi angka meter tetap
  akurat untuk provider yang tokenizernya beda (Gemini, Llama, dll).
- Perhitungan selalu menyertakan system prompt, profil, memori, definisi tool, seluruh
  history, dan lampiran sebelum request dikirim; biaya output direservasi `max_output`
  tapi meter menampilkan `used` saja.
- Event `context:update` → ring kecil di status bar: `37.1k / 128k`. Warna berubah di
  >80% (pakai token warn, bukan glow).
- **Ambang**: kalau estimated input + max_output > context_window → `chat:error blocked`,
  composer disabled, banner: "Context penuh. Compact untuk lanjut ke session baru."
- **Compact** (manual atau dari banner):
  1. Rangkum transkrip lama (tanpa tools) ke struktur tetap: objective · keputusan ·
     file/ubah penting · task belum selesai · konteks yang wajib diingat.
     Kalau transkrip > window model perangkum → map-reduce per 60% window.
  2. Insert ringkasan sebagai bagian awal session baru; session lama `archived`
     (tetap bisa dibaca, `compacted_into` ↔ `parent_session_id`).
  3. UI pindah ke session baru, judul "… (lanjutan)". Memory & profil ikut otomatis.
- Compact tidak menghapus apa pun; riwayat selalu utuh di DB.

## 7. Memory & self-improving profil

- **System prompt** (dibangun ulang tiap request, urutan tetap, hemat):
  `persona · gaya user (profile) · pinned memories · tool guidance · memory guidance`.
- **Profil user** = dokumen markdown pendek (≤ ~600 token): cara user bekerja, preferensi
  jawaban (panjang, bahasa, format), bencinya apa. AI meng-updatenya lewat `update_profile`
  hanya saat ada bukti berulang dari perilaku user, bukan satu kejadian. Tiap update simpan
  versi → halaman Profil bisa lihat diff + rollback.
- **Memory guidance** di prompt (bukan dipaksa tiap pesan): simpan fakta stabil tentang
  user/proyek/keputusan yang berguna lintas session; jangan simpan detail sekali-pakai;
  kalau user bilang "jangan inget ini" → hapus; kalau user mengoreksi → update.
- **Retrieval**: pinned + `use_count/last_used` teratas diinjeksi; sisanya via
  `memory_search` (FTS5). Halaman Memory: tambah/edit/pin/hapus + toggle "AI boleh
  menulis memori otomatis".
- **Feedback** tersimpan per pesan: dua tombol icon Phosphor (jempol atas & bawah) + alasan
  opsional. Saat ada feedback baru, panggil satu kali giliran evaluasi tanpa stream ke user:
  ringkas 20 feedback terakhir + profil sekarang → AI boleh memanggil `update_profile` atau
  `save_memory` kalau polanya jelas; kalau tidak, tidak ada yang diubah.

---

## 8. Halaman & rute

| Rute | Isi |
|---|---|
| `/onboarding` | Wizard §4 (hanya saat belum ada provider) |
| `/chat/:id?` | Rail · sidebar session · thread · composer · status bar (meter konteks, model) |
| `/settings` | Tab: Provider & model · Folder diizinkan (allowed roots) · Perilaku (`confirm_dangerous`, auto-memory) · Tampilan · Data (export/import/reset) |
| `/memory` | Daftar memori (cari, pin, edit, hapus) + toggle auto-memory; tab Profil: dokumen, riwayat versi + rollback |
| `/activity` | Log tool call: waktu, session, tool, argumen ringkas, OK/gagal, expand ke detail |

Export = file `.homegpt.json` (provider tanpa API key, session, memori, profil). Import = merge
dengan ID baru.

---

## 9. Milestone

| # | Isi | Definisi selesai |
|---|---|---|
| M0 | Scaffold Tauri 2 + React + TS + Tailwind 4, window frameless, font, tokens §1, set icon + shell kosong | `tauri dev` jalan, font & token terpasang, screenshot shell lolos audit §2 |
| M1 | DB + migrasi, vault DPAPI, CRUD provider/model, tes koneksi, onboarding, Settings provider | Bisa simpan 2 provider (OpenAI + Anthropic), tes koneksi nyata, API key tersimpan terenkripsi |
| M2 | Chat core: session, streaming dua protokol, markdown + code highlight, model picker, stop/regenerate | Streaming tampil token demi token di dua protokol; markdown tabel/kode rapi; session tersimpan |
| M3 | Agent tools fs + shell + web + todos, tool card + diff, allowed roots, halaman Aktivitas | Perintah "buat folder X lalu tulis file Y lalu jalankan Z" selesai end-to-end; di luar root minta izin; semua tercatat |
| M4 | Token meter, blokir saat penuh, compact → session baru (map-reduce bila perlu) | Mengisi context sampai penuh → blokir → compact → session baru dengan ringkasan, session lama archived |
| M5 | Memory (tool + FTS + halaman), profil + versi + rollback, feedback → evaluasi | "Ingat saya lebih suka jawaban singkat" tersimpan; session lain memakainya; rollback profil bekerja |
| M6 | Polish: pencarian session, export/import, error state, empty state, audit §2 semua layar, `tauri build` installer | Installer `.msi`/NSIS terbangun; tidak ada temuan audit yang belum terjelaskan |

Tiap milestone diakhiri satu commit + `git push origin main` (§12).

## 10. Di luar cakupan awal

MCP server, embedding/vector DB, scheduled tasks, browser automation, voice, Responses API
OpenAI, OAuth akun. Tidak ada akun/login.

## 11. Keputusan yang sudah diambil

- **Allowed roots**: root otomatis dari folder kerja onboarding (default `D:\Project` bila
  ada). Di luar root: baca bebas di folder user, tulis/hapus/terminal minta izin. Sistem
  kritis selalu ditolak. Detail di §5.
- **Token meter**: `tiktoken-rs` (o200k + cl100k) + estimator `chars/4` yang dikalibrasi
  `usage` asli per model (EMA). Detail di §6.
- **WebView2**: sudah tersedia di mesin ini; installer tetap bundling bootstrapper.

## 12. Git & rilis (setiap milestone)

- Remote: `origin` → `https://github.com/IsraaDeveloper/Home-GPT` (branch `main`, sudah
  berisi `LICENSE` MIT + `.gitignore` bawaan GitHub).
- Mulai M0: `git init` di folder proyek, `git pull origin main` (biar LICENSE terbawa),
  lalu commit per milestone dengan pesan `m0: scaffold …`, `m1: provider & onboarding …`, dst.
- Setelah tiap milestone lolos definisi selesai + audit §2: `git push origin main`.
  Kalau push ditolak karena non-fast-forward (remote berubah), `git pull --rebase` dulu;
  kalau butuh kredensial, minta user login/isi token (tidak disimpan di repo).
- Jangan commit `node_modules`, `target`, `dist`, file .db, atau API key.

