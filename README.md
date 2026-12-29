# OpenLoop

OpenLoop is an open-source OpenXR runtime that streams VR apps from your computer to a standalone
headset: today from a Mac to a Meta Quest 3 over USB-C, with a first Wi-Fi link built and more
platforms planned.

Today OpenLoop runs on macOS, for apps that render with Metal, and streams to a Meta Quest 3 over
USB-C. It is early, pre-release software: it has been tested on one Mac and one Quest 3 (see
[Platforms and tested hardware](#platforms-and-tested-hardware)), and there are no published
binaries yet. It is meant to
grow into a cross-platform OpenXR framework, with hosts other than macOS and clients for other
headsets, such as a Linux client for Valve's Steam Frame and an Apple Vision Pro client (see
[Direction](#direction-beyond-the-mac-and-the-quest-3)).

## What OpenLoop is

OpenLoop is an OpenXR runtime plus the streaming system that lets it use a standalone headset as
its display. It is not an engine or an SDK: apps keep using the standard OpenXR API, and OpenLoop
is what that API runs on. It has three parts:

1. **The runtime** (`libopenloop_runtime.dylib`). OpenXR is the standard API that VR apps
   (Godot, Unity, `hello_xr`) are written against. Every platform needs a runtime that implements
   it, and the Khronos loader picks that runtime when an app starts VR. OpenLoop's runtime
   implements instances, sessions, tracking spaces, controller input, the frame loop and Metal
   swapchains.
2. **The service** (`openloopd`). A per-user background agent that owns the headset connection.
   It takes the frames the app renders, encodes them as HEVC with the Mac's hardware encoder,
   captures the app's sound, sends both to the headset over USB-C, and receives head and
   controller tracking back, with the two clocks kept in sync.
3. **The headset app** (`openloop.quest`). On the Quest it decodes the video, shows it through
   the headset's own compositor so motion stays smooth, plays the sound in sync, and sends the
   tracking back.

To the app, the headset looks as if it were plugged into the Mac. The closest relatives are ALVR,
Virtual Desktop and Meta Quest Link, which stream from Windows (and, for ALVR, Linux) PCs, and
WiVRn, an OpenXR runtime that streams from Linux. OpenLoop does this for the Mac, written from
scratch in Rust.

The parts that are not specific to the Mac or the Quest, such as the wire protocol, the streaming
core and the audio playout, are separate crates, so other hosts and other headset clients can be
built from them. That is the sense in which OpenLoop grows into a framework.

## Why OpenLoop exists

Apple ships no OpenXR runtime for macOS, and the PC VR software that headset makers provide
runs on Windows, and in some cases Linux, but not on macOS. A developer on a Mac therefore has
few ways to run an OpenXR app, such as a Godot project, in a headset straight from the Mac. The
usual choices are to build and install a headset package for every change, or to keep a Windows
PC for VR work.

OpenLoop fills that gap. To an app it is an ordinary OpenXR runtime, found by the Khronos loader
through a runtime manifest. The app renders on the Mac's GPU as it would for a headset wired to
a PC, and OpenLoop does the rest. OpenLoop has no game or app logic of its own: it is meant to be
the base that Mac VR apps, games and tools are built and tested on.

The same gap exists for other headsets on a Mac, and for some other pairings of computer and
headset. That is why OpenLoop keeps the host and the headset apart: everything specific to a
headset lives in its client app and in the device profile the client sends when it connects.

## Why "OpenLoop"

It's an oxymoron, and that's the fun of it: OpenLoop closes the loop between you and the
experience, yet you can step out whenever you like, and the source is open too. (It began as
Tether, after the USB cable, but Wi-Fi is on the way.)

Not to be confused with an open-loop control system: this loop listens to your every move.

## Status

Pre-release. Build from source. Planned work is tracked in the repository's
[issues](https://github.com/sosweetham/openloop/issues), and the design is in
[`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md).

### What works today

- **An OpenXR runtime for Metal apps.** The runtime implements the OpenXR core API that
  Khronos's `hello_xr` and stock Godot 4.7 use (instance, system, session lifecycle, reference
  spaces, actions, Metal swapchains and the frame loop) and one extension,
  `XR_KHR_metal_enable`. It has not been run through the OpenXR conformance tests and is not a
  conformant OpenXR implementation.
- **Streaming over USB-C.** Each frame is composited, filtered and encoded as HEVC at 150 Mbps
  with VideoToolbox. It reaches the headset through an `adb reverse` tunnel over its USB-C
  cable. The Quest app decodes it and submits it with the pose it was rendered for, so the
  headset's own compositor corrects for head movement since then. Apps render each eye at
  2352x2464, 1.4 times the Quest 3's recommended size, and at 90 Hz the stream carries
  1776x1856 per eye.
- **openloopd, a background service that owns the headset.** A per-user launchd agent with no
  Dock icon runs the USB link, clock sync, tracking, recentring, input focus and haptics, and
  writes a report for each session. An app that crashes does not drop the headset link, and the
  next app takes the headset over.
- **The app's sound in the headset.** openloopd captures the sound of the app in front with a
  Core Audio process tap, and the headset plays it in time with the picture. The app is muted on
  the Mac only while openloopd is capturing it. This needs a one-time permission
  ([step 6](#6-hear-the-app-in-the-headset-optional)).
- **Controllers.** Head and controller tracking; the Touch controllers' buttons, triggers,
  grips, thumbsticks, touch sensors and haptics, offered to apps through the
  `oculus/touch_controller`, `meta/touch_plus_controller` and `khr/simple_controller`
  interaction profiles.
- **An in-headset menu.** Holding the left controller's menu button opens OpenLoop's menu (a
  short press still reaches the app). It recentres the view and switches passthrough and the
  headset's sharpening, and its status line says whether the headset is connected, to what
  ("Connected to the Mac", or "the Linux PC" with openloopd on Linux), and which way (`· adb` or
  `· USB networking`). While it is open the app loses input focus, so apps can
  pause.
- **Stock Godot.** A Godot 4.7 project with OpenXR enabled runs with no OpenLoop-specific code;
  [`examples/godot/hello`](examples/godot/hello) is the acceptance test.
- **Tests without a headset.** `cargo test`, and `scripts/e2e.sh`, which runs `hello_xr`
  against a scripted fake headset, both inside the app and through openloopd.

### Built, not yet checked on a headset

- **USB networking.** The Quest app asks Horizon OS for USB networking (CDC-NCM over the same
  cable) and streams over it when it is up, keeping the `adb reverse` tunnel as the automatic
  fallback. It is built and tested on the Mac only; no session has run over it yet, so it
  stays out of the list above until one has. Installing the app, reading its log and setting
  its options still need developer mode and `adb` either way.
- **The desktop app** (`apps/openloop-app`, see [Desktop app](#desktop-app)): openloopd's state,
  the headsets, the connection and audio settings, the running apps and the log, in a window and
  a menu-bar icon. It has run only against the mock openloopd so far.
- **The app library** (see [App library](#app-library)): apps and scripts registered with
  openloopd, which the OpenLoop app in the headset lists with their icons and starts, stops and
  brings to the front on the Mac. It is tested against a fake headset only.
- **Wi-Fi** (see [Wi-Fi](#wi-fi)): the headset and openloopd link over the local network,
  encrypted, and only once the headset is paired, which it is the first time it links up over
  USB. Everything that runs over USB runs over it, as one reliable stream, which suits the media
  service and the library; it is not tuned for streaming apps (R5). openloopd's side is tested
  against a fake headset; the Quest app builds with it but has not yet run it.
- **Your media in the headset** (see [Media](#media)): openloopd lists your home folder and
  drives, makes pictures of photos, movies and songs, and plays movies and songs to the headset,
  only ever reading them; the Quest app browses them, shows photos and movies on a screen of the
  size and curve you choose, in a cinema hall if you like, and plays music with its album art and
  a visualizer. openloopd's side is tested against a fake
  headset and the app on the host; the app has not yet run on a headset.

### Not yet

- Wi-Fi for streaming apps: without datagrams, FEC and adaptive bitrate (R5), a lost packet
  holds up the frames behind it.
- Frame pacing locked to the headset's display. `xrWaitFrame` paces a local timer at the
  headset's refresh rate; it predicts display the latency the headset reports frames reaching
  the eye in (40 ms until it reports, learnt from then on), and `openloopd` keeps how far poses
  can lag that moment in `latency.json` for apps that judge motion against the picture
  (docs/ARCHITECTURE.md § Time).
- Compositing and encoding inside openloopd: today they run in the app's process. There are
  no real-time threads yet, and restarting openloopd ends running sessions.
- Registering OpenLoop as the system's OpenXR runtime. Apps are started through
  `scripts/run.sh` or the [app library](#app-library).
- Measured motion-to-photon latency, hand tracking, Vulkan apps (through MoltenVK), the
  Mac-window headset simulator and the OpenXR conformance test suite.

## Platforms and tested hardware

Today OpenLoop has one host, for macOS, and one headset client, the Quest app. Everything so far has
been tested on one setup:

| | Tested |
| --- | --- |
| Host | MacBook Pro (Mac15,10), Apple M3 Max (30-core GPU), 36 GB memory, macOS 27.0.1 |
| Headset | Meta Quest 3, connected by USB-C |
| Apps | Khronos `hello_xr` (Metal), [`examples/godot/hello`](examples/godot/hello), and [Kenbu][kenbu], a Godot 4.7 VR rhythm game developed alongside OpenLoop |
| Tools | Xcode 26.6, Rust 1.96.1, CMake 4.5.0, Ninja 1.13.2, Android NDK 29.0.14206865, Android build-tools 36.1.0 and platform `android-36`, OpenJDK 21, Godot 4.7.2 |

| Platform | State |
| --- | --- |
| macOS on Apple silicon, with apps that render with Metal | Tested on the setup above |
| Meta Quest 3, over USB-C | Tested on the setup above |
| Other Apple silicon Macs; macOS 14.4 or later | Not tested |
| Intel Macs | Not tested |
| Quest 2, Quest Pro and Quest 3S | Declared by the Quest app; not tested |
| Wi-Fi | Built; tested against a fake headset only, and not yet tuned for streaming apps (R5) |
| Linux hosts | openloopd and the Quest app build, openloopd's tests pass and it runs as a systemd user service; no headset has yet linked to it, and no app streams from Linux, the runtime being macOS only |
| Windows hosts | Planned; not started |
| A Linux client for Steam Frame; an Apple Vision Pro client | Planned; not started |

## Help wanted

OpenLoop has run on one Mac and one Quest 3, so help from anyone with other hardware or another
platform is the most useful contribution right now.

**Testing.** Reports are welcome whether things work or not:

- **Other Apple silicon Macs**: M1, M2, M4 and later; base, Pro, Max and Ultra chips. The size
  of the encoded stream comes from an encoder speed measured on the M3 Max, so results from
  other media engines matter most.
- **Other macOS versions**, from 14.4 on, and **Intel Macs**. Only macOS 27.0.1 on Apple silicon
  has been tried.
- **Quest 2, Quest Pro and Quest 3S.** The Quest app declares support for them, but it has never
  run on them.
- **Other OpenXR apps and engines** that render with Metal on macOS.

**Porting.**

- **A Linux or Windows host**: the runtime and the service for that system, with its graphics
  bindings (for example Vulkan or Direct3D), IPC, video encoder, audio capture and service
  manager, sharing the wire protocol and the headset clients.
- **Clients for other headsets**: other Android OpenXR headsets, a Linux client for Valve's
  Steam Frame, and an Apple Vision Pro client.

[`CONTRIBUTING.md`](CONTRIBUTING.md#reporting-hardware-test-results) says what to run and what
to include in a hardware report. For a port, please open an issue first so the design can be
agreed before the code (see [Direction](#direction-beyond-the-mac-and-the-quest-3)).

## Requirements

On the Mac:

- A Mac with Apple silicon, on macOS 14.4 or later. OpenLoop cannot run on an older macOS, which
  lacks `os_sync_wait_on_address`. Only macOS 27.0.1 has been tested, and Intel Macs have not
  been tried (see [Platforms and tested hardware](#platforms-and-tested-hardware)).
- Xcode, the full app rather than only the Command Line Tools, with its Metal toolchain
  component. The scripts use `/Applications/Xcode.app` unless `DEVELOPER_DIR` says otherwise.
- [Homebrew](https://brew.sh) `cmake` and `ninja`.
- Rust through [rustup](https://rustup.rs): a current stable toolchain (the 2024 edition needs
  1.85 or later) and the `aarch64-linux-android` target.
- An Apple Development signing certificate for openloopd. Xcode creates one under Settings >
  Accounts > Manage Certificates.
- For the Quest app: the Android SDK with platform-tools, build-tools, an `android-NN` platform
  and the NDK, in `~/Library/Android/sdk` or at `ANDROID_HOME`; a JDK, with `java` and
  `keytool` on your `PATH`, which `apksigner` and the debug keystore need; and the Android debug
  keystore, `~/.android/debug.keystore` (`scripts/quest-apk.sh` makes it with `keytool` when there
  is none).
- Optional: Godot 4.7 or later as `godot` on your `PATH` for the Godot example, and
  `bindgen-cli` to regenerate the OpenXR bindings.

On Linux only openloopd and the Quest app build so far, since the runtime is macOS only: Rust as
above, systemd for openloopd's user service, and for the Quest app the same Android SDK, in
`~/Android/Sdk` or at `ANDROID_HOME`, `cmake` and `ninja` for its Khronos loader, and a JDK with
`java` and `keytool` on your `PATH` (`scripts/quest-apk.sh` makes the debug keystore with
`keytool` when there is none). openloopd on Linux also wants `ffmpeg` (with `ffprobe`) for the
media library and for library app icons that are not PNG; without it only PNG icons show. It
converts movies on a GPU whose VA-API driver encodes H.264 (on Intel, `intel-media-driver`): at a
lower quality, keeping HDR where the GPU also encodes HEVC Main 10, and tone-mapped for a headset
that cannot show HDR where the driver also tone-maps (`tonemap_vaapi`, as Intel's does).
openloopd's log says what it found (`converts with`). With no such GPU, a movie the headset
decodes goes as it is at any quality, and one it cannot is converted on the CPU with libx264, no
wider than 1920. The steps
in [Build and run](#build-and-run) are for macOS; Linux has its own, in [On Linux](#on-linux).

On the headset:

- A Meta Quest 3 in developer mode (other Quest models have not been tried). Developer mode is
  turned on in the Meta Horizon phone app and needs a Meta developer account.
- A USB-C cable that carries data.

## Build and run

The commands below run from the root of a clone of this repository. Steps 1 to 6 are for macOS;
on Linux, see [On Linux](#on-linux).

### 1. Install the tools

```sh
xcodebuild -downloadComponent MetalToolchain
brew install cmake ninja
rustup target add aarch64-linux-android
```

Install the Android SDK packages with Android Studio's SDK Manager or with `sdkmanager`, for
example (the versions tested):

```sh
sdkmanager "platform-tools" "build-tools;36.1.0" "platforms;android-36" "ndk;29.0.14206865"
```

Android Studio creates the debug keystore the first time it builds an app. Without Android
Studio, create it once:

```sh
keytool -genkeypair -keystore ~/.android/debug.keystore -storepass android -keypass android \
  -alias androiddebugkey -dname "CN=Android Debug,O=Android,C=US" \
  -keyalg RSA -keysize 2048 -validity 10000
```

### 2. Build

```sh
git clone --recurse-submodules https://github.com/sosweetham/openloop.git
cd openloop
git submodule update --init   # Khronos OpenXR-SDK-Source, pinned (if cloned without it)
./scripts/openxr-sdk.sh       # Khronos loader and hello_xr, into build/openxr-sdk
cargo build                   # the runtime and openloopd, into target/debug
```

### 3. Sign and start openloopd

openloopd must be signed with an Apple Development certificate, and the runtime talks only to a
openloopd that is signed as `dev.openloop.openloopd` by the team it was built for. The scripts find
both for you (`scripts/signing.sh`): with one Apple Development certificate in your keychain
there is nothing to set. With several, choose one and keep the choice in
`~/Library/Application Support/OpenLoop/signing.env`, so `scripts/run.sh` can sign openloopd again
whenever it changes:

```sh
security find-identity -v -p codesigning   # lists "Apple Development: <name> (<ID>)"
mkdir -p ~/Library/Application\ Support/OpenLoop
echo 'OPENLOOP_SIGN_IDENTITY="Apple Development: <name> (<ID>)"' \
  > ~/Library/Application\ Support/OpenLoop/signing.env
```

The team is read from the certificate (its `OU`) and built into the runtime as `OPENLOOP_TEAM_ID`;
`OPENLOOP_SIGN_IDENTITY` and `OPENLOOP_TEAM_ID` in the environment override both. A plain `cargo`
build without `OPENLOOP_TEAM_ID` warns and builds a runtime that checks openloopd's identifier alone.

Then install and start openloopd:

```sh
./scripts/openloopd.sh install
```

This builds openloopd, signs a copy into `~/Library/Application Support/OpenLoop/`, installs the
launch agent `~/Library/LaunchAgents/dev.openloop.openloopd.plist` and starts it. It logs to
`~/Library/Logs/OpenLoop/openloopd.log`, and session reports go to `~/Library/Logs/OpenLoop/sessions/`.
`scripts/run.sh` runs the same steps when needed, so this step is optional.

### 4. Build and install the Quest app

Connect the headset by USB-C, put it on, and allow USB debugging for this Mac when it asks.
`adb devices` (`adb` is in the SDK's `platform-tools`) should then list the headset as
`device`. Then:

```sh
./scripts/quest-apk.sh --install
```

The first run also builds the Khronos loader for Android (`scripts/quest-loader.sh`, into
`build/quest-loader`). The app is packaged without Gradle as `build/openloop-quest.apk` and signed
with your debug key. Installing it needs developer mode and `adb`, whichever way the app then
reaches the Mac.

When the app opens, the headset asks whether to allow USB networking. Allow it, and allow the
accessory on the Mac if macOS asks: the app then streams over USB networking, and otherwise keeps
using the `adb reverse` tunnel. The question shows only while the app is in front. If you refuse
it or miss it, the app keeps streaming over adb and asks again the next time you leave the app
and come back to it, at least 30 s later; `adb shell am force-stop openloop.quest`, then opening
the app, asks at once. Whether the headset remembers your answer has not been checked yet.

If your Android SDK is not in `~/Library/Android/sdk`, set `ANDROID_HOME`, and also
`ANDROID_NDK_HOME`, because `scripts/quest-loader.sh` looks for the NDK only there or in the
default location. Keep `ANDROID_HOME` set whenever you run `scripts/openloopd.sh` or
`scripts/run.sh`, since openloopd finds `adb` through it and its launchd plist is rebuilt from the
environment each time.

### 5. Run an OpenXR app

Open OpenLoop on the headset. It is in the app library under Unknown Sources. Keep the headset
connected; openloopd keeps the `adb reverse` tunnel up while it is attached and listens on the
headset's USB network whenever there is one. Then, on the Mac:

```sh
./scripts/run.sh build/openxr-sdk/src/tests/hello_xr/hello_xr -g Metal
```

`scripts/run.sh` builds the runtime and makes sure this checkout's openloopd is installed and
running (`scripts/openloopd.sh ensure`, which leaves an up-to-date openloopd and its headset link
alone). It then writes a runtime manifest to `build/openloop_runtime.json` and starts the app with
`XR_RUNTIME_JSON` pointing at it, so OpenLoop is not installed system-wide. Put `--release` first
to build and run release builds.

A Godot project runs the same way:

```sh
godot --headless --import --path examples/godot/hello   # once
./scripts/run.sh godot --path examples/godot/hello
```

[`examples/godot/hello`](examples/godot/hello) is stock Godot with OpenXR enabled and nothing
OpenLoop-specific. A Godot 4.7 project of your own works if it enables OpenXR
(`xr/openxr/enabled`) and XR shaders (`xr/shaders/enabled`) and uses the Metal driver on macOS
(`rendering/rendering_device/driver.macos`), as the example does.

Apps are asked to render each eye at 1.4 times the headset's size, which OpenLoop filters down to
what it encodes; `OPENLOOP_RENDER_SCALE=1.0 ./scripts/run.sh …` renders at the headset's own size
instead. See [Video quality](docs/ARCHITECTURE.md#video-quality).

### 6. Hear the app in the headset (optional)

openloopd plays the sound of the app in front in the headset. macOS asks once for the System Audio
Recording permission, and the prompt has to be answered at the Mac:

```sh
./scripts/openloopd.sh audio-permission   # click Allow when macOS asks
./scripts/openloopd.sh audio-check        # captures a 3 s test tone through the installed openloopd
```

Until the permission is granted, openloopd does not touch Core Audio and the sound stays on the
Mac. The grant belongs to the installed binary, so signing openloopd with another certificate can
mean granting it again. The script refuses to run while a system alert is on screen or after a
capture was blocked, because capture calls made while a permission prompt is pending once left
the Mac's audio stuck for hours (see [Troubleshooting](#troubleshooting)). To keep the sound on
the Mac, keep `OPENLOOP_AUDIO=off` in your environment, for example in your shell profile. Both
`scripts/openloopd.sh install` and the `ensure` that `scripts/run.sh` runs rebuild openloopd's
launchd plist from the environment, so a setting given only to `install` is dropped, and
openloopd restarted without it, the next time `scripts/run.sh` runs.

### On Linux

Only openloopd and the Quest app build on Linux, and no app streams from it yet: the runtime,
`scripts/run.sh`, `scripts/e2e.sh` and the audio steps are macOS only. With the tools from
[Requirements](#requirements):

```sh
git clone --recurse-submodules https://github.com/sosweetham/openloop.git
cd openloop
rustup target add aarch64-linux-android
cargo build -p openloopd               # openloopd, into target/debug
cargo test -p openloopd                # its tests, against a fake headset
./scripts/openloopd.sh install         # build openloopd and start it as a systemd user service
./scripts/quest-apk.sh --install       # build the Quest app and install it on the headset
```

Install the Android SDK packages as in [step 1](#1-install-the-tools), with the SDK in
`~/Android/Sdk` or at `ANDROID_HOME`. openloopd needs no signing on Linux; see
[Managing openloopd](#managing-openloopd) for its service.

## Settings

openloopd keeps its own settings in `~/Library/Application Support/OpenLoop/settings.json`, which
the [desktop app](#desktop-app) writes; `OPENLOOP_SETTINGS` moves the file. On Linux the file is
`~/.local/state/openloop/settings.json` (under `$XDG_STATE_HOME` when that is an absolute path),
written by hand. A
missing file, or a missing field, means the default:

| Field | Default | Effect |
| --- | --- | --- |
| `audio` | `tap` | `tap` (the app in front, captured once `audio-permission` has passed), `synthetic` (a 440 Hz tone) or `off` (the sound stays on the Mac) |
| `play_on_mac` | `false` | With `tap`, the app is heard on the Mac as well as in the headset |
| `adb` | `true` | Keep the `adb reverse` tunnel up on every attached headset |
| `usb_network` | `true` | Listen on the headset's USB network |
| `usb_port` | `47800` | The headset's port; on any other, adb and USB networking are left alone |
| `ncm_interface` | none | Listen for USB networking on this interface instead of the Quest's own; never a shared network such as Wi-Fi |
| `wifi` | `true` | Serve paired headsets over Wi-Fi; on any `usb_port` but 47800 it is off unless `--wifi-port` is given |
| `wifi_port` | `47801` | The UDP port headsets reach openloopd on over Wi-Fi (any free one if it is taken) |
| `gpu` | none | On Linux, the GPU that converts movies: a render node (`/dev/dri/renderD129`) or its maker (`intel`, `amd` or `nvidia`). With none, or one that cannot convert, openloopd tries the GPUs in order and takes the first that keeps HDR (encodes HEVC Main 10), else the first that encodes H.264; its log says what each GPU it tried did. macOS converts with VideoToolbox |
| `telemetry_cache_mb` | `200` | The most the telemetry cache (`~/Library/Caches/OpenLoop/telemetry`) keeps on disk, in MB; the oldest goes first, and `0` keeps only the last 10 minutes in memory. Applies at once, without a restart |

openloopd reads the file when it starts. The variables below that `scripts/openloopd.sh` turns
into flags (`OPENLOOP_AUDIO`, `OPENLOOP_USB_PORT`, `OPENLOOP_NCM`), and any flag in the plist,
win over the file for as long as they are set; `openloopd --help` lists the flags. A change saved
from the app takes effect when openloopd restarts, which the app offers to do; only
`telemetry_cache_mb` applies at once.

| Variable | Read by | Effect |
| --- | --- | --- |
| `OPENLOOP_SIGN_IDENTITY` | `scripts/openloopd.sh` (also through `run.sh` and `e2e.sh`) | The certificate that openloopd is signed with |
| `OPENLOOP_RENDER_SCALE` | the app's process | Eye render size relative to the headset's, from 0.5 to 2.0; default 1.4 |
| `OPENLOOP_AUDIO` | `scripts/openloopd.sh install` and `ensure` (so also `scripts/run.sh`); keep it set in your environment | `tap` (default), `synthetic` (a 440 Hz tone for every app, for tests) or `off` |
| `OPENLOOP_USB_PORT` | `scripts/openloopd.sh install` and `ensure` (keep it set, as for `OPENLOOP_AUDIO`), or the app with `OPENLOOP_INPROCESS=1` | Moves the headset listeners off port 47800 (`0`: any free port) and leaves adb and USB networking alone; for tests |
| `OPENLOOP_NCM` | `scripts/openloopd.sh install` and `ensure` (keep it set, as for `OPENLOOP_AUDIO`), which turn `off` into openloopd's `--no-ncm`; also openloopd itself, from its own environment | `on` (default) or `off`: openloopd does not listen on the headset's USB network, so the headset stays on adb (it still tries USB networking, which the Mac refuses) |
| `OPENLOOP_WIFI` | `scripts/openloopd.sh install` and `ensure` (keep it set, as for `OPENLOOP_AUDIO`), which turn `off` into openloopd's `--no-wifi`; also openloopd itself, from its own environment | `on` (default) or `off`: openloopd serves no headset over Wi-Fi |
| `OPENLOOP_WIFI_STATE` | openloopd | Moves the folder of its Wi-Fi key and paired headsets (default its state folder, beside the settings); for tests and a second instance |
| `OPENLOOP_MEDIA_CACHE` | openloopd | Moves the cache of pictures made of your media (default `~/Library/Caches/OpenLoop/media`; on Linux `$XDG_CACHE_HOME/openloop/media`, or `~/.cache/openloop/media` when `XDG_CACHE_HOME` is unset or not absolute) |
| `OPENLOOP_MEDIA_MOUNTS` | openloopd | The folders whose subfolders are drives the headset may browse, `:`-separated (default `/Volumes` on macOS; `/run/media/$USER` and `/media/$USER` on Linux) |
| `debug.openloop.link` | the Quest app, once when it starts: `adb shell setprop debug.openloop.link adb`, then `adb shell am force-stop openloop.quest` and open the app again | `auto` (default: USB networking when it is up, else adb, else Wi-Fi), `adb` (never USB networking: no question, nothing asked of Android), `ncm` (USB networking only, with no adb fallback: the headset waits while USB networking is down) or `wifi` (Wi-Fi only); for comparing them |
| `OPENLOOP_INPROCESS=1` | `scripts/run.sh` | Runs the headset link inside the app, as before openloopd. Stop openloopd first (`scripts/openloopd.sh stop`). Kept for comparisons |
| `OPENLOOP_SERVICE` | the app's process | Connects the runtime to another openloopd Mach service; used by tests |
| `OPENLOOP_CONTROL_SOCKET` | openloopd, the desktop app and its mock | Moves the control socket that the desktop app talks to openloopd over; for tests and the mock |
| `OPENLOOP_SETTINGS` | openloopd and the desktop app | Moves openloopd's settings file; for tests and a second instance |
| `OPENLOOP_APPS` | openloopd | Moves the app library's file (default `apps.json` beside the settings); for tests and a second instance |
| `OPENLOOP_TELEMETRY` | openloopd | Moves the telemetry cache (default `~/Library/Caches/OpenLoop/telemetry`); for tests and a second instance |
| `OPENLOOP_RUNTIME_JSON` | openloopd, from its own environment | The OpenXR runtime manifest the library's apps get as `XR_RUNTIME_JSON`; by default the checkout's `build/openloop_runtime.json` (which `scripts/run.sh` writes), else one openloopd writes for the checkout's built runtime |
| `ANDROID_HOME`, `ANDROID_NDK_HOME` | Quest scripts, openloopd | Android SDK and NDK; default `~/Library/Android/sdk` and its newest NDK |
| `DEVELOPER_DIR` | build scripts | The Xcode to build with; default `/Applications/Xcode.app/Contents/Developer` |

## Managing openloopd

Every `scripts/openloopd.sh` command is safe to repeat.

| Command | Does |
| --- | --- |
| `install [--release]` | Build, sign, install and (re)start openloopd |
| `ensure [--release]` | The same, but leave an up-to-date running openloopd and its headset link alone; `scripts/run.sh` uses it |
| `restart` | Relaunch it |
| `stop` | Unload it until the next `install` or `ensure` |
| `status` | Show launchd's view of it |
| `log` | Follow its log |
| `uninstall` | Unload it and remove what `install` put in place; logs stay in `~/Library/Logs/OpenLoop` |
| `sign <from> <to>` | Copy a openloopd binary and sign it as openloopd |
| `audio-permission` | Once, at the Mac: the System Audio Recording prompt |
| `audio-check` | Capture a 3 s test tone through the installed openloopd |

On Linux the same script runs openloopd as the systemd user service `openloopd.service`, with the
same commands but `sign`, `audio-permission` and `audio-check`: `status` shows systemd's view of
it, and its log is `$XDG_STATE_HOME/openloop/logs/openloopd.log`, or
`~/.local/state/openloop/logs/openloopd.log` when `XDG_STATE_HOME` is unset.

## Desktop app

`apps/openloop-app` is OpenLoop's desktop app, built with [Tauri](https://tauri.app) so the same
app can serve the hosts that come after macOS. It lives in the menu bar and never takes a Dock
slot: the icon's menu shows how the headset is linked (over adb, over USB networking, or not at
all), opens the window and restarts openloopd. Closing the window leaves the app in the menu bar;
Quit is in the icon's menu.

The window has a sidebar of pages: Overview (openloopd's state, the headset in 3D and the link at a
glance), Headsets (every headset the Mac can see), Library (the apps the headset can start and the
OpenXR apps running), Connection, Audio, Log and Telemetry, with Settings at the foot (light, dark or the Mac's appearance; the
app's version, its licence and the credits for everything it ships, read from
[`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md) when the app is built). The sidebar marks how the headset is linked, how many apps run
and which page holds a setting waiting for a restart; ⌘1 to ⌘7 and ⌘, choose a page, ⌃⌘S folds the
sidebar to icons (a narrow window does that by itself), and the window reopens on the page it was
left on. A saved setting that needs a restart keeps a banner over every page until openloopd
restarts.

The 3D headset is "Oculus Quest 3" by AVILOV (CC BY 4.0; the credit is in
[`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md) and on the Settings page), simplified and
recompressed into `apps/openloop-app/src/assets/models/quest3.glb` (about 39,000 triangles, 370 KB).
It lights up in the link's colour, breathes while the headset tracks, turns when dragged, and draws
frames only while it moves and is on screen; with reduced motion it holds still. To make the file
again from the original download (the glTF zip from its Sketchfab page, which needs a Sketchfab
account):

```sh
scripts/app-model.sh ~/Downloads/oculus_quest_3.zip                  # headset and Touch Plus controllers
scripts/app-model.sh ~/Downloads/oculus_quest_3.zip --no-controllers # the headset alone
```

It welds and simplifies the model to `--triangles` (40,000), resizes its textures to
`--texture-size` (1024) as WebP and compresses the geometry with meshopt; `--list` prints the
model's parts. A checkout without the file still builds, and the window shows an icon instead.

The Telemetry page charts openloopd's [telemetry](docs/ARCHITECTURE.md#telemetry) live, four times
a second while the page and the window show: the link (round trip, throughput per lane, waits),
the video (frames submitted, sent and displayed, frames lost, bitrate, frame timing), the headset
(battery, charging and temperature, render rate, display period, audio buffered and underruns),
the audio, the tracking, and the pose of the head and both controllers with their buttons and
thumbsticks. Under the pose charts, the headset and the two Touch Plus controllers, cut from the
same 3D model, stand over the floor turned as they are now (orientation only: the head's pose and
each controller's grip pose, seen from behind so left is left); a part with no pose holds still,
faded, marked "No pose data". It draws a frame only when an orientation changes, so nothing while
paused, hidden or scrolled away. Each chart reads out the newest value and the window's minimum, mean and maximum,
shows exact values under the pointer, leaves a gap where there was no value, and hides a series
when its name is clicked; the window is 30 s, 2 minutes or openloopd's whole 10 minutes, and Pause
holds it still. Under the charts, the page shows what openloopd keeps on disk and sets how much
(0 keeps only the last 10 minutes, in memory; the change applies at once), exports the last 10
minutes, the last hour or everything kept as CSV or JSON, saves a bug report (`.tar.gz`), and
deletes the cache after asking. Files go where you choose in a save panel, and the page shows
the path openloopd wrote. The charts are drawn with [Layer Cake](https://layercake.graphics).

The window's Library lists the apps the headset can start on the Mac. Add app registers one: an
app bundle (`.app`) or a program or script, with its arguments (one per line), and for a program
its working folder and environment variables, an icon, a name and an id. Each app starts with
OpenLoop as its OpenXR runtime unless you turn that off. openloopd keeps the library
(`OPENLOOP_APPS` moves its file), the OpenLoop app in the headset lists it, and the window and the
menu-bar icon's Launch menu start apps from the Mac too; the window also edits and removes them.
A running app is marked Running (and In front when the headset shows it); one openloopd started
offers Bring to front and Stop in place of Launch, and one started some other way says to quit it
on the Mac.

OpenXR apps running that are not in the library are listed above it, under "Running, not in
library": Add to library reads the running app (its program or bundle, arguments and working
folder) and opens the Add form filled in, for you to check and add.

The app talks to openloopd over its control socket (`openloop-control`) and changes only what
openloopd lets it change. A setting that needs a restart says so, and the window offers to
restart openloopd, which drops the headset's link for a moment.

It needs Node.js 24 and [pnpm](https://pnpm.io) besides the Rust toolchain.

| Command | Does |
| --- | --- |
| `scripts/app.sh dev` | Run the app against the installed openloopd, reloading as you edit |
| `scripts/app.sh build` | Build `OpenLoop.app` into `target/release/bundle/macos` |
| `scripts/app-model.sh <download.zip> [--no-controllers]` | Make the window's 3D headset from the Sketchfab download |
| `scripts/app.sh mock [--state <name>] [--period <s>]` | Run the app against a mock openloopd on a scratch socket. It cycles through no openloopd, no headset, an unauthorized headset, a link over adb and a link over USB networking with two apps; `--state` holds one of `no-daemon`, `no-headset`, `unauthorized`, `linked-adb` and `linked-usb`. Its telemetry is synthetic, with a short link drop every 4 minutes, and its exports and bug reports are real files |

`OPENLOOP_CONTROL_SOCKET` moves the control socket, for openloopd and the app alike; the mock
refuses to start without it, so it never takes the installed openloopd's socket. The app is not
in the workspace's default members, so `cargo test` does not build it; `cargo build -p
openloop-app` and `cargo test -p openloop-app` do.

## App library

openloopd keeps a library of apps and scripts that the OpenLoop app in the headset lists, with
their icons, and starts on the Mac: pick a tile with the trigger to start it, or to bring it to
the front if it already runs, and use its stop button to quit it. The desktop app's Library
edits the same list; from a shell or a script, `openloopd apps` does:

```sh
openloopd apps list
openloopd apps register --id ID --name NAME [--icon PATH] [--no-openloop-runtime] \
    (--bundle PATH | --command PROGRAM [--cwd DIR] [--env KEY=VALUE]...) [-- ARGS...]
openloopd apps launch ID
openloopd apps stop ID       # SIGTERM, then SIGKILL after 5 s
openloopd apps remove ID     # refused while the app runs
```

These talk to the running openloopd over its control socket, so use the installed binary,
`~/Library/Application Support/OpenLoop/openloopd` (run `scripts/openloopd.sh install` first if
it predates the library). An id is 1 to 64 of `a-z`, `0-9` and `-`; registering an id again
replaces that app. `--bundle` starts a `.app`; `--command` runs a program or script (a bare name
is looked up on `PATH`) in `--cwd`, else the program's folder. Arguments after `--` go to
either. Every app gets OpenLoop as its OpenXR runtime (`XR_RUNTIME_JSON`) unless
`--no-openloop-runtime`, so it streams to the headset whichever runtime the Mac has active, and
its output goes to `~/Library/Logs/OpenLoop/apps/ID.log`. `--icon` takes a PNG, JPEG, ICNS or
SVG; a bundle shows its own icon without one, and an app with no icon gets a lettered tile.

For example, to start [Kenbu][kenbu], a Godot 4.7 project, from
the headset with Homebrew's `godot`, from Kenbu's folder:

```sh
alias openloopd="$HOME/Library/Application\ Support/OpenLoop/openloopd"
openloopd apps register --id kenbu --name Kenbu --command godot \
    --icon /Applications/Godot.app/Contents/Resources/GodotLG.icns -- --path "$PWD"
openloopd apps launch kenbu   # or pick Kenbu in the headset
```

Kenbu has no icon of its own, so this borrows Godot's; give `--icon` a PNG of the game's
instead when it has one. Anyone who can reach openloopd's control socket can make it run any
program, but only your user can; anything that can connect to the headset's port on this Mac
can start and stop the registered apps. See
[App library](docs/ARCHITECTURE.md#app-library).

## Media

The OpenLoop app in the headset browses your files on the computer: your home folder, where it
opens, its Pictures, Videos, Movies, Music and Downloads, and drives as they are mounted. It
shows photos and plays movies, with their subtitles, on a large screen in front of you, and plays
music with its album art and a visualizer all around you. openloopd lists the folders, sends
pictures (a photo, a movie's poster or a frame of it, a song's album art) and plays movies and
songs, converting what the headset cannot decode with `ffmpeg`. Install `ffmpeg` (with `ffprobe`)
for it. It only ever reads your media: files are opened read-only, on Linux a drive's without
touching their access times (a home-folder file someone else owns can have its access time
moved), nothing is written beside them, and hidden files and anything outside those places stay
out of reach. The pictures it makes are kept in its own cache.

In the menu, **Files** shows a folder ten entries at a time: point and pull the trigger on a
folder to open it, a photo to show it, a movie or a song to play it; **Up** goes to the folder
above, and the thumbstick turns the pages. A song plays on through the rest of its folder.
**Playing**, there while something plays, shows its art, where it is (pull on the bar to go
there) and its buttons, among them the visualizer: Aurora, Bars, Nebula or Off. A movie's
Playing page, and Settings for photos too, sets the screen: its **Size**, from Small to Cinema
(a larger screen also stands further away), its **Curve**, from Flat to Wrap, and **Theatre**,
which puts you in a dark cinema hall lit by the picture while a photo or a movie is up
(passthrough and a song's visualizer take its place). The headset remembers them. Opening a
photo or a movie closes the menu; with the menu closed and no app streaming:

| | A photo is up | A movie plays | A song plays |
| --- | --- | --- | --- |
| A or X | | Pause, resume | Pause, resume |
| B or Y | Close it | Open the menu | Open the menu |
| Thumbstick left, right | Previous, next photo | Back, forward 10 s | Previous, next song |
| Thumbstick up, down | Larger, smaller screen | Larger, smaller screen | Next, previous visualizer |

Recentering, from the system or the menu, brings the screen back in front of you. See
[Media](docs/ARCHITECTURE.md#media).

## Wi-Fi

Without a cable the headset reaches openloopd over Wi-Fi, encrypted, on the local network only,
with nothing in between. openloopd lets in only the headsets it has paired:

- **Pair over USB:** link the headset up over USB once, and it is paired from then on.
- **Or at the computer:** open OpenLoop in the headset, then run `openloopd wifi pair` (with the
  alias from [App library](#app-library)). It pairs the headset refused in the last ten minutes,
  or, if none was, the next one to connect in the next two minutes. If several were refused in
  that time it pairs none and lists them: choose one, as `openloopd wifi` shows them, and run
  `openloopd wifi pair KEY` with the start of its key.

```sh
openloopd wifi                 # this computer's key and address, and the headsets paired and refused
openloopd wifi pair [KEY]      # pair the headset just refused, or the one whose key starts with KEY
openloopd wifi forget KEY      # unpair one, cutting its link
```

The headset prefers USB: it uses Wi-Fi only when neither USB networking nor adb connects, and
moves onto USB networking when that comes up. It finds the computer over mDNS, or at the address
the computer gave it over USB.

A firewall must let in the UDP port `openloopd wifi` shows: 47801 unless `wifi_port` (see
[Settings](#settings)) says otherwise or that port is taken, when openloopd takes any free one.
With ufw on Linux, run `sudo ufw allow PORT/udp` with that port; `scripts/openloopd.sh install`
and `openloopd wifi` say so when ufw keeps it out. On macOS, allow
openloopd on the local network if it asks (System Settings › Privacy & Security › Local Network).
See [Wi-Fi](docs/ARCHITECTURE.md#wi-fi).

## Tests

```sh
cargo test                     # never touches a headset
./scripts/e2e.sh               # hello_xr against a fake headset, in-process and through openloopd
./scripts/e2e.sh --inprocess   # in-process only; needs no signing certificate
cargo test -p openloop-stream --release --test encode_latency -- --ignored composed_frames
```

`scripts/e2e.sh` fails unless the video arrives at the headset's refresh rate, every stream
starts with a keyframe and frame indices have no gaps. Through openloopd, it also kills one app
mid-stream, checks that a second app takes over the same headset link, and checks the app's
sound. It never touches adb, port 47800, the installed openloopd, Core Audio or a running app; its
openloopd runs under a throwaway launchd label, signed with `OPENLOOP_SIGN_IDENTITY`. The last
command checks the encode-latency gate on this Mac's media engine. See
[Testing](docs/ARCHITECTURE.md#testing) and the
[quality gates](docs/ROADMAP.md#quality-gates).

## Troubleshooting

- **The app fails at `xrCreateInstance` with `XR_ERROR_RUNTIME_UNAVAILABLE`.** The runtime
  could not reach a openloopd it trusts. Check `./scripts/openloopd.sh status`,
  `./scripts/openloopd.sh log` and the signing setup in [step 3](#3-sign-and-start-openloopd).
- **The headset does not connect.** `adb devices` should list it as `device`; `unauthorized`
  means the headset is waiting for you to allow USB debugging. openloopd recreates the
  `adb reverse` tunnel every few seconds, and its log says what it sees.
- **Which way is the headset linked?** The headset menu's status line ends in `· adb` or
  `· USB networking`. On the Mac, `./scripts/openloopd.sh status` ends with openloopd's last
  `headset connected over adb` or `headset connected over USB networking` line (or `headset
  disconnected`), and `./scripts/openloopd.sh log` shows each change as it happens.
- **The headset stays on adb instead of USB networking.** openloopd's log says which way the
  headset connected, and after 30 s on adb it says once that USB networking is not up. Allow USB
  networking in the headset, and allow the accessory on the Mac while the Mac is unlocked; if the
  cable went in while the Mac was locked, plug it in again. In System Settings › Network the
  headset's USB network is a network service of its own, which must not be disabled. With the
  Mac's firewall in stealth mode (`/usr/libexec/ApplicationFirewall/socketfilterfw
  --getstealthmode`) the headset cannot find the Mac on its USB network. The headset's log (`adb logcat -s OpenLoop`) says what it saw.
- **The headset does not connect over Wi-Fi.** In the headset the menu says when the computer
  has not paired it: link it up over USB once, or run `openloopd wifi pair`. `openloopd wifi`
  shows the headsets it refused lately, and whether a firewall keeps them out. The headset and
  the computer must be on the same network, and one that isolates its clients from each other
  (as guest networks do) keeps them apart.
- **Apps on the Mac hang when they start playing sound** after a permission prompt was left
  unanswered. Answer any prompt on screen, then restart the Mac's audio services (or the Mac):
  `sudo killall coreaudiod`, then `sudo launchctl kickstart system/com.apple.audiomxd`. Run
  `./scripts/openloopd.sh audio-permission --prompt-answered` afterwards.

## How it works

```mermaid
flowchart LR
    subgraph mac["Mac"]
        app["OpenXR app<br/>hello_xr, Godot, ..."]
        loader["Khronos OpenXR loader"]
        runtime["libopenloop_runtime<br/>OpenXR API, Metal swapchains,<br/>compositor, HEVC encoder"]
        openloopd["openloopd, a per-user launchd agent<br/>headset link over USB networking or adb,<br/>clock sync, tracking, haptics, sound capture"]
        app --> loader --> runtime
        runtime <-->|NSXPC setup calls, shared-memory records and rings| openloopd
    end
    subgraph quest["Meta Quest 3"]
        client["OpenLoop app<br/>HEVC decode, OpenXR layers,<br/>sound playout, menu"]
    end
    openloopd -->|video, sound and haptics over USB-C| client
    client -->|poses, input and device profile| openloopd
```

- **The app's process.** The Khronos loader finds `libopenloop_runtime.dylib` through the runtime
  manifest. The runtime implements the OpenXR API in the app's process. Today it also composites
  each frame and encodes it with VideoToolbox; a planned change moves both into openloopd.
- **openloopd** owns the headset, so an app never does. The runtime reaches it over NSXPC for
  setup calls and through shared memory for everything that happens every frame. openloopd runs
  the USB link (one TCP stream, over USB networking or through `adb reverse`), maps the Mac's
  clock to the headset's, publishes tracking and captures the app's sound.
- **The Quest app** is pure Rust. It decodes each frame with MediaCodec and submits it with the
  pose it was rendered for; the headset's compositor does lens distortion and reprojection.
  AAudio plays the sound at the time it is due.
- **One clock.** Every time the app sees is in the Mac's monotonic clock. A frame's predicted
  display time and its sound are both set the same pipeline latency ahead, so they line up.

[`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) is the full design: processes, the runtime ↔
openloopd contract, time, audio, transports, headsets and video quality.

## Repository layout

| Path | What |
| --- | --- |
| `packages/rust/runtime` | `libopenloop_runtime`, the OpenXR runtime the loader loads |
| `packages/rust/ipc` | The runtime ↔ openloopd contract: NSXPC and shared memory |
| `packages/rust/protocol` | The wire protocol, shared with the Quest app |
| `packages/rust/stream` | Link, clock sync, poses, compositor, encoder |
| `packages/rust/audiotap` | Core Audio process-tap capture for openloopd |
| `packages/rust/playout` | The headset's audio playout, testable on the Mac |
| `packages/rust/openxr-abi`, `openxr-gen` | OpenXR C types and the runtime's dispatch table, generated from the Khronos headers and registry |
| `packages/rust/fake-headset`, `e2e` | The scripted headset and the end-to-end check behind `scripts/e2e.sh` |
| `apps/openloopd` | openloopd, the per-user agent that owns the headset |
| `apps/openloop-app` | The desktop app: a Tauri shell and a Svelte window, and a mock openloopd for working on it |
| `apps/quest` | The Quest app |
| `examples/godot` | Stock Godot projects, the developer-facing acceptance test |
| `scripts` | SDK build, bindings, run, openloopd, Quest packaging and the end-to-end check |
| `third_party/OpenXR-SDK-Source` | The Khronos OpenXR SDK, a pinned git submodule |
| `docs` | Architecture and roadmap |

## Direction: beyond the Mac and the Quest 3

OpenLoop is meant to become a cross-platform OpenXR framework: runtimes for several host systems
and client apps for several headsets, speaking one protocol. These are plans. None of them has
started, and none has a date.

- **More headsets.** The host never assumes a headset. A client sends a device profile when it
  connects (displays, codecs, interaction profiles and features), and the host configures
  itself from it ([Headsets](docs/ARCHITECTURE.md#headsets)). The candidates are:
  - other Android OpenXR headsets, starting with the Quest models the app already declares,
    which need a profile and any quirks;
  - a Linux client for Valve's Steam Frame;
  - an Apple Vision Pro client.
- **More hosts.** The macOS-specific parts are the Metal graphics binding, the NSXPC and shared
  memory between the runtime and openloopd, the Metal compositor, VideoToolbox, Core Audio capture
  and launchd. A host for another system, such as Linux or Windows, would replace those with
  that platform's graphics bindings (for example Vulkan), IPC, encoder, audio capture and service
  manager. It would share the wire protocol and the clients.
- **Wi-Fi** for every client.

If you would like to work on a host or a client, please open an issue first so the design can
be agreed before the code.

## Contributing

OpenLoop is built by a human maintainer who directs AI coding agents and reviews their work.
[`AI.md`](AI.md) is the single source of truth that every agent follows: `CLAUDE.md`,
`AGENTS.md`, `GEMINI.md` and the other agent rule files are symbolic links to it. Its rules apply
to human contributors too. AI is never attributed in commits: the human author owns every commit
and answers for every line in it.

Contributions are welcome, written by hand or with AI tools. Right now the most useful help is
testing on hardware we do not have and porting to other platforms (see
[Help wanted](#help-wanted)). [`CONTRIBUTING.md`](CONTRIBUTING.md) has
the rules, the checks to run, the commit policy and what to put in a hardware report.

## Licence

OpenLoop is licensed under either of

- the Apache License, Version 2.0 ([`LICENSE-APACHE`](LICENSE-APACHE)), or
- the MIT licence ([`LICENSE-MIT`](LICENSE-MIT)),

at your option. Copyright (c) 2026 The OpenLoop contributors.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in
the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without
any additional terms or conditions.

Third-party material and its licences are listed in
[`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md).

## Acknowledgements

- The Khronos Group's [OpenXR SDK](https://github.com/KhronosGroup/OpenXR-SDK-Source): the
  loader, headers, registry and `hello_xr`. OpenLoop's OpenXR bindings and dispatch table are
  generated from its headers and registry.
- The Rust crates OpenLoop builds on, among them the `objc2` family for Apple's frameworks,
  `openxr`, `android-activity` and `ndk` for the Quest app, and `glow`, `fontdue` and `glam`. The
  full list is in [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md).
- [Godot Engine](https://godotengine.org), whose stock OpenXR support is OpenLoop's acceptance
  test.
- [OXRSys](https://github.com/demonixis/oxrsys), an earlier open-source OpenXR runtime for macOS
  that streams to Quest headsets. It was studied as prior art while OpenLoop was designed. OpenLoop
  contains none of its code.

## Trademarks

OpenLoop is an independent project. It is not affiliated with, endorsed by or sponsored by The
Khronos Group, Meta, Apple, Valve, Google or the Godot Foundation. OpenXR and the OpenXR logo are
trademarks owned by The Khronos Group Inc. Meta Quest, Apple, Mac, macOS, Metal, Apple Vision Pro,
Steam Frame, Android, Godot, Unity and Virtual Desktop are trademarks of their respective owners.
These names are used only to describe what OpenLoop works with, is planned to work with or is
compared with. The full list is in
[`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md#5-trademarks).

[kenbu]: https://github.com/sosweetham/kenbu
