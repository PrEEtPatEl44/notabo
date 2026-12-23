# notabo-parakeet

Keeps Parakeet Ultra loaded and turns audio into words for Notabo's "On this
Mac" transcription (macOS, Apple silicon). Being tested: it isn't bundled with
the app or built in CI yet.

- Needs a [FluidAudio](https://github.com/FluidInference/FluidAudio) v0.17.7
  checkout (Apache 2.0) in `~/codes/FluidAudio`, or wherever `FLUIDAUDIO_DIR` says.
- Build: `cd native/parakeet && swift build -c release`
- Model: the Core ML files go in `models/parakeet-ultra` in Notabo's data folder.
