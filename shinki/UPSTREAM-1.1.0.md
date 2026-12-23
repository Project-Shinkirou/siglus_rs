# Siglus 1.1.0 integration checks

The first parent of merge 925caa0849ff1c0bbfa65b473107cca2f409f4be is the published 1.0.0-shinki-10 producer b75f05edbe0d4b413477b59132526e4ecb56f214. Its merge base with upstream 1.1.0 is 04deac3433ded8b9847eb930cbdcf8249e2e39b5. Four non-merge commits had no patch equivalents. The second parent a6e6967b4de0113cea8f222901e9e28f3b6b2cb6 includes those changes and one merge. No later master changes included.

The host retains layout 2, managed save paths, localized movie lookup and optional offscreen surfaces. Upstream handles save snapshots, button references, name windows, EXCALL, Android UX and movies. The only new engine API change exposes PollingPads, new and poll for the external adapter. The host polls on its existing VM deadline, releases held actions on focus loss and skips physical pads for isolated null-audio runs. Linux builds require libudev-dev. The existing publication sequence remains reserved for the old release. Allocate a new sequence before any publication.

## Windows x64

Built the dynamic adapter and manager_fixture with locked dependencies. All 18 adapter tests passed with --include-ignored --test-threads=1 and SHINKI_HEADLESS_ISOLATED_CHILD=1 plus SHINKI_HEADLESS_AUDIO_DEVICE=nullaudiodevice. Manager 0.7.0 Windows archive SHA-256 3495eeb6669e2269a9a814a8de15f4da84c974e88b32db8a824078da6e849b03 matched the published digest.

Generate a fresh directory with the manager_fixture example. Use Manager headless --audio-device nullaudiodevice --core <dll> --game-dir <fixture> --output <new-output> --frames 600 --capture-frame 1,60,180,600 --script <replay>. The replay uses the Tilefix example's Space press and release at ticks 10 and 11 and checkpoints at 1 and 30, with session siglus_rs.

Both the official 1.0.0-shinki-10 Windows ZIP and the integration debug DLL consumed four messages and presented 600 samples. The six 1280x720 capture hashes matched across runs. The generated script has a static background, without commercial artwork. NullAudioDevice logged 48000 Hz stereo. Manager creates a private save directory and removes it at exit. Observing only file sizes and timestamps in the isolated temporary directory during execution showed 23 distinct slot 0010 writes on the baseline and 22 on the integration. Quick load returns to the savepoint and repeats the write. Falling through instead reaches OWARI. Counts depend on scheduling and are not performance measurements.

## Scope

The upstream game_launcher built for wasm32-unknown-unknown with the locked workspace. No browser playback test. No commercial game, hardware controller, physical audio device, Android device, movie playback quality, localization screenshot or cross-version user save test. No changes to the release workflow, signed inputs or shared catalog.

## Targeted VM tests

48 tests passed with the null backend, including mixer progress and shutdown, controller mapping, button groups, deferred save summaries, EXCALL and movie tests. Run cargo test --locked -j2 -p siglus_scene_vm --lib --no-default-features --features native-audio,embedded-audio-checks -- headless_backend controller:: excall savepoint button_group name_window movie:: --test-threads=1 with both headless environment variables set as above. Two upstream movie tests use the existing completed receiver constructor. The deferred save test now initializes its VM with the temporary directory so the managed save base is correct from creation. These are test-only adjustments.
