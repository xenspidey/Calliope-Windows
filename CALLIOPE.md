# Calliope for Windows

This is Brian's fork of [Handy](https://github.com/cjpais/handy) (MIT): local, offline dictation, plus **Jarvis mode**. It is the desktop sibling of [Calliope-Voice](https://github.com/xenspidey/Calliope-Voice) on Android.

## What it does

- **Dictate anywhere** (Handy, unchanged): press `Ctrl+Space`, talk, and press again. The text is typed into whatever has focus. Pick **Parakeet V2** under Models, which is the same engine as the phone.
- **Talk to Jarvis**: press `Ctrl+Alt+Space`, talk, and press again. Your words go to Jarvis (the Hermes agent on xen-jarvis) instead of being typed.
  - **Replies:** when the default output is a **Bluetooth headset**, Jarvis talks back using a Windows voice. Otherwise the reply appears as text in a small panel at the bottom right. Settings → Jarvis can force voice or text.
  - **Follow-ups:** questions within 10 minutes continue the same conversation. "That's all for now, Jarvis" ends it.
  - **Interrupting:** pressing either hotkey while Jarvis talks stops the speech. If a reply takes more than 6 seconds, Jarvis says "One moment, sir".
  - **Permission rule:** the same rule as the phone is sent with every turn. Non-destructive tasks just get done. Anything else is read back and waits for your yes.

## Setup

1. Install `Calliope_<version>_x64-setup.exe` from Releases. After that it updates itself.
2. Settings → Models: download **Parakeet V2**.
3. Settings → Jarvis: the server is `http://xen-jarvis:8642` (at home, or over Tailscale when away). The key is read from `%USERPROFILE%\Documents\jarvis-api-key.txt` by default. You can paste one instead, and it's stored only in Calliope's local app data. Press **Test connection**.

## Where the changes are

The Jarvis changes stay in a few files so that upstream merges stay easy:

| File | Change |
|---|---|
| `src-tauri/src/jarvis/` | All Jarvis logic: Hermes client, speech, Bluetooth check, reply panel, commands |
| `src-tauri/src/actions.rs` | `jarvis` flag on `TranscribeAction`: hand text to Jarvis instead of pasting; stop speech on any hotkey start |
| `src-tauri/src/settings.rs` | Default `jarvis` binding |
| `src-tauri/src/lib.rs` | Module, state init, `jarvis_*` commands routed outside the generated bindings |
| `src-tauri/src/transcription_coordinator.rs` | `jarvis` counts as a transcribe binding |
| `src/components/settings/jarvis/`, `src/jarvis/` | Jarvis settings page and reply panel |
| `src-tauri/tauri.conf.json` | Name, app id (`com.xenspidey.calliope`), own updater key and feed, no code signing |
| `.github/workflows/calliope.yml` (+ `version-override` in `build.yml`) | Windows build and release per push to `main` |

Jarvis settings live in their own store (`jarvis.json`), not in Handy's settings.

## Pulling in Handy updates

```bash
git remote add upstream https://github.com/cjpais/handy.git   # once
git fetch upstream && git merge upstream/main
```

Conflicts, if any, should be in the files above.

## Next

- An optional "Jarvis" wake word to start a hands-free conversation (greeting, talk loop, goodbye).
- Translations: Jarvis strings exist in English only, and other languages fall back to English.
