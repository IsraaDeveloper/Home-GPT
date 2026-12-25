# HomeGPT

Chat AI desktop (Windows) tanpa akun. Terhubung ke provider custom lewat API:
OpenAI-compatible atau Anthropic. Lihat [plan.md](plan.md) untuk rencana lengkap.

## Status

- [x] **M0** — Scaffold Tauri v2 + React + TypeScript + Vite + Tailwind v4, window frameless,
      token desain, font IBM Plex (self-host), icon Phosphor, shell (titlebar, rail, sidebar, chat).
- [ ] M1 — Database, provider, onboarding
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
  components/           Titlebar, Rail, Sidebar, Logo
  pages/                ChatPage, PlaceholderPage
  lib/ipc.ts            Pembungkus invoke Tauri yang aman di browser
src-tauri/              Backend Rust
  src/lib.rs            Setup builder + command app_info
  src/window.rs         Command window_action (minimize, maximize, close)
  tauri.conf.json       Konfigurasi jendela frameless + bundle
assets/icon.png         Sumber icon (512px)
plan.md                 Rencana arsitektur, desain, milestone
```

## Prinsip desain

Dark mode dengan satu aksen (burnt ochre `#c9682f`), netral hangat, tanpa gradien, tanpa
glow, tanpa emoji. Radius 4/6/8, shadow netral, motion hanya warna. Detail di `plan.md` §1.
