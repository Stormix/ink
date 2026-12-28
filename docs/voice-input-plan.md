# Voice input in Ink

Status: approved on 2026-12-25 and built. All five milestones are on `main`. Not yet tested with a real microphone, on a Mac or as an installed release. Test results, build settings and risks were corrected after approval.

Press a microphone button in the chat composer, talk, and get the text in your draft to review before sending. Speech is transcribed on your computer. This copies how T3 Code works, at commit `8582625e74`.

## What T3 Code does

1. It records 16 kHz mono audio in 100 ms chunks. Recording starts before the model has loaded, so the first words aren't lost.
2. A small model, Silero, finds the speech and drops the silence.
3. [transcribe.cpp](https://github.com/handy-computer/transcribe.cpp) 0.6.0 (MIT) transcribes while you talk. The default model is Parakeet Unified English 0.6B, a 731 MB download.
4. The engine runs in its own process. If the native code hangs or crashes, T3 kills that process and stays open.
5. When you stop, T3 cleans up the text and adds it to your draft. The composer doesn't show partial text while you talk.

T3's docs still mention a five-minute limit, but the code dropped it on 2026-12-10. Ink won't have one either.

## What we checked

The engine's official Rust crate, `transcribe-cpp` 0.6.0, builds and works on Windows. I tested it outside this repo with the model T3 had already downloaded, on a Ryzen 9 9950X3D while other builds were running. These results use the build settings Ink can ship, for an 11 s recording.

| Processor threads | One pass after Stop | Streaming, total work | Streaming, wait after Stop |
| --- | --- | --- | --- |
| 16 | 0.33 to 0.54 s | 1.9 s | 0.3 s |
| 4 | 0.51 to 0.60 s | 3.0 s | 0.4 s |
| 2 | 0.95 to 0.99 s | 5.3 s | 0.9 s |

The model loads in about 0.25 s. The test program is 4.7 MB and needs no extra DLLs. A clean build takes about 2.5 minutes. With T3's prebuilt GPU libraries on an RTX 4080, one pass took 0.06 to 0.07 s.

A synthetic voice reading a design request came back as: "Make the header 24 pixels tall, and align the buttons to the right. Then change the background to a warm gray…" The model added the numerals and punctuation itself.

**Not tested:** a real microphone, macOS, a real laptop, and Windows with an integrated GPU.

Rune already has microphone capture, device listing and the macOS permission request, so Ink needs no new audio library. From its source, it can ask Windows and macOS for 16 kHz mono directly.

## How it will behave

| Situation | Behavior |
| --- | --- |
| First press | Offers the 731 MB download with its size, license, progress and **Cancel**. When it finishes, Ink says voice input is ready. It doesn't start recording by itself. |
| Start and stop | Microphone button, or `Ctrl+Shift+D` (`Cmd+Shift+D` on Mac). Ink doesn't use that shortcut today. |
| Hold to talk | Holding the shortcut for 300 ms or more stops the recording on release. A shorter tap leaves it on. |
| While recording | The composer's bottom row becomes the recorder, with a level meter, **Stop** and **Send**. You can keep typing. |
| Text placement | The transcript goes where the caret was when recording began, even if you have edited since. It adds spaces where needed, never replaces a fully selected draft, and undoes in one step. |
| **Send** while recording | Stops, transcribes, then sends. If anything fails, nothing is sent and the draft stays. |
| `Esc` | Discards the recording and keeps your typing. An active canvas gesture or open menu gets `Esc` first. |
| Switch tab or provider, collapse chat or open settings | Recording continues into the draft where it began. A small indicator with a Stop button stays visible. |
| Close the chat panel | Stops and puts the transcript in the draft. |
| Close the tab, remove its provider, or quit | Discards the recording. |
| No speech | "No speech was detected." clears after 2.5 seconds. |
| Failure | Names the problem: microphone blocked, missing or disconnected, or transcription failed. **Retry** reuses the audio, which stays in memory until it succeeds or you dismiss it. |

Only one recording can run at a time across all tabs. Audio is never written to disk or uploaded.

**Settings → Voice** has: on or off, microphone, shortcut mode (Auto, Hold or Toggle), dictionary, smart cleanup, AI cleanup, and the model's download, size and **Delete**.

## Cleaning up the text

After you stop, the text goes through these steps in T3's order:

| Step | Default | What it does |
| --- | --- | --- |
| Personal dictionary | On, starts empty | Teaches Ink names it mishears. Each entry is a word plus optional misspellings to replace, up to 100 entries. |
| Smart cleanup | On | A small local model removes fillers and false starts: "make it 42, sorry, 24" becomes "make it 24". It also formats numbers, units and code names. |
| AI cleanup | Off | The provider chosen in the chat tidies the text using T3's prompt. It gets the transcript and nearby draft text, never audio. **Skip** inserts the text without waiting. |

- **Dictionary:** the engine ignores custom words while streaming. T3 streams and then transcribes the whole recording again. Ink skips the stream when the dictionary has entries, because the draft never shows partial text. It transcribes long recordings in passages of up to 40 seconds as you talk, so only the last one is left when you stop.
- **Smart cleanup** is a separate 27 MB download, fetched with the speech model. If it's missing, fails or takes more than a second, Ink only removes filler words.
- **AI cleanup** starts a separate, one-off request without canvas tools, so it never appears in your chat. If it fails, Ink inserts the text from the step before and says so.
- **Send** while recording waits for whichever steps are on.

## How it will be built

```text
ink (window)                               ink-voice-worker (separate process)
  Rune microphone → 100 ms chunks  ──────▶   Silero → Parakeet → smart cleanup
  composer draft  ◀── final text   ──────    exits when Ink closes the pipe
```

- **`crates/ink-voice`** holds the recording states, worker connection, dictionary, filler removal and text placement rules. It knows nothing about chat or providers, so other text fields can use it later.
- **`crates/ink-voice-worker`** is the only crate that links the native engine and the smart cleanup model. It follows the same pattern as `ink-script-worker`.
- **Smart cleanup** adapts Hex's Rust original, which T3 ported to TypeScript. It runs on `tract-onnx`, which is pure Rust but adds about 67 packages. They stay out of `ink` itself.
- **AI cleanup** uses `Conversation` from `ink-provider`, so Codex, Claude Code and ACP agents all work.
- **The microphone stays in `ink`**, because macOS gives the permission to the app. The recording belongs to the window and remembers its tab and provider.
- **GPU:** Metal on Mac, and CPU only on Windows. If Metal fails, Ink restarts the worker on the CPU and replays the audio. This makes Windows slower than T3, which uses the GPU there. Matching it means shipping 57 MB of unsigned DLLs, which Smart App Control blocks, so it waits until a slower PC shows we need it.
- **Memory:** the model loads when you point at the microphone button or start recording. It unloads after 15 idle minutes, as in T3.
- **Model files** go in `speech/models` inside Ink's data folder. Downloads resume and are checked by SHA-256. If T3 Code, Handy or the Hugging Face cache already has the same file, Ink links to it, or copies it if it can't.

## Differences from T3 Code

| T3 Code | Ink | Reason |
| --- | --- | --- |
| Local server, WebSocket and remote computers | Removed | Ink is one app on one computer |
| Resamples audio itself | Uses the operating system | Port T3's resampler only if a Mac check shows a problem |
| Retry records again after a live transcription fails | Retry reuses the audio | You shouldn't have to repeat yourself |
| `Esc` doesn't dismiss an error, although its tooltip says so | It does | Looks like a T3 bug |
| Sending a raw recording to the agent | Left out | Ink's chat only sends text |

## Decisions

- **Language:** English only, with T3 Code's default model.
- **Included from T3 Code:** smart cleanup, personal dictionary and AI cleanup.
- **Not included:** cloud transcription, other languages, model picker and raw recordings.
- **Recorder:** while recording, the composer's bottom row becomes the recorder: discard, level meter, time, **Stop** and **Send**. The designs are on the **Voice input** page in Ink.
- **Adapted code:** Ink ports T3 Code's rules and Hex's cleanup code, both MIT, and includes their notices.

## Milestones

The chat panel is committed (`ccff149`), so milestone 1 can start. Milestone 3 changes the chat files, so it waits for any chat edits still in progress.

### 1. Worker

- Add both crates, the worker protocol, silence filtering, streaming, passages for the dictionary and CPU fallback. Passages need T3's rules for splitting long recordings.
- Add the worker to `dev.ps1`, `tools/inkdev/dev/build.blood`, `crates/ink-setup/src/product.rs`, `knope.toml` and both packages in `build.yml`. `ink-provider` is also missing from `knope.toml`.
- Set two Windows build options. Release builds need the static C++ runtime, or they don't link. All builds need `GGML_NATIVE=OFF`, or the engine is tuned to the build machine and can crash on other PCs.
- Check for AVX2, FMA, BMI2 and F16C before starting the engine. Older processors get a message instead of a crash.
- Cancel by dropping the result and killing the worker. The engine can't stop a one-pass transcription once it starts.
- If streaming falls more than 10 seconds behind, switch to passages, which take about a fifth of the work.
- **Done when** the worker transcribes a WAV file on Windows and on the macOS build machine, and killing it mid-recording leaves Ink running.

### 2. Model download

- Extend `appearance/fetch` with resume and longer downloads, and reuse the updater's progress, cancel and checksum code.
- Let development sessions share one model folder. They start with empty data, so each would otherwise download 731 MB again.
- Lock the partial file, so two copies of Ink can't damage the same download.
- Stop the worker before deleting a model, because the engine keeps the file open.
- Make "remove everything" in the Windows uninstaller delete the models. On Mac, **Delete** in settings is the only way to remove them.
- Before downloading, say that it only understands English, link the NVIDIA model license, and name the two hosts: Hugging Face and GitHub.
- **Done when** an interrupted download resumes, a damaged file is rejected, and an existing T3 Code copy is reused.

### 3. Dictation in chat

- Add `voice.rs` for the recording, button, meter and indicator. Put the microphone button inside the text field, because the row with **Send** has little space left.
- Handle the shortcut in `extensions::capture`. Ink's normal shortcuts skip most actions while you're typing in a field.
- Use filler removal only at this stage.
- **Done when** every row in the behavior table works with a real microphone, in light and dark themes and at the smallest window size.

### 4. Cleanup and dictionary

- Port smart cleanup into the worker, including the rules that protect negations, numbers and dictionary words.
- Add the dictionary, then AI cleanup with **Skip**.
- **Done when** Hex's own test cases pass in the port, each step falls back correctly when it fails, and a set of recorded design requests keeps its meaning.

### 5. Settings and release

- Add the Voice panel, `NSMicrophoneUsageDescription` in `packaging/macos/Info.plist`, docs, `SECURITY.md` and a changeset.
- Credit T3 Code, Hex and Handy for adapted code. Extend `tools/inkdev/notices.blood`, which would otherwise miss the notices bundled inside the engine.
- **Done when** a packaged build works on a clean Windows PC and a Mac, including after denying microphone access.

### Checks

Add text placement to Tear: with any edits made while recording, your typing survives and the transcript appears once. Add recording states too: late results after a cancel are ignored, and a failed transcription never sends. Recorded WAV files cover the worker. The microphone, permission and unplugging need checks on real hardware.

## Risks

- **Slower computers.** My numbers come from a very fast CPU, even when limited to two threads. Test an ordinary laptop in milestone 1.
- **Smart cleanup is the largest part.** Hex's code for it is about 7,000 lines, including some tests and older code we can skip. I haven't run it, and Hex uses a different engine for it on Mac. It comes after basic dictation works, so a problem there won't block the rest.
- **Unclear cleanup model license.** Its release says Apache-2.0, but the sources disagree on which base model it came from. Settle this before release. Ink would download it from Hex's GitHub release and check its SHA-256.
- **macOS asks again after updates.** Ink's builds have no Developer ID, so macOS will probably ask for microphone access after every update. Ship with that documented. A Developer ID fixes it.
- **Chat providers on macOS.** Programs that Ink starts may share its microphone permission. Confirm this and say so in `SECURITY.md`.
- **Apple Silicon.** T3 uses a faster but heavier streaming setting on every Mac. It took up to twice the work in my CPU tests, so measure it on a base M1 before copying it.
- **Very long recordings.** With no limit, an hour of audio uses about 230 MB in Ink, and more in the worker. If that needs a cap, stop and transcribe instead of discarding.
- **Quiet microphones.** T3 gets automatic volume from the browser and Ink won't. Add it if quiet voices transcribe badly.
- **Builds.** Contributors and build machines will need CMake and a C++ compiler. On this PC, an old CMake from Strawberry Perl comes first and fails with Visual Studio 2026. Setting `CMAKE` to the current one fixed it.
