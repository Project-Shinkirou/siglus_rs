# Siglus on the Manager Worker

The browser path prepares an OffscreenCanvas WebGL renderer on the owning
Worker and hands it to SiglusHost with the existing CoreKit v4 pump, pause,
input, state and CPU snapshot tables. It uses the upstream save serializers,
Manager file grants and Kira stereo mixer. Voice decoding completes on the
Worker before delivery to the regular event queue. It may increase frame
latency while opening large resources. No DOM, system audio or native
thread spawner is required for voice playback. The canvas uses upstream
rendering. Manager scene submission, per-texture scaling, translated text
and captions have not been added. The save overlay persists via the Manager
message queue, without a synchronous durability acknowledgement.

The bridge adapts Project-Shinkirou/ethornell-rs at
18c7f901e9f05a5719c04bfe1a48f3470d662d24 (MPL-2.0). The 1.1.0-shinki-12
release uses bb2c16f9c497e720d1c35faa9ab18b54237923b7, which includes upstream
tag 1.1.0 at a6e6967b4de0113cea8f222901e9e28f3b6b2cb6.

Use the exact cargo rustc and wasm-bindgen commands from siglus-web.yml.
The final crate needs strip=none for the Manager query allocator symbols.
Test the staged ZIP with an installed game directory, including its own
configuration files and audio assets. The smoke excludes savedata and
does not persist anything to the user's game directory.

    node crates/shinki-emu-siglus-web/test.mjs
    python crates/shinki-emu-siglus-web/smoke.py MANAGER PKG GAME OUTPUT --archive STAGED_ZIP --audio-device nullaudiodevice

The smoke exercises an explicit clocked null sink, snapshots, Enter input,
pause, resume and shutdown. Real save/load, full movies, full routes and
device playback require separate checks.
