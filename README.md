# HomeGPT

Chat AI desktop (Windows) tanpa akun. Terhubung ke provider custom lewat API:
OpenAI-compatible atau Anthropic. Lihat [plan.md](plan.md) untuk rencana lengkap.

## Status

- [x] **M0** — Scaffold Tauri v2 + React + TypeScript + Vite + Tailwind v4, window frameless,
      token desain, font IBM Plex (self-host), icon Phosphor, shell (titlebar, rail, sidebar, chat).
- [x] **M1** — SQLite (`%APPDATA%\homegpt\homegpt.db`, migrasi berversi), API key terenkripsi
      Windows DPAPI, CRUD multi-provider & model, normalisasi base URL, tes koneksi, ambil daftar
      model, onboarding, pengaturan provider, pemilih model di Chat.
- [x] **M2** — Chat core: sesi (buat, ubah judul, hapus, pindah), streaming SSE dua protokol
      (OpenAI-compatible & Anthropic, reasoning + usage), Markdown GFM + highlight kode + tombol
      salin, pemilih model per sesi, Stop, Ulangi, edit pesan user, feedback 👍/👎.
- [x] **M3** — Agent tools (16 tool: file, terminal, web, todos), agent loop dengan tool call +
      hasilnya di transkrip, kartu tool + diff, izin di luar folder kerja (dialog satu klik),
      proteksi path sistem, halaman Aktivitas, pengaturan Perilaku (`confirm_dangerous`).
- [x] **M4** — Meter konteks (tiktoken o200k/cl100k + estimator, dikalibrasi usage asli per model),
      blokir saat prompt + cadangan jawaban melebihi context window, Compact (ringkasan map-reduce
      tanpa tools) → sesi lanjutan otomatis, sesi lama diarsipkan, ringkasan tampil sebagai blok
      yang bisa dilipat.
- [ ] M5 — Memory & profil
- [x] **M6** — Polish & installer: pencarian sesi, export/import/reset data, tab Data, perapihan UI/teks, build installer NSIS

## Menjalankan

Kebutuhan: Node 24+, Rust 1.77+, Visual Studio Build Tools (MSVC), WebView2.

```powershell
npm install
npm run tauri dev
```

Build installer Windows (NSIS):

```powershell
npm run tauri build
```

Backend Rust bisa di-cek terpisah dengan `cargo build` di folder `src-tauri`.

## Struktur

```
src/                    Frontend React (halaman, komponen, store, style)
  styles/tokens.css     Token desain: warna, radius, elevasi, tipografi, motion
  styles/app.css        Base + komponen dasar (btn, input, tab, row)
  components/           Titlebar, Rail, Sidebar (sesi), Logo, providers/ProviderForm
  components/chat/      Composer, MessageItem, Markdown (lazy chunk), ToolCard, TodoPanel
  components/chat/      ApprovalDialog, ContextMeter, CompactSummaryBlock, toolFormat
  pages/                OnboardingPage, ChatPage, SettingsPage, MemoryPage, ActivityPage
  pages/settings/       ProvidersTab, BehaviorTab, WorkDirSection
  lib/ipc.ts            Pembungkus invoke Tauri aman-browser + IpcError
  lib/chatIpc.ts        Command sesi/pesan + listener event chat
  lib/types.ts          Tipe DTO dari backend (camelCase)
  stores/               providers (boot/refresh), chat (sesi, pesan, stream), ui
src-tauri/              Backend Rust
  src/lib.rs            Setup builder, state Db + HttpState + ChatRuntime, daftar command
  src/commands.rs       Command provider/model, settings, folder default
  src/db/               Koneksi, migrasi (0001_init, 0002_chat, 0003_tools, 0004_context)
  src/providers/        types, URL, HTTP, SSE decoder, dialect (body + akumulator), stream
  src/chat/             store (sesi/pesan), messages (riwayat→provider), resolve, runner (agent loop), commands
  src/chat/             tokens (tiktoken + kalibrasi), context (status sesi), compact (ringkasan map-reduce)
  src/tools/            policy (izin path), fs (10 tool file), shell (terminal + proses latar),
                        web (fetch_url), todos (set_todos), registry (skema + dispatch), activity (log)
  src/vault.rs          Enkripsi API key (DPAPI Windows)
  src/window.rs         Command window_action (minimize, maximize, close)
  src/tests.rs          Tes backend (vault, CRUD, cascade, validasi)
  src/tests_stream.rs   Tes streaming SSE end-to-end ke server lokal (OpenAI, Anthropic, cancel)
  src/tests_tools.rs    Tes tool end-to-end (fs, terminal, timeout, proses latar, guardrail izin)
  src/tests_compact.rs  Tes compact end-to-end (sesi lanjutan, arsip, map-reduce) + status konteks
assets/icon.png         Sumber icon (512px)
plan.md                 Rencana arsitektur, desain, milestone
```

## Data lokal

- Database: `%APPDATA%\homegpt\homegpt.db` (SQLite, WAL, foreign key ON).
- API key: disimpan sebagai blob terenkripsi Windows DPAPI; UI hanya menerima 4 karakter terakhir.
- Pengaturan: `work_dir` (folder kerja), `onboarded`.

## Tes

```powershell
cd src-tauri; cargo test      # 82 tes: provider, vault, chat, SSE/stream, izin, tool, token/context/compact
npm run build                 # tsc --noEmit + vite build
```

## Prinsip desain

Dark mode dengan satu aksen (burnt ochre `#c9682f`), netral hangat, tanpa gradien, tanpa
glow, tanpa emoji. Radius 4/6/8, shadow netral, motion hanya warna. Detail di `plan.md` §1.
