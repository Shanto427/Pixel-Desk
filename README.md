<div align="center">

<img src="docs/assets/header.svg" alt="Pixel Desk — Secure Remote Support by Pixel Web" width="100%"/>

<br/>

[![Build](https://img.shields.io/github/actions/workflow/status/Shanto427/Pixel-Desk/build-windows.yml?branch=main&style=for-the-badge&label=Windows%20Build&color=4F46E5)](https://github.com/Shanto427/Pixel-Desk/actions)
[![Platform](https://img.shields.io/badge/Platform-Windows%20x64-7C3AED?style=for-the-badge&logo=windows&logoColor=white)](#download)
[![Publisher](https://img.shields.io/badge/Publisher-Pixel%20Web-0EA5A4?style=for-the-badge)](#about)
[![License](https://img.shields.io/badge/License-AGPL--3.0-334155?style=for-the-badge)](#license)

### 🔐 Blur Privacy Mode &nbsp;•&nbsp; 🛡️ Protected Session Lock &nbsp;•&nbsp; 📋 Secure Paste &nbsp;•&nbsp; 🎙️ Voice Call

**Pixel Desk** is Pixel Web's professional remote-support app for Windows —
built on the open-source [RustDesk](https://github.com/rustdesk/rustdesk),
customized so client work can be done safely, with personal and payment
information kept out of the client's sight.

[⬇️ Download](#download) &nbsp;|&nbsp; [✨ Features](#features) &nbsp;|&nbsp; [🚀 How It Works](#how-it-works) &nbsp;|&nbsp; [🛠️ Build](#build-from-source) &nbsp;|&nbsp; [❓ FAQ](#faq)

</div>

<img src="docs/assets/divider.svg" width="100%"/>

## ✨ Features

| Feature | What it does |
|---|---|
| 🌫️ **Blur Privacy Mode** | Client sees work happening through a live blur — nothing readable. Controller sees clearly. Never a black screen. |
| 🔒 **Protected Session Lock** | While privacy mode is on, the client cannot disconnect from inside the app. Released only by the controller. |
| 📋 **Secure Paste** | Controller text is typed as keystrokes — never stored in the client's clipboard or Win+V history. |
| 📁 **File Copy-Paste** | Copy files/folders and paste with Ctrl+V, both directions. |
| 🎙️ **Two-Way Voice** | Talk during the session, including while blur is on. |
| 👤 **My Profile** | Set your display name, company, phone and logo — shown on the client side when connected. |
| 🆔 **One-Click Copy** | Copy ID + password together with one click. |
| 🖨️ **Remote Printer** | "Install Pixel Desk Printer" ticked by default in the installer. |
| 🖥️ **Adaptive Screen Fit** | The client's complete screen always fits the controller window, any size. |
| ✅ **All Permissions Ready** | Every work permission allowed by default — no per-session toggling. |

<img src="docs/assets/divider.svg" width="100%"/>

## ⬇️ Download

1. Open the latest successful run in [**GitHub Actions**](https://github.com/Shanto427/Pixel-Desk/actions).
2. Download the artifact **`Pixel-Desk-windows-x86_64`**.
3. Run **`Pixel-Desk-1.5.5-install.exe`** — it installs directly (one Windows UAC prompt).
4. Share the **ID + one-time password** shown in the app with the Pixel Web team.

> 💡 If Windows SmartScreen appears: **More info → Run anyway**. Publisher: **Pixel Web**.

<img src="docs/assets/divider.svg" width="100%"/>

## 🚀 How It Works

```text
Client PC                          Pixel Web (Controller)
─────────                          ──────────────────────
Install Pixel Desk        ───►     Connect with ID + password
Share ID + password                Turn ON Blur Privacy Mode
Screen blurs, logo shows  ◄───     Work safely — client sees
Voice call both ways      ◄──►     progress, never the details
Session released          ◄───     Turn OFF blur / disconnect
```

<img src="docs/assets/divider.svg" width="100%"/>

## 📖 Documentation

### How a session works

1. The client installs/runs `Pixel-Desk-<version>-x86_64.exe` once and
   accepts the one Windows UAC prompt. All work permissions are allowed by
   default (see below), so no per-session permission toggling is needed.
2. The client gives the controller their **ID and the one-time password**
   shown in the app — exactly like stock RustDesk.
3. The controller connects with that ID + password.

### Features

#### Blur privacy mode (not black screen)

The controller toggles Privacy Mode from the session toolbar
("Blur mode (Pixel Desk)"). On the client's Windows PC a live blur overlay
covers every monitor instead of a black screen:

- The client can see **where/what work is happening** through the blur
  (window/page changes, movement, progress), but **no text is readable** —
  card numbers, URLs and personal info stay unreadable. This is the
  acceptance criterion; blur/tint strength is tuned by named constants
  (`ACRYLIC_TINT_ABGR`, `BLUR_TINT_ALPHA`, `FALLBACK_TINT_ALPHA`) in
  `src/privacy_mode/win_blur.rs` and should be confirmed on a real Windows
  PC after the first build.
- The controller's capture excludes the overlay
  (`WDA_EXCLUDEFROMCAPTURE`), so the controller sees the desktop clearly.
- The Pixel Web logo and a status pill ("এই মুহূর্তে আপনার ডিভাইসে কাজ
  চলছে…" / "Protected session locked by Pixel Web — controller will
  release after work…") stay visible on the primary monitor. This is a
  visible privacy notice, not a stealth mode.
- Client local mouse/keyboard input is blocked while blur is on (same
  input hook as stock privacy mode).
- Requires Windows 10 version 19041+; older Windows falls back to the
  stock privacy-mode implementations.

#### Protected session lock

While blur/privacy mode is active, the client cannot disconnect the
session from inside the app: disconnect/close requests from the connection
manager (CM) window and tray are ignored, closing the Pixel Desk/CM window
does not end the session, and the client cannot switch privacy mode off
from the CM. The controller releases the lock by turning privacy mode off
or by disconnecting. **There is no fixed time cap** (by design decision);
the lock auto-releases if the controller connection is lost/dropped, so a
dead session never leaves the client locked.

This is **app-level only**. It does not — and cannot — block Windows
shutdown/restart, Task Manager (ending the process), or disconnecting the
network. The overlay notice tells the client the session is protected and
that the controller will release it after the work.

#### Secure paste (no clipboard record on the client)

Text copied on the controller's PC and pasted into the session with
**Ctrl+V** is typed into the client session as keystrokes
(RustDesk's "Send clipboard keystrokes"). It is **never written to the
client's clipboard**, including Windows Win+V clipboard history, so the
client cannot retrieve it later. The client's own pre-existing clipboard
content is left untouched.

- Text clipboard sync is disabled by default in both directions
  (host `enable-clipboard=N`, controller `disable_clipboard=Y`).
- The toolbar "Send clipboard keystrokes" button also works.
- Limitations: text only. Images copied on the controller do not paste.
  Very long text is typed character by character and can be slow; some
  apps/fields that block synthetic typing may not accept it. In legacy
  keyboard mode, an app that puts both file paths (as text) and files on
  the clipboard will type the paths instead of pasting the files
  (map keyboard mode, the default, distinguishes correctly).

#### File/folder copy-paste (both ways)

Copying files/folders on the controller and pasting with Ctrl+V in the
client's Explorer works, and so does copying on the client and pasting on
the controller. On Windows the file clipboard is gated by
`enable-file-transfer` (host) and `enable-file-copy-paste` (controller) —
both preset on — and is separate from the text clipboard options, so
secure paste does not break it. Ctrl+V distinguishes the two: clipboard
holds files/folders → normal file paste; clipboard holds text → typed as
keystrokes. Regular file transfer is also available.

#### Two-way voice call

Controller and client can talk both ways using RustDesk's voice call
(controller toolbar → chat/voice-call button). Voice calls from the
already-authenticated controller are **auto-accepted** by default, so
talking works while blur/privacy mode is on and the client's input is
blocked (they cannot click Accept). The blur overlay shows a
"Voice call active — you can talk now" indicator, and the CM window shows
the call state as usual. Audio is not muted by privacy mode or the input
block. The client PC needs a microphone and speaker/headset.

#### Default permissions

Allowed by default on install: mouse/keyboard, file transfer (including
file copy-paste), audio/voice, remote restart, block input, privacy/blur
mode. Off by default (not needed for this work; can be enabled in
settings): camera, terminal, session recording, TCP tunnel. Text clipboard
sync is off by design (secure paste above).

### Optional secrets

All secrets are **optional**. With none set, the build behaves like stock
RustDesk ID + one-time password. Set them in GitHub repo
Settings → Secrets and variables → Actions:

| Secret | Effect |
| --- | --- |
| `PIXEL_DESK_PRESET_PASSWORD` | Preset permanent password compiled into the EXE. Both passwords then work (preset + one-time). Changing the permanent password/ID in the app is disabled. |
| `PIXEL_DESK_ID_WHITELIST` | Comma-separated controller IDs; only those IDs may connect. |
| `CODE_SIGNING_CERT_BASE64` | Base64-encoded OV code-signing `.pfx`. Enables the optional signing step. |
| `CODE_SIGNING_CERT_PASSWORD` | Password for that `.pfx`. |

> **Warning — public repo + preset password:** this repo is public.
> GitHub Actions artifacts of a public repo can be downloaded by any
> logged-in GitHub user, and a compile-time preset password can be
> extracted from the EXE (`librustdesk.dll`) by anyone who has the file.
> Only set `PIXEL_DESK_PRESET_PASSWORD` if you accept that anyone with the
> EXE could recover it. The ID whitelist limits who can use it, but do
> not treat the preset password as a strong secret. Never commit a real
> password or whitelist ID to the repo.

### Publisher info, SmartScreen, and code signing

Version-resource/installer metadata is set properly: CompanyName/Publisher
**Pixel Web**, ProductName **Pixel Desk**, FileDescription
"Pixel Desk - Remote Support by Pixel Web".

Be aware: an **unsigned** EXE still shows **"Unknown publisher"** and a
SmartScreen warning ("Windows protected your PC") regardless of metadata.
Removing that requires an **OV code-signing certificate** (a few hundred
USD/year from a CA; Azure Artifact Signing is not available to
individuals/orgs in Bangladesh), and SmartScreen reputation then builds
over weeks/hundreds of installs — EV certificates no longer give instant
SmartScreen trust. If/when a certificate is available, set the two
`CODE_SIGNING_*` secrets above and the workflow signs the final EXE
automatically; without them the build succeeds unsigned.

### Building

- **GitHub Actions (normal route):** push to `main` (patch/assets/workflow
  changes) or run the "Build Pixel Desk (Windows x64)" workflow manually.
  Download the `Pixel-Desk-windows-x86_64` artifact — it contains
  `Pixel-Desk-<version>-x86_64.exe` (portable/self-extracting; also acts
  as the installer).
- The workflow adapts upstream's Windows Flutter build: a bridge job
  (Flutter 3.22.3 + flutter_rust_bridge_codegen), a
  RustDeskTempTopMostWindow job (`WindowInjection.dll`, needed by the
  fallback privacy modes), and the Windows x64 build job (Flutter 3.24.5,
  Rust 1.75, vcpkg). First run may need small path fixes — verify the
  artifact contains the EXE and that `WindowInjection.dll` was bundled
  (the workflow asserts this before packing).

### Regenerating the patch

After changing the local RustDesk checkout (branch `pixel-desk` based on
the pinned commit):

```bash
scripts/regenerate-patch.sh ~/workspace/rustdesk
```

This writes `patches/pixel-desk.patch` (binary diff, submodule excluded).
Verify it applies to a pristine checkout before pushing:

```bash
git clone https://github.com/rustdesk/rustdesk /tmp/verify
cd /tmp/verify && git checkout 8fb3cfc846f36ec0c4d9b42a0208fd3a007eb36c
git apply --check /path/to/pixel-desk-repo/patches/pixel-desk.patch
```

### Known limitations

- Windows x64 client/controller only (this build). Blur overlay needs
  Windows 10 19041+.
- The blur overlay cannot cover the UAC secure desktop or the Windows
  lock screen; if those appear, the client may briefly see that system
  screen (not the desktop content). Multi-monitor and resolution changes
  during blur are handled best-effort (one overlay window per monitor at
  turn-on time).
- Protected lock is app-level only (see above).
- Secure paste is text-only and types at keystroke speed.
- The logo asset is 240×80 px; a higher-resolution/SVG logo would look
  sharper on the overlay.
- Public RustDesk relay can be slower than a private server.

<img src="docs/assets/divider.svg" width="100%"/>

## ❓ FAQ

<details>
<summary><b>Is the client screen black during privacy mode?</b></summary>
<br/>
No — it is blurred. The client can see where work is happening and its
progress, but no text, URL or number is readable.
</details>

<details>
<summary><b>Can the client disconnect during protected work?</b></summary>
<br/>
Not from inside the app while privacy mode is on. The controller releases
the lock. The lock auto-releases if the controller connection is lost.
It cannot block Windows shutdown, Task Manager or power off.
</details>

<details>
<summary><b>Does pasted text stay on the client's PC?</b></summary>
<br/>
No. Secure paste types text as keystrokes; it is never written to the
client's clipboard or Win+V history.
</details>

<details>
<summary><b>Which servers are used?</b></summary>
<br/>
The public RustDesk rendezvous/relay servers. No custom server is required.
</details>

<img src="docs/assets/divider.svg" width="100%"/>

## 🛠️ Build From Source

The full modified source lives in this repository. Windows builds run on
GitHub Actions (`.github/workflows/build-windows.yml`): upstream RustDesk is
checked out at a pinned commit, `patches/pixel-desk.patch` is applied, and
the Windows x64 installer EXE is produced as the
`Pixel-Desk-windows-x86_64` artifact.

- Upstream: `rustdesk/rustdesk` @ `8fb3cfc846f36ec0c4d9b42a0208fd3a007eb36c`

## 📄 License

AGPL-3.0, same as RustDesk. The patch in `patches/` is the complete
corresponding source change; upstream source is public.

## 🏢 About

**Pixel Desk** — Remote Support by **Pixel Web**
<br/>
*Build • Grow • Succeed Online*

<div align="center">
<img src="docs/assets/divider.svg" width="100%"/>
<br/>
<sub>Made with ❤️ by Pixel Web</sub>
</div>
