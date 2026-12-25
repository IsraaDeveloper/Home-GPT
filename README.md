# HomeGPT

Chat AI desktop (Windows) tanpa akun. Terhubung ke provider custom lewat API:
OpenAI-compatible atau Anthropic. Lihat [plan.md](plan.md) untuk rencana lengkap.

## Status

- [x] **M0** — Scaffold Tauri v2 + React + TypeScript + Vite + Tailwind v4, window frameless,
      token desain, font IBM Plex (self-host), icon Phosphor, shell (titlebar, rail, sidebar, chat).
- [x] **M1** — SQLite (`%APPDATA%\homegpt\homegpt.db`, migrasi berversi), API key terenkripsi
      Windows DPAPI, CRUD multi-provider & model, normalisasi base URL, tes koneksi, ambil daftar
      model, onboarding, pengaturan provider, pemilih model di Chat.
- [ ] M2 — Chat core
- [ ] M3 — Agent tools
- [ ] M4 — Context & compact
- [ ] M5 — Memory & profil
- [ ] M6 — Polish & installer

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
  components/           Titlebar, Rail, Sidebar, Logo, providers/ProviderForm
  pages/                OnboardingPage, ChatPage, SettingsPage, MemoryPage, ActivityPage
  pages/settings/       ProvidersTab, WorkDirSection
  lib/ipc.ts            Pembungkus invoke Tauri yang aman di browser + error IpcError
  lib/types.ts          Tipe DTO dari backend (camelCase)
  stores/               providers (boot/refresh), ui (view, sidebar, intent)
src-tauri/              Backend Rust
  src/lib.rs            Setup builder, state Db + HttpState, daftar command
  src/commands.rs       Command provider/model, settings, folder default
  src/db/               Koneksi, migrasi (0001_init.sql)
  src/providers/        types + validasi, normalisasi URL, HTTP (tes koneksi, daftar model), store
  src/vault.rs          Enkripsi API key (DPAPI Windows)
  src/window.rs         Command window_action (minimize, maximize, close)
  src/tests.rs          Tes integrasi backend (vault, CRUD, cascade, validasi)
assets/icon.png         Sumber icon (512px)
plan.md                 Rencana arsitektur, desain, milestone
```

## Data lokal

- Database: `%APPDATA%\homegpt\homegpt.db` (SQLite, WAL, foreign key ON).
- API key: disimpan sebagai blob terenkripsi Windows DPAPI; UI hanya menerima 4 karakter terakhir.
- Pengaturan: `work_dir` (folder kerja), `onboarded`.

## Tes

```powershell
cd src-tauri; cargo test      # 15 tes: URL, error provider, vault/DPAPI, CRUD, cascade
npm run build                 # tsc --noEmit + vite build
```

## Prinsip desain

Dark mode dengan satu aksen (burnt ochre `#c9682f`), netral hangat, tanpa gradien, tanpa
glow, tanpa emoji. Radius 4/6/8, shadow netral, motion hanya warna. Detail di `plan.md` §1.
