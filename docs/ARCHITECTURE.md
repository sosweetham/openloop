# OpenLoop — Architecture

OpenLoop is an OpenXR runtime for macOS whose display and tracking hardware is a Meta
Quest 3 reached over USB-C or Wi-Fi ([Wi-Fi](#wi-fi); tuned for apps' streams in R5). Apps link the Khronos loader as usual; the
loader finds OpenLoop through its runtime manifest.

This page is the design that R2 completes; [`ROADMAP.md`](ROADMAP.md) § R2 stages the move and
[Today](#today) says where it stands.

## Processes

```
 OpenXR app (hello_xr, Godot, ...)
   │  Khronos loader → runtime manifest → libopenloop_runtime.dylib
   ▼
 libopenloop_runtime (in the app's process)
   OpenXR API surface: instance, session state machine, spaces,
   actions, Metal swapchains, frame loop
   │  control  NSXPC over openloopd's Mach service, setup calls only
   │  data     xpc_shmem: wait-free records and SPSC rings, no message per frame
   │  GPU      MTLSharedTextureHandle swapchain images, MTLSharedEvent ordering
   ▼
 openloopd (per-user launchd agent)
   headset link · USB networking or adb tunnel · clock sync · tracking · frame pacing
   Metal compositor → VideoToolbox HEVC · Core Audio process tap
   media service: the wearer's folders, pictures, movies and songs
   transports: USB (TCP) | Wi-Fi (QUIC between iroh nodes)
   │
   ▼  video, audio, haptics           ▲ poses, input, display timing
 Quest client (native Android app, OpenXR on the headset)
   MediaCodec decode → submit with the pose each frame was rendered for,
   so the headset reprojects and distorts against its latest pose;
   AAudio plays the app's sound at its presentation time
```

**The service owns the headset; apps never do.** An app crashing never drops the
link, and the design leaves room for several apps and system UI.

**On the Mac, OpenLoop is background software and never takes a Dock slot.** `openloopd` is a
per-user launchd agent that starts at login and runs whether or not any UI is open. The only
visible surface is the desktop app (`apps/openloop-app`, Tauri): a tray icon in the menu bar,
under the accessory activation policy with `LSUIElement` set, whose menu shows how the headset
is linked and opens a window with `openloopd`'s state, settings, apps and log. Closing the window
hides it and leaves everything running. Stream statistics are not in `Status` but in the
[Control API](#control-api)'s telemetry requests (see [Telemetry](#telemetry)), which the
window's charts are to poll; the tray does not show them yet.

**The headset does lens distortion and reprojection.** OpenLoop composites layers,
encodes and tags every frame with its render pose; the Quest's own compositor does
the rest.

## Runtime ↔ openloopd

**Control plane: NSXPC.** `openloopd` checks in with launchd for the Mach service
`dev.openloop.openloopd`, and the runtime connects to it with `NSXPCConnection` when the app
creates its first instance; if it cannot, `xrCreateInstance` fails at once with
`XR_ERROR_RUNTIME_UNAVAILABLE`. `OPENLOOP_SERVICE` points the runtime at another Mach service,
which is how tests reach a `openloopd` of their own. Calls are rare and setup-only (hello with versions and the GPU's
`registryID`, session begin and end, swapchains, shared events): XPC allocates on every
message, so nothing with a frame-rate cadence uses it. NSXPC is the only transport that
carries Metal's shared handles, and `NSXPCInterface` takes only protocol metadata emitted by
clang, so the protocol is the tree's one Objective-C file (in `packages/rust/ipc`, compiled by
its `build.rs`). Everything else is Rust: objc2 for
NSXPC, hand-written libxpc FFI for shared memory.

**Data plane: shared memory.** `openloopd` creates an `xpc_shmem` region for each client and
passes it over the connection. Every field has exactly one writing process, so a crashed peer
leaves nothing locked.
- What real-time threads read (headset profile, tracking, clock mapping, frame timing, focus,
  recenter and keyframe-request counters) is published in wait-free multi-slot records: the
  writer fills a ring of seqlocked slots and never touches the one it published last, so a read
  succeeds on its first copy unless the writer publishes N−1 more values during it. A plain
  seqlock reader can stall for as long as its writer keeps writing, and a classic triple buffer
  allows only one reader, where these records have readers in both processes.
- Frame submissions, haptics and, until S3, encoded video go through fixed-capacity
  single-producer, single-consumer rings.
- A waiting thread sleeps on a word in the region (`os_sync_wait_on_address`, shared);
  waking it never blocks the writer.

**GPU: shared textures and shared events.** Swapchain images are Private-storage textures
from `newSharedTextureWithDescriptor:`, passed between the processes as
`MTLSharedTextureHandle`. IOSurface-backed textures cannot be arrays, mipmapped or depth
(Godot renders multiview into two-layer arrays), and XR_KHR_metal_enable requires Private
storage. A shared texture only works on the GPU that made it, so the runtime hands the app
`openloopd`'s device, matched by `registryID`. At `xrEndFrame` the runtime signals an
`MTLSharedEvent` on the app's command queue; `openloopd`'s compositor waits for it on its own
queue (Metal 4 `MTL4CommandQueue`), composes, and signals a second event that
`xrWaitSwapchainImage` checks before handing the image back.

**The app must render into swapchain images on the queue it passed in
`XrGraphicsBindingMetalKHR::commandQueue`** ("a Metal command queue to be used for
rendering", XR_KHR_metal_enable). Metal orders nothing across queues, so work on any other
queue may still be writing when `openloopd` reads.

**Failures stay on their side.** When an app dies, `openloopd` signals that client's events
past any pending wait, so its own queue never stalls, drops the client's textures and keeps
the headset link. While `openloopd` is gone the runtime holds the last pose and paces itself,
and `xrWaitSwapchainImage` returns `XR_TIMEOUT_EXPIRED` at its timeout instead of waiting on
a dead peer.

**Identity.** `openloopd` serves only its own user. It is signed with an Apple Development
identity under the fixed identifier `dev.openloop.openloopd`, with the hardened runtime and the
`com.apple.security.device.audio-input` entitlement, and embeds an Info.plist
(`__TEXT,__info_plist`) with the same bundle identifier, so the audio-capture permission survives
rebuilds. The runtime talks to nothing that fails `openloop_ipc::openloopd_requirement()` (that
identifier, signed by the team the runtime was built for, `OPENLOOP_TEAM_ID`, which
`scripts/signing.sh` reads from the signing certificate): any process of the user's can
register a Mach service name, but not sign as `openloopd`. A build without a team checks the
identifier alone.

**On Linux.** The control plane is a `SOCK_SEQPACKET` Unix socket in `$XDG_RUNTIME_DIR/openloop`, or
`/tmp/openloop-<uid>` when `XDG_RUNTIME_DIR` is unset or empty, a folder only its user can enter,
named by `--service` (or given as a path), one request or reply to a packet. The listener holds a
`flock` on `<socket path>.lock` beside it while the daemon runs, so two daemons never take the same
socket; the lock file stays after exit, which is harmless. Each end checks the
other's uid with `SO_PEERCRED`, which stands in for the code-signing requirement. The session region
is a memfd passed with `SCM_RIGHTS`, a waiting thread sleeps on a word in it with `futex(2)`, and
`XrTime` is `CLOCK_MONOTONIC`. systemd runs `openloopd` as the user service `openloopd.service`,
which `scripts/openloopd.sh install` sets up, started with the graphical session so the apps it
launches find the display. The runtime is macOS only for now, with no Vulkan swapchains, compositor
or encoder, so on Linux `openloopd` links the headset and serves it everything but an app's stream.

## Control API

The desktop app (`apps/openloop-app`, crate `openloop-app`) is the client: it sees and changes
`openloopd` through a second, unrelated channel, a Unix domain socket carrying one JSON object per
line, the contract in `packages/rust/control` (`openloop-control`). It carries no frame, pose or
audio data, and the runtime never uses it. For development,
`apps/openloop-app/src-tauri/examples/mock_openloopd.rs` serves the same socket with scripted
states, and synthetic telemetry kept, queried and exported by `openloopd`'s own `telemetry/`
catalog, live window, export and archive code, which it includes by path. The app is a workspace member but not a default member, so `cargo test` does not build
it.

- **Socket.** `~/Library/Application Support/OpenLoop/control.sock`, or `OPENLOOP_CONTROL_SOCKET`.
  `openloopd` binds it under a temporary name, makes it `0600` and only then renames it into
  place, so no other user can ever connect; it also checks each peer's uid (`getpeereid`). A
  socket file that answers belongs to another `openloopd` and is left alone (that instance runs
  without a control API and logs why); one that does not is stale and replaced. The socket is
  removed on a restart and on SIGTERM (`launchctl bootout`, `kickstart -k`). A missing control
  API never stops the headset link.
- **Protocol.** The client writes a `Request` line, `openloopd` answers with one `Response` line,
  and the connection stays open for the next; both are internally tagged
  (`{"request":"status"}`, `{"response":"applied","restart_needed":true}`). A line that is not a
  request is answered with `Error` and the connection goes on. `Status` carries
  `openloop_control::PROTOCOL`, which both sides refuse to differ on.
- **Threads.** An accept thread and a thread per connection (at most eight), none real-time. A
  `Status` copies what the rest already publishes: the headset state (its lock held only to copy
  a few fields, as the NSXPC service does), the session list (its lock held only to clone the
  handles, never with the headset state's, which the link thread takes first), the adb keeper's
  last device list, and the USB network's interface; it then reads the I/O Registry and the
  permission files itself.
- **Status.** Settings in effect (`running`) and in the file (`saved`); headsets, the link, the
  apps' sessions and the audio path. Headsets merge the Quests on USB (Meta's `idVendor` in the
  I/O Registry, with their product name and serial), adb's devices from `host:track-devices-l`
  (state, model, whether the tunnel is in place; matched to USB by serial, which is also adb's)
  and the USB network's interface (matched by the serial of the USB device under it). The link
  does not say which device it came from: over USB networking it is the headset the network is
  on; over adb it is the only tunnelled headset, else the only headset, else none is marked. An
  instance on any port but 47800 reads no USB and asks no adb server, as a test instance must.
- **Settings and precedence.** `settings.json` beside the socket (`OPENLOOP_SETTINGS` moves it),
  written whole through a temporary file. At start `openloopd` takes the file (the defaults if it
  is missing, and with a warning if it is broken), then `OPENLOOP_AUDIO`, `OPENLOOP_USB_PORT` and
  `OPENLOOP_NCM`, then its flags, each over the one before; the plist `scripts/openloopd.sh`
  writes has flags only for the variables set at install. The rules that leave adb and USB
  networking alone off port 47800 apply after all three.
- **Apply.** Checks the settings (no port 0, an interface name of letters and digits, a
  telemetry cap of at most 100 GB), saves them and answers `restart_needed`: whether a start with
  the new file, under this run's environment and flags, would run with other settings than this
  one does. `telemetry_cache_mb` applies at once (the cache is trimmed before the answer, and
  `Status.running` shows it); every other setting applies at the next start, since each rebuilds
  a listener, the adb keeper or the capture. `play_on_mac` makes the tap `CATapUnmuted` instead
  of `CATapMutedWhenTapped`.
- **Restart.** Answers `Done`, written and flushed before anything else, then removes the socket
  and exits; the plist's `KeepAlive` has launchd start it again after its one-second
  `ThrottleInterval`. Until then the socket is gone, so a client sees connections refused for
  about a second. The headset's link drops for that
  moment, and apps' sessions are lost as with any `openloopd` exit (§ Today).
- **App library.** `RegisterApp`, `RemoveApp`, `LaunchApp`, `StopApp`, `AppIcon` and
  `Status.apps`; see [App library](#app-library).
- **StopSession.** Stops the app running a session, in the library or not. A run `openloopd`
  started goes to `StopApp` (its process group); any other process alone gets SIGTERM, and
  SIGKILL after the same 5 s grace if that pid still runs the same executable, so a reused pid
  is left alone. Its group is never signalled, since it may hold the shell that started it. The
  desktop app's Library uses it for apps started outside OpenLoop.
- **Telemetry.** `TelemetryCatalog`, `Telemetry`, `TelemetryUsage`, `TelemetryExport`,
  `TelemetryClear` and `TelemetryDump`; see [Telemetry](#telemetry). Export and dump wait up to
  120 s for their answer.
- **Log.** The last lines (at most 5000) of the file `openloopd`'s stderr goes to, found with
  `F_GETPATH`: launchd's `StandardErrorPath`, `~/Library/Logs/OpenLoop/openloopd.log`.
- **AudioPermission and AudioCheck.** Submit the same one-shot launchd job
  `scripts/openloopd.sh audio-permission` or `audio-check` does, for the binary `openloopd` runs
  from, so the grant is still `openloopd`'s own (§ Audio), with the same refusals: a recorded
  block (the answer names the `--prompt-answered` command to run at the Mac), a run still
  loaded, or a system alert on screen. The answer comes when the job ends, at most 300 s for the
  prompt and 120 s for the check, with the job's `OUTCOME` line; `call` waits
  `Request::timeout` for it (330 s and 150 s, 5 s for every other request), and
  `call_with_timeout` waits as long as it is told. A process
  that is not itself a launchd job refuses both and names the script.

## App library

Apps and scripts registered with `openloopd`, which the headset lists and starts on the Mac: a
wearer registers Kenbu once, then starts it from OpenLoop's menu in the headset. `openloopd`
keeps the list, starts and stops the programs, makes their icons and serves both the headset and
the [Control API](#control-api). It has no game logic of its own: an app is a command line.

- **Registry.** `apps.json` beside the settings (`OPENLOOP_APPS` moves it), `{"apps": [...]}` of
  `openloop_control::RegisteredApp` in registration order, written whole through a temporary
  file before a change takes effect. At start a missing file is an empty library and a broken
  one is logged and treated as empty (and replaced at the next registration); an entry that
  fails the checks, or repeats an id, is logged and skipped. The checks: `valid_app_id`, a name
  of 1 to 100 printable characters, absolute paths (bundle, program, working folder, icon), and
  environment names without `=`. `RegisterApp` with a known id replaces that app and keeps its
  run. `RemoveApp` refuses an app that is running (the answer says to stop it first), so a
  removal never kills anything as a side effect.
- **Numbers.** The headset names apps by a `u32` that `openloopd` gives each one on load or on
  registration, from 1 up, never reused within a run, and kept by a re-registration of the same
  id. They mean nothing across restarts, which is why the headset relearns them from every
  `Library`.
- **Launch.** Everything runs on the library's own thread, the control API's threads and one
  reaper thread per running app; none is real-time and none is the link thread. A bundle starts
  as its executable, `Contents/MacOS/<CFBundleExecutable>` (read with `plutil`), with the
  registered arguments and `/` as its working folder; a command runs its program with its
  arguments, in its `cwd` or else the program's folder, with its environment added to
  `openloopd`'s. Running the executable, not `open -n -W`, is what gives `openloopd` the app's own
  pid to report, signal and match to its OpenXR session, and passes it the environment;
  `open` would give only the pid of `open`. Either way stdin is `/dev/null`, stdout and stderr
  are appended to `~/Library/Logs/OpenLoop/apps/<id>.log` (`--app-logs` moves the folder; a log
  over 8 MB starts afresh), and the app leads a process group of its own. The app is then
  `openloopd`'s child, so macOS treats `openloopd` as the process responsible for it (a
  permission prompt the app causes names `openloopd`), and an `openloopd` restart leaves it
  running but forgotten. One run per app: launching a running app starts nothing.
- **Runtime.** With `openloop_runtime` (the default) the app gets `XR_RUNTIME_JSON` set to
  OpenLoop's runtime manifest, whichever runtime the Mac has active, and, for an `openloopd`
  serving another Mach service than the default, `OPENLOOP_SERVICE`. The manifest is
  `OPENLOOP_RUNTIME_JSON` from `openloopd`'s environment; else the one `scripts/run.sh` writes,
  `build/openloop_runtime.json` in the checkout `openloopd` was built from; else, when that
  checkout's `target/` holds a built `libopenloop_runtime.dylib` (its own profile first), a
  manifest for it that `openloopd` writes beside `apps.json`. With none, the launch fails and
  says so.
- **Stop.** SIGTERM to the app's process group, SIGKILL to it 5 s later if it is still there.
  A reaper thread waits for the app with `waitid(WNOWAIT)`, so it is reaped only under the
  registry's lock and its pid can never be signalled after reuse. `last_error` records a failed
  start, a nonzero exit, a death by signal, or a kill after the grace period; a clean exit and
  an exit after a stop leave it empty.
- **In front.** An app is in front when its pid, or its process group, is the pid or audit-token
  pid of the session in front (the session begun last). `LaunchApp` for an app that is running
  makes its newest running session the one in front, as `xrBeginSession` does (video, sound and
  haptics follow), and for a bundle also runs `open -a` on it, which brings its windows forward
  on the Mac: LaunchServices activates the instance that checked in rather than starting
  another. A command's windows are not brought forward. A running app with no running OpenXR
  session cannot be put in front: the control API answers so, and the headset gets an
  `AppNotice`.
- **Icons.** From `icon` (PNG, JPEG, ICNS; SVG and the other formats ImageIO reads also work)
  or, for a bundle without one, its Info.plist's `CFBundleIconFile`, then `CFBundleIconName`, as
  an `.icns` in `Contents/Resources` (an icon only in an asset catalog is not found). A PNG is
  decoded in-process with the `png` crate; anything else is first converted by macOS's own
  `sips -s format png --resampleHeightWidthMax 128`, which reads every format ImageIO does
  without linking ImageIO, and decoded the same way. The image is scaled to fit 128 × 128,
  keeping its aspect, averaging the pixels each output pixel covers weighted by alpha, and
  centred on transparency. Icons are made on first use outside the registry's lock, kept per
  registration, and made again when a registration changes its icon or launch. An app with no
  icon, or one that does not decode (logged), gets no `AppIcon`; the headset draws its own tile.
- **Protocol.** `Library` (kind 15) once the headset has said hello and again whenever the list
  or any app's `running` or `in_front` changes, replacing the list before it; then `AppIcon`
  (16) for each listed app not yet sent its current icon on this link, on the video lane so it
  never delays poses or clock pings. The headset's `LaunchApp` (17) and `StopApp` (18) reach the
  library's thread from the link thread's observer through a channel, so the link thread only
  hands them on; a launch or stop that fails, a running app with no session to put in front, or
  an app that exits on its own with an error (status or signal) is answered with `AppNotice`
  (19), a sentence for the wearer. The library's thread sends through the `Headset`, as the
  video forwarder and the audio sender do, and also wakes every 250 ms to escalate stops and
  resend the list if the session in front changed; session changes and exits wake it at once,
  so the headset hears of them within milliseconds.
- **Control API.** `RegisterApp`, `RemoveApp`, `LaunchApp` (answers once the app has started,
  or has been put in front, or has failed), `StopApp` (answers once SIGTERM is sent; stopping
  an app that is not running is `Done`), `AppIcon` (`Response::Icon`, the same pixels the
  headset gets) and `Status.apps`. `Done` and `Error` messages are full sentences, since the
  desktop app shows them as they are. `openloopd apps list | register | remove | launch | stop`
  is a command-line client of the same requests, for scripts.
- **The headset.** The Quest client's network thread folds Library, AppIcon and AppNotice into
  its own copy of the library and hands the render thread an immutable snapshot on every
  change; it is emptied when the link drops. The menu has two pages, Library and Settings.
  Whenever the link is up and nothing streams, the panel opens by itself on Library, and closes
  by itself when a stream starts if it opened that way; holding the left menu button opens it
  any time. Eight tiles a page with ‹ › paging: icon (or a coloured tile with the initial until
  it arrives), name, and a Running / In front / Starting… / Stopping… badge. The trigger on a
  tile sends LaunchApp; a running app's tile has its own stop button (StopApp); the app in front
  closes the menu. A launch settles when the app is in front, a stop when it is no longer
  running, or on a matching AppNotice or 20 s without news. The render thread never sends:
  requests go through a one-slot lock-free mailbox the network thread drains after its next
  read.
- **The desktop app.** The desktop app's Library section lists Status.apps and calls
  RegisterApp, RemoveApp, LaunchApp, StopApp and AppIcon. It turns the icon's RGBA into a PNG
  data URL in Rust, caches it per registration, and checks ids with a copy of valid_app_id.
  File panels open in Rust (tauri-plugin-dialog), so the webview has no file-system permission
  of its own and only receives the path the user chose. The tray's Launch menu lists the library
  and sends LaunchApp; failures surface as AppEntry::last_error.
- **Adding a running app.** Each `AppSession` carries `app_id`, the registered app it is a run
  of: one `openloopd` started (its pid or process group) or one whose executable it runs. For a
  session without one, `DraftApp { session }` reads the process from the kernel (`proc_pidpath`,
  `KERN_PROCARGS2`, the working folder from `PROC_PIDVNODEPATHINFO`; `apps/openloopd/src/process.rs`)
  and answers a registration: a bundle's main program becomes `Launch::Bundle` with its
  arguments, anything else `Launch::Command` with its arguments and working folder (never its
  environment), named after what the app told OpenXR, with an id no app has. Nothing is
  registered: the desktop app's Library lists such a session under "Running, not in library"
  with "Add to library", which opens the Library's form filled in, for the person to check and add.
- **Security.** Registering an app is asking `openloopd` to run a program as this user, so
  anyone who can reach the control socket can make `openloopd` run any program they name. The
  socket is this user's alone (`0600` in a folder of theirs, and the peer's uid is checked), so
  that is no more than the user can already do. The headset can start and stop registered apps,
  and the headset protocol has no authentication, so whatever can take the headset's place can
  too, though it cannot register new ones or change their command lines: any local process,
  of any user, that connects to the headset's listener on `127.0.0.1`, and with
  `--ncm-interface` anything on that link (see [Transports](#transports)).

## Telemetry

Everything traceable about the link, the video, the sound, the tracking and the headset, as named
time series for the desktop app's charts, kept on disk for later and exported or dumped for bug
reports. The code is `apps/openloopd/src/telemetry/` and, on the headset, `apps/quest/src/stats.rs`.

**Sources and their cost on hot paths.** Hot paths only bump relaxed atomics; nothing on them
locks, allocates or formats for telemetry.
- Each `StreamLink` (`openloop-stream`) counts the bytes and messages it sends by kind (urgent:
  control, pings, haptics, the library; audio; video and icons), the bytes it reads, the senders
  queued for it (now and the most since the last sample), the time each waited for the link and
  took to write (count, sum, max), and writes over 5 ms (`link::STALL`, stalls). That is three
  `Instant::now()` and about ten atomic adds per message.
- The session forwarder counts each access unit of the session in front: submitted, sent,
  keyframes, bytes, dropped (stale, waiting for a keyframe, no headset), frame indices the app
  skipped, and records frame start to encoded, the interval between encoded frames, encoded to
  forwarded, forwarding to sent and sent to display time (`telemetry::Counters`, in `Hub`). The
  audio sender counts packets sent and dropped and the frames the capture lost to overruns; the
  link thread's observer counts tracking samples and keyframe requests.
- The headset's own numbers come in `ClientStats` (kind 20, client to Mac, once a second,
  fields only appended; an older Mac skips it, an older client never sends it and its rows are
  simply absent): video frames received, decoded, displayed, skipped before decoding (backlog cut
  or waiting for a keyframe) and late (first shown more than half a display period after the
  display time they were rendered for), decode time (queueing to decoded picture), lateness,
  the decoder's deepest queue, bytes read, display frames run with OpenXR's predicted period, the
  interval between predicted display times and frames missed (an interval over 1.5 periods),
  audio packets played, late, lost, dropouts and AAudio underruns, the audio buffered, battery
  percent and charging (`BatteryManager`), thermal status (`PowerManager`, API 29) and the
  route. The network, decoder and render threads only bump atomics (`stats::Counters`); a stats
  thread of its own reads the battery and temperature through JNI every 10 s, builds the report
  and writes it under the link's writer lock, like a pong (§ Transports). "Superseded" (decoded,
  never displayed) is decoded minus displayed on the Mac's side.

**Sampling.** One thread, `openloopd-telemetry`, samples on an absolute 30 Hz grid. Each tick it
copies a few fields out of the headset state under its lock, as the control API does, and
records three tracks:

| Track | Rate | Series |
| --- | --- | --- |
| `scalars` | 10 Hz | link up and route, the latest clock ping's round trip and the mapping's, clock offset drift since the link came up, bytes/s sent per lane and received, Mbit/s sent, most senders queued, stalls/s, longest wait, write time; video frames submitted, sent, dropped (and why) and lost before `openloopd` per second, keyframes/s, bitrate, frame start to encoded, encoded frame interval, encoded to forwarded, forwarding to sent, sent to display time (means, and maxima where they matter), keyframe requests/s; session count, running sessions and the session in front; audio packets sent and dropped per second, capture overrun frames/s; tracking rate, age of the latest sample and how far its time is ahead of its arrival, whether tracking is live |
| `poses` | 30 Hz, while tracking is live | head, left and right grip and aim: position (m), quaternion, yaw, pitch and roll (degrees; yaw about +Y, pitch about +X, roll about -Z, OpenXR's axes); each hand's tracked flag, trigger, squeeze, thumbstick and button and touch bits |
| `headset` | one row per `ClientStats` | the client's numbers above as rates per second and milliseconds, stamped with the report's arrival |

Rates are over the last second of samples, so a 10 Hz sample of a 90 Hz count is not ±10 %.
`TelemetryCatalog` lists every series with its id, name, unit, group (`link`, `video`, `audio`,
`tracking` or `headset`) and track; ids are a contract and are never reused for another meaning.
A value the source did not have (no link, an inactive controller) is no value: NaN in memory and
on disk, `null` over the API and in JSON, empty in CSV.

**Live window.** The last 10 minutes of every track in memory, columnar (about 6 MB with a
headset streaming). Rows of all tracks share one sequence number. `Telemetry { since, series,
max_points }` answers the rows after `since` (everything when unset, or when `since` is from
another run), of the series named, each track's rows as `t_ms` (Unix ms) and one value column
per series, at most `max_points` rows per track (default 1000, at most 20,000) by keeping every
n-th row counting back from the newest. `seq` is the next `since`; `gap` says rows after `since`
were aged out or thinned, so the client replaces what it holds instead of appending. A poll
copies only new rows, so 2 to 5 polls a second cost little.

**Cache on disk.** `~/Library/Caches/OpenLoop/telemetry` on macOS, else
`$XDG_CACHE_HOME/openloop/telemetry` or `~/.cache/openloop/telemetry`; `OPENLOOP_TELEMETRY` moves
it, which every test instance does. Every 5 s the rows sampled since are written as one gzip
member appended to the current chunk, `<first row's Unix ms>.olt.gz`; a chunk is closed after 10
minutes or an eighth of the cap (64 KB to 4 MB), and after each write the oldest chunks are
deleted until the folder is under `Settings.telemetry_cache_mb` (default 200; 0 keeps nothing on
disk). A lower cap applies at once. The sampler never waits for the disk: while an export or a
dump holds it, rows wait in memory (up to a minute's worth). The format, documented in
`telemetry/chunk.rs`: decompressed, `OLT1`, a catalog (each track's id and its series ids), then
rows of `u8` track index, `u64` sequence, `u64` Unix ms and an `f32` per series, little-endian.
It is binary because a JSON row of 64 pose floats at 30 Hz is several times the size and the
time to write; gzip members keep `gunzip -c` working and lose only the member being written if
`openloopd` dies. A reader maps series by id, so chunks from other builds still read. Measured
with the fake headset streaming: about 10 KB/s raw and 4.6 KB/s on disk (pose floats compress
poorly), so the default cap holds about 12 hours of streaming, and far longer idle, when only
the scalars are written and compress well.

**Requests.** `TelemetryUsage`: the folder, bytes, chunk count, oldest and newest time on disk,
the cap, and the live window's span and oldest row. `TelemetryExport { from_ms, to_ms, format,
path, series }` writes the range (open-ended when unset) as CSV (a header `t_ms,track,<series>`,
then a row per sample filling its own track's columns) or JSON (`{"format":
"openloop-telemetry", "version": 1, "series": [...], "tracks": [{"id", "rate_hz", "columns"}],
"rows": [[track index, t_ms, values...]]}`), streamed row by row from the chunks, or from the
live window when nothing is on disk. `TelemetryDump { from_ms, to_ms, path }` writes a `.tar.gz`
(ustar headers written by hand, gzip by `flate2`, which `png` already brings in): `manifest.json`,
`status.json`, `settings.json`, the last 8 MB of `openloopd.log`, the last 1 MB of each app log
written in the range, the session reports of the range and `telemetry.json`. Both refuse a path
that is relative, has `..`, lacks the format's extension (`.json`, `.csv`, `.tar.gz` or `.tgz`),
is in a folder that does not exist, is anything but a regular file, or lies in the cache; they
write through `<path>.partial` and rename it into place. The desktop app passes the path the
person chose in a save panel. `TelemetryClear` deletes every chunk and empties the live window.

## Time

`XrTime` is nanoseconds in the Mac's monotonic clock (`CLOCK_UPTIME_RAW`). Mac-initiated
pings map it to the headset's clock, keeping the fastest round trip; the mapping lives in one
place, and every time the app sees is in the Mac domain. From R2 S4, `xrWaitFrame` paces the
app to the headset's vsync, shifted earlier by the measured render, encode, transmit and
decode latency. Today it paces a local grid at the headset's nominal refresh rate and predicts
display the latency in the session's timing record ahead of each deadline.

**Display latency.** The record starts at `PIPELINE_LATENCY_NS` (40 ms) and is learnt from the
headset (`openloop_stream::DisplayLatency`): each `ClientStats` of the session in front carries the
mean lateness of the pictures it showed (first shown minus the display time they were rendered
for), and `openloopd` folds half of it into the latency, within 10 to 150 ms, republishing the
record when it moves by 1 ms or more; a new link starts again from 40 ms. Frames are then shown,
on average, at the time `xrWaitFrame` predicted, and poses located at that time are the ones the
player holds when they see it. Measured on a Quest 3 over USB networking at 90 Hz (3552x1856 HEVC):
frame start to encoded about 28 ms, decode 10 to 11 ms, every frame about 24 ms late against 40 ms,
so the record settles near 64 ms. The app's sound keeps the fixed `PIPELINE_LATENCY_NS`: a moving
audio delay would be heard. Frame start in telemetry and session reports is the display time less
the latency in effect.

**Latency file.** Poses for a display time are extrapolated from the newest tracking sample, and
an app that judges the player's motion against what was on screen (a rhythm game's hits) needs
to know how far: `openloopd`'s telemetry thread keeps `latency.json` in the state folder
(`OPENLOOP_LATENCY` moves it; an instance off port 47800 writes it only when that is set) while a
session runs in front with tracking arriving, rewritten once a second through a `.partial`
rename and removed when that stops: `{"format": "openloop-latency", "version": 1,
"updated_unix_ms", "display_latency_ms", "lateness_ms", "sample_age_ms", "pose_lag_ms"}`.
`sample_age_ms` is the mean of now minus the newest sample's time over the last second
(negative while the sample is the headset's own prediction ahead of now), `lateness_ms` the
headset's latest mean (0 once older than 3 s), and `pose_lag_ms` the display latency plus both,
never negative: how far behind the player a pose the app is given can be when its frame is seen.
Measured as above it is about 56 ms. An app reads it as a hint, checks `updated_unix_ms` is
recent and treats a missing file as no streaming; it is no part of OpenXR.

## Audio

`openloopd` plays the sound of the app in front in the headset. It captures that app with a
private, stereo-mixdown Core Audio process tap on its PID, taken from the audit token of the
app's NSXPC connection and carried by a private aggregate device (`openloop-audiotap`). The tap
is `CATapMutedWhenTapped`: the Mac is silent only while `openloopd` reads it, so the speakers come
back by themselves if `openloopd` stops. With `play_on_mac` (`--play-on-mac`) it is `CATapUnmuted`,
and the app plays on the Mac as well. The IOProc only copies into a pre-allocated ring stamped
with the capture time as `XrTime`; one non-real-time thread makes every other HAL call, since
each can stall for tens of seconds. Capture follows the session begun last: the next session's
app replaces it, and it stops when that session ends or its app's connection dies.

Each 5 ms packet is to be heard `PIPELINE_LATENCY_NS` (`openloop-stream`) after its capture, on
the headset's clock. A video frame is put on the headset's clock by the same mapping, and its
display time is the session's display latency after its frame deadline (§ Time), which starts at
the same figure and follows what the headset measures. Sound and picture of one app tick line up
while the two agree, apart from the app's own mix-to-capture time; when frames take longer than
`PIPELINE_LATENCY_NS` to reach the eye, the picture trails the sound by the difference.
The protocol carries only the headset's rate and channel count, so when the tap's rate differs
`openloopd` converts it with a windowed sinc band-limited to the lower rate, and the headset's
resampler only trims clock drift. A stream opens with `AudioStart` (again on every new link),
ends with `AudioStop`, and a headset in another format gets a new stream.

The Quest client's network thread writes packets straight into the player's ring, never
through the once-per-frame main loop. Its AAudio callback plays what is due at the instant
AAudio says its next frame will be heard, and a ±0.1 % resampling trim absorbs the drift
between the two audio clocks. When the output latency makes that schedule impossible, it
plays late and reports the offset rather than going silent.

**Permission.** Capture needs the System Audio Recording permission for `openloopd` itself.
`openloopd`'s Info.plist carries `NSAudioCaptureUsageDescription`, and TCC was seen keying a bare
binary's grants on its path and code requirement, so the prompt is answered once, at the Mac,
by the installed binary: `scripts/openloopd.sh audio-permission` runs it as a one-shot
launchd job that taps a silent `afplay`, and `scripts/openloopd.sh audio-check` then captures a
known tone through the same path and measures it. Either run that receives audio writes
`audio-granted` beside the binary, and until then the agent never touches Core Audio. No tap
operation is ever issued while a prompt may be pending, since one once wedged audio for every
app on the Mac for hours: a HAL call that stalls, or IO that delivers nothing, writes
`audio-blocked`, and nothing touches Core Audio again until a person answers the prompt and
runs `audio-permission --prompt-answered`. `--audio off` (`OPENLOOP_AUDIO=off` at install) leaves
the sound on the Mac; `--audio synthetic` sends a 440 Hz tone for every app, which is what the
tests use.

## Media

`openloopd` serves the wearer's own media to the headset over any route: folders listed one at
a time, pictures of photos, movies and songs, and movies and songs played
(`apps/openloopd/src/media/`). One thread answers the headset, two make pictures, and each
playback has its own.

- **Places.** `BrowseMedia` with an empty path lists the places: the home folder, those of its
  well-known folders that exist (Pictures, Videos, Movies, Music, Downloads), and the removable
  drives as they are mounted (`/Volumes` on macOS; `/run/media/<user>` and `/media/<user>` on
  Linux; `OPENLOOP_MEDIA_MOUNTS` names others). Every path is resolved, links included, and
  refused unless it lies under a place. Hidden entries and system folders are never listed or
  opened, and a listing holds only folders and media, in natural order, at most 20 000 entries.
- **Media is only ever read.** Every file is opened `O_RDONLY | O_CLOEXEC`, and on Linux
  `O_NOATIME`, so browsing and playing leave a drive's access times as they were; macOS has no
  `O_NOATIME`. The kernel grants `O_NOATIME` only to a file's owner: a drive's file of another owner
  is not opened at all, and the home folder's few such files are opened without it, so reading them
  can move their access times. `ffprobe` and `ffmpeg` get a file only as their standard input, with
  `-protocol_whitelist fd`, so a playlist or a reference inside a file cannot lead them to another
  path. What OpenLoop makes of the media goes to its own cache (`OPENLOOP_MEDIA_CACHE`, else
  `~/Library/Caches/OpenLoop/media` on macOS, `$XDG_CACHE_HOME/openloop/media` when that is
  absolute, or `~/.cache/openloop/media`), at most 512 MB, never beside the media.
- **Pictures.** `FetchPicture` is answered with a JPEG at most `size` pixels on a side: a photo
  itself; a movie's poster beside it (`<movie>-poster.jpg` and the like, or a folder's
  `poster.jpg`), else a frame 15% in and at most five minutes; a song's own album art, else its
  folder's (`cover.jpg`, `folder.jpg`, ...). Past 64 waiting requests the oldest, long scrolled
  away, are dropped.
- **Playback.** `PlayMedia` starts a playback session, which replaces any other. `ffprobe`
  picks its streams; `ffmpeg` copies video the headset decodes as it is (progressive 8-bit 4:2:0
  H.264 of the Baseline, Main or High profile up to 4K, or progressive 8- or 10-bit 4:2:0 HEVC
  Main or Main 10 up to 8K, when the headset says it decodes HEVC) and converts anything else to
  H.264 (on the GPU where it can), decodes the sound to 16-bit PCM at the sample rate and channel
  count the headset's profile gives (with no sound sent when it gives none), and writes
  Matroska to a pipe that the session's thread reads. Video goes as `MediaFrame`s, Annex-B access
  units cut into 256 KB pieces so that sound and clock pings are not held up behind a keyframe.
  Sound goes as an ordinary audio stream (ids from 0x8000) that holds the headset's sound while
  it plays, the apps' waiting. `MediaClock` says which media time is shown at which client time:
  at every start, seek, pause and resume and about once a second. Text subtitles go as
  `MediaCue`s, picture subtitles as `MediaImageCue`s (below). Each start and seek is a segment: a fresh
  `ffmpeg` run from that position, starting at a keyframe. Pausing only stops reading, which
  holds `ffmpeg` where it is. A song is followed by the rest of its folder's. `ControlMedia`
  pauses, resumes, seeks, skips and stops, and `MediaEnded` ends the session, with a note when it
  did not just end. A link going down stops whatever plays.
- **Tracks** (`tracks.rs`, `sidecar.rs`, `pgs.rs`, `vobsub.rs`). A movie's sounds and subtitles,
  and the subtitle files beside it (`<movie>*.srt`, `.ass`, `.ssa`, `.vtt`, `.sup`, `.idx` with
  its `.sub`, and those in a `Subs` or `Subtitles` folder next to it, ids from 1 000 000), go to
  the headset as `MediaTracks` after its first `MediaStarted`, with what plays. `PlayMedia`
  carries the wearer's `MediaPrefs`: their languages (the headset's system languages, ISO 639-2/B;
  B, T and two-letter codes are one language), when subtitles show by themselves (foreign speech,
  always, forced only, never), the sound's mix, and the file's last choice. Sound is the best in
  the earliest of those languages: the default, the original, the better codec, more channels.
  Sound the wearer reads takes only forced captions: a forced track in its language, or else the
  main picture track shown forced-only, since Blu-rays mark those captions inside it; other sound
  takes whole subtitles in the wearer's first language that has them, plain before SDH and
  commentary; sound in no known language takes the track the file marks. `ChooseTracks` changes
  any of it: a new sound or mix starts a new segment where the movie is (pausing as it was), and
  subtitles `ffmpeg` already sends or the Mac read from a file switch in place. A choice the
  movie cannot play (an unknown id, DVB or XSUB subtitles, which are listed but unsupported) keeps
  what plays and says why in the echo's note. Surround sound is mixed down to stereo as the disc
  authored it (`-downmix stereo` for TrueHD, AC-3, E-AC-3 and DTS, with `-drc_scale 0`, 1 for the
  Night mix), raised to the matrix's level (decoders scale their mix down so it cannot clip:
  +7.4 dB for (E-)AC-3, +5.3 for TrueHD, +0.9 for DTS, measured on five UHD films) so a change of
  track keeps the loudness; where a decoder gives other than two channels the segment is made
  again with a fixed matrix (centre -3 dB, surrounds -6 dB, LFE -10 dB). Either way a limiter at
  -1 dBFS takes the peaks. Night compresses; Clear dialogue keeps the centre whole. Picture subtitles
  (PGS, VobSub) are copied out by `ffmpeg` and decoded on the Mac, as `ffmpeg` cannot send a
  subtitle's picture down a pipe, into a palette of at most 256 straight-alpha colours and
  (count, index) runs per rectangle, at most 2 MB a cue; each shows until the next. A file beside
  the movie is read whole when the movie starts, through the places like every other read.
- **The headset's side** (`apps/quest/src/media.rs`, `screen.rs`, `hall.rs` and the menu's Files,
  Playing and Settings pages; `cinema.rs`, `movie.rs`, `visualizer.rs` and `theatre.rs` on
  Android). The menu's Files page lists a folder
  ten entries at a time, opening in the home folder, and asks for the thumbnails of the page on
  show and the next, at most 12 at a time; JPEGs are decoded on a thread of their own, never the
  network's or the render thread's, and what the menu asks for is written by another, so the
  render thread never waits on the link. Photos and movies go on a screen of their own, which the
  menu opens below; a photo stays up while the next one comes. The wearer picks its size, its curve
  and a theatre around it on the Playing page of a movie or on the Settings page, or sizes it with
  the thumbstick, and the headset keeps the choice in the app's storage (`screen`, by name, written
  off the render thread). The Playing page's "Audio & subtitles" pill opens a movie's Tracks page
  (sounds and subtitles side by side, five rows a page, Off, forced-only, the mix and when
  subtitles show), and its Quality pill the Quality page (see Quality below); both keep the
  Playing tab lit. The headset keeps each file's last choice of tracks, the policy and the mix in
  `media-choices`, and the Quality page's settings in `media-quality`. A picture subtitle is a layer of
  its own over its place on the picture (`caption_image.rs`), its canvas mapped onto the picture
  where the canvas letterboxes it and moved 3% inside the picture when authored in the bars. Five sizes run from Small, 1.6 m wide at 2 m, to Cinema, 10 m wide at
  7 m: a larger screen also stands further away, so it grows in the eye by less than it grows (44°
  to 71° across) and the eyes converge less on it. Its middle stays just below the eyes. Four curves
  run from Flat, a quad layer, to Wrap, a cylinder layer (XR_KHR_composition_layer_cylinder)
  centred on the eyes; in between the cylinder's radius is the distance over 0.35 or 0.7. The
  picture keeps its width as the arc, and the screen's middle stays where it was. Without cylinder
  layers the screen is always flat. A movie's pieces are put back together into access units, which MediaCodec
  decodes into an `AImageReader`; each picture is held until the media clock comes to it and only
  then released to the reader, so the reader's newest image is the one to show. Each picture is
  given a display frame: the one the last picture shown went to plus the frames between their
  times, unless that is more than three quarters of a frame from its own time, when it takes the
  frame nearest its time ([`pace_on`](../apps/quest/src/media.rs), from the display time and
  period the render thread publishes as it takes a picture). A picture whose time lies near a
  frame's edge so keeps the cadence rather than flipping between two frames: 23.976 fps is 3:3
  at 72 Hz with a 4 about every 13.9 s, 4-4-4-3 at 90 Hz and 5:5 at 120 Hz, with nothing
  skipped. Of several due at once only the newest is shown. Until the render thread has
  published a frame, a picture is released half a display frame before its measured lead. Pictures that come
  before their segment's first clock are the run-up from the keyframe, and are let go as they
  come so that the decoder never runs out of buffers. At most two decoded pictures are held for
  their time, and the decoder is given only as many units as it needs to give pictures out: six
  in it at first; one more each 40 ms it starves (nothing ready, the first in it due within
  20 ms, and the reader not at its most images acquired), up to what it has been seen to reorder
  and eight more, at most 32; and one fewer after each 2 s it has not, down to what it reorders
  and two, at least six. It is never given all the half second the Mac sends ahead: a decoder fed that far decodes ahead into every buffer it has and starves
  itself. `operating-rate` is the most, so a seek's run-up decodes fast, and `frame-rate` is the movie's; `low-latency` is never
  set, as a Qualcomm decoder then gives pictures in decoding order. A new segment flushes the
  decoder; the parameter sets go to it as codec config before the next keyframe, which goes with
  `BUFFER_FLAG_KEY_FRAME`. A keyframe is a unit a decoder can start at, as `openloopd` judges it
  from the NAL units, not the container's flag: an H.264 IDR, or an I picture with a recovery
  point SEI (an open GOP); an HEVC BLA, IDR or CRA. A segment that has gone 2 s with none of
  those takes the container's keyframes from then on, as some encoders give periodic I pictures
  with no SEI and no IDR after the first. Pictures before the keyframe decoding
  started at are its leading pictures, which may refer to what came before it, and are never
  shown; after an HEVC CRA its RASL units are dropped until the next IRAP. The picture is the
  visible part of the decoded buffer: the image's crop, else the decoder's output format's
  `crop`, else the stream's size, as `AHardwareBuffer_describe` gives the texture's extent; its
  taps are held half a texel inside it so the padding below a 1608-line picture coded as 1616
  never bleeds in. A movie's swapchain is drawn at the display pixels its screen covers (25 a
  degree in the middle of the display, and a quarter more; never more than the picture's own,
  at most 2560 on a side), each pixel a tent of bilinear taps at most a texel apart reaching to
  the next pixels' centres (one tap where the picture is at most 5% larger than its pixels, as
  1440p is on its 2558-pixel surface), and has no mipmaps and no compositor supersampling: the compositor
  samples it near one to one, and a chain at that size only blends in a blurred level. A
  sampling simulation of a halftone film frame and a zone plate under head motion put that
  ahead of the picture's own size with mipmaps (less shimmer, closer to an ideal filter).
  The menu's Sharpening switch asks the compositor to sharpen the screen's layer as it does the
  stream's. `AUTO_LAYER_FILTER` is never on the screen, since it comes and goes with the GPU's
  load. A
  photo's swapchain is the photo's size with a full chain of mipmaps. The headset logs what
  became of a movie's units (fed, dropped on the way in, RASL dropped) and pictures (decoded,
  shown, passed over, leading) every 5 s while it plays and when it ends, and the time since
  `MediaStarted` of its first unit received and fed, its first output format, decoded picture
  and picture bound, with the buffer's description and the crop it found; `openloopd` logs each
  playback's video and whether it goes as it is or converted, and for each segment how long
  after `ffmpeg` started its tracks, first picture and clock came, so a report of artefacts or
  a slow start starts from where it arose. A segment's clock starts once the first picture at
  or after its position is read (sound alone starts a song's, or a movie's whose pictures end
  3 s before its sound), and the Mac reads on until the newest picture leads the clock by
  0.7 s: a converting `ffmpeg` writes the sound up to 1.3 s before the pictures of its time, so
  reading by the newest block of any kind left every converted picture late. Sound and subtitles
  read with the pictures wait on the Mac, at most 3 s ahead. A converted segment starts exactly
  at its position, so its clock gives the headset 250 ms from its first picture, not a copy's
  400 ms and run-up; VideoToolbox encodes with `-realtime 1`. Subtitles are a second layer on the screen's own plane or cylinder, along
  the bottom of the picture.
  The theatre fades in and out over the same 1.2 s as the visualizers, while a photo or a movie
  shows and neither the stream, passthrough nor a song's visualizer does: a cinema hall laid out
  around the screen by `hall.rs`, which builds its meshes, drawn into swapchains of its own at the
  runtime's recommended eye size. The wall behind the screen is black velvet; the rows of seats
  step down towards the screen and up behind the wearer, whose own seat is left out. Larger
  screens get a larger hall with more rows. While the theatre shows, the screen's layer goes under
  the projection layer the hall is drawn into, as an underlay: the hall's layer blends by its
  premultiplied alpha (`XR_COMPOSITION_LAYER_BLEND_TEXTURE_SOURCE_ALPHA_BIT`) and is clear exactly
  where the nearest thing to the eye is the screen's own quad or cylinder, with the layer's
  radius, angle and size, so a seat before the screen hides it as it would in a cinema. The
  subtitles stay over everything, and the screen stays under the hall while the hall fades out.
  The compositor reprojects a projection layer late for a missed frame for the head's turn only,
  but puts the screen's layer where it belongs for every move, so the hole would slide against the
  picture: from a missed display frame until frames have come on time for 3 s the screen goes over
  the hall instead, with the front wall behind it.
  Otherwise (the stream, a visualizer, passthrough, or the hall fading out after the screen) the
  projection layer is opaque and first, as before. The rows step
  down steeply enough that, from the eyes the screen was placed for, every line to the bottom of
  the picture, across its whole width, clears every seat back by 0.12 m: a curved screen's ends
  come nearer the eyes and sit lower in view. As the wearer slouches, sits lower or leans, the
  screen rises (with its subtitles, its light and its spill on the wall) just enough for every line
  from either eye to the bottom of the picture to pass 5 cm over the seats, checked against the
  rows' back tops each frame. The eyes are taken as if the head were level, turned about a neck
  pivot 8 cm below and 9 cm behind them, so a nod or a glance down does not count as sinking. It
  moves only once the ask has held for 0.6 s, eases there over 0.8 s, goes 4 cm higher than asked,
  comes down only once the ask has stayed under its lift by 14 cm, or half the lift when that is
  less, for 3 s, and stays under the ceiling and within 10° above the eyes it was placed for; while
  the menu is open it does not start a move, and it goes straight to its lift when placed, sized,
  curved or given the theatre. While the hall fades out it holds still; with no seats drawn (the
  stream, passthrough, a visualizer) it eases back to where it was placed. The hall is
  rasterized: its walls, ceiling, stepped floor and risers, the folded drapes by the screen, and
  each seat's back, cushion, base and arms as rounded boxes (each face a grid that runs around
  its rounded edges in steps of 22.5°; the wearer's row first, then outwards, so the nearest
  hide the rest before they are shaded), at most 150 000 triangles, built and uploaded only when
  the screen is placed, sized or curved; a screen that rises keeps its hall, and its own triangles
  rise with it. The screen's quad, or its cylinder cut into chords 0.02 rad apart, is drawn in the
  same pass, clear and with depth, so what stands before it hides it. Each eye is drawn with a
  depth buffer, 4 samples a pixel resolved on the tile (`GL_EXT_multisampled_render_to_texture`,
  else 1), the depth never leaving the tile, and with the runtime's medium fixed foveation
  (`XR_FB_foveation` on swapchains made for scaled bins, where the driver has
  `GL_QCOM_texture_foveated`); the eyes' own swapchains carry the stream and are never foveated.
  It is lit by the picture: every frame a draw into a 3 × 1 sRGB texture averages 24 taps of each
  third of the movie's or photo's texture and blends them in with a 0.25 s time constant, and the
  shader lights the hall from those thirds as three rectangular lights, with a little bounce, dim
  sconces along the side walls and step lights at the aisles. Until a picture comes the house
  lights are up, a warm light from above that shows the seats and brightens the sconces; they go
  down to an eighth over about 0.6 s as the picture's light comes in, so the room still reads in
  a dark scene, and come up again when there is no
  picture. A paused movie's picture stays, and so does its light. Nothing is read back to the
  CPU. Where the driver has `GL_EXT_disjoint_timer_query`, the GPU's time for the theatre, the
  glow and the movie's picture is logged every 5 s as an average display frame's. While a song plays, the Playing page shows its album art, and unless the stream
  or passthrough is up the eyes show a visualizer (Aurora, Bars or Nebula): a fragment shader
  draws the world around the wearer in each eye from its located view, in the album art's colours,
  moving with a 32-band spectrum of what the headset plays, tapped in the audio callback without
  locks or allocation. It is drawn into 60% of each eye's swapchain, which the compositor scales
  up. The fake headset drives the service in `apps/openloopd/tests/media.rs` and, over Wi-Fi,
  `apps/openloopd/tests/wifi.rs`; the client's state, pacing, layout and pages are tested on the
  host, and none of it has yet run on a headset.
- **Quality.** The Playing page of a movie has a Quality pill (`Quality · Auto (Original)`)
  that opens the Quality page (`apps/quest/src/menu/quality.rs`): Resolution (Auto, Original,
  2160p, 1440p, 1080p, 720p), a bitrate cap (none, 80, 40, 20 or 10 Mb/s), HDR brightness (Dim,
  Normal, Bright: the display's white at 300, 203 or 140 cd/m²) and Match frame rate, with what
  the movie is sent as, and why, and how its pictures fared in the last second. The headset keeps
  them in the app's storage (`media-quality`, `key=value`s written off the render thread), sends
  resolution and cap with every `PlayMedia` and as `SetMediaQuality` when changed during a movie.
  The Mac (`apps/openloopd/src/media/quality.rs`) sends the original, or a rung of it re-encoded
  by VideoToolbox (HEVC Main 10 for HDR the headset tone-maps, else H.264 or HEVC, tone-mapped on
  the Mac), and tells the headset with `MediaVideo` from the segment that changes it; the headset
  then makes a new decoder for that segment and keeps the last picture until the new one's
  first. The render thread never waits for a decoder: MediaCodec is configured and started on the
  decoder's own thread, units waiting for it, and a failure is taken up on the next frame; a
  surface replaced at a new footprint is destroyed once a fence after its last draw has
  signalled, not after a glFinish. Under Auto the Mac moves by the headset's `MediaHealth`, sent about once a second (what
  was received, fed, decoded, shown, passed, late; starvation; how far ahead it has; decode
  times; frames missed): down a rung after two bad windows of four reports, two rungs on a
  severe one (a fifth of pictures out of the decoder late, or passed or shown late, or under
  100 ms buffered); up after 30 s good with the link at most 0.6 of its measured rate and under
  1% passed; an upgrade gone bad within 20 s is undone and not tried again for 5 min, doubling to
  40 min. An upgrade is judged by its settled windows, or before that only by a severe one of the
  headset's: a converted segment starts with a short lead and its run-up fills the buffer.
  Pictures passed or shown late count only in reports with the headset's menu closed (its
  `InputFocus`, at the report or the one before): the menu makes the render loop miss frames at
  any rung, while frames missed with it closed are a render loop too slow for the rung. Run-up
  pictures, before the clock's position, are never counted late out of the decoder nor passed.
  Pictures out of the decoder late with under 250 ms buffered are the Mac's or the link's,
  not the headset's. A downgrade for the headset's sake whose rung is, in two settled windows in
  a row within 25 s, at least as far behind (pictures late or passed and stretches starved, per
  picture decoded) as the window that moved it is undone, and that rung and those below wait as
  an upgrade's would; a good window ends its trial. It settles
  10 s after a start, seek, change of tracks or move, the windows before that not counting, and
  moves at most once each 15 s; a move is logged with the window's sums. A rung the headset's decoders (`DeviceProfile` lists them,
  from MediaCodecList) cannot take is never sent. A fixed rung at least as wide as the film is the
  film's own. A headset that lists no decoders sends no `MediaHealth`, so its Auto is Original.
- **HDR.** HEVC Main 10 in PQ (HDR10, HDR10+) or HLG goes as it is when the headset says it
  tone-maps it (`DeviceProfile::hdr`), with a Dolby Vision RPU stripped; otherwise openloopd
  tone-maps it. A rung converted keeping HDR is tagged with the film's transfer, and its HDR10+
  goes along: the GPU's encoders drop the SEI, so `ffmpeg` also copies the film's prefix SEI out
  as a second video track and openloopd puts each T.35 one back before the slices of the converted
  picture of the same time. On Linux VA-API converts in place of VideoToolbox, the frames kept on
  the GPU from its decoder or uploaded to it when it cannot decode them. With no GPU that encodes,
  a film the headset decodes goes as it is at any rung, and one it cannot is converted on the CPU
  with libx264, no wider than 1920. At start openloopd takes
  the render node the `gpu` setting names, else tries the nodes in order until one encodes HEVC
  Main 10, and takes that one, else the first that encodes H.264; a node not needed is never
  opened, which would wake its GPU. HDR is kept only when that GPU encodes HEVC Main 10
  (the log's `converts with` line says), and
  `tonemap_vaapi` maps only PQ with a mastering display's light: HLG, or PQ without it, goes as
  it is to a headset that does not tone-map, and to one that does when keeping its HDR fails. The headset ([`hdr.rs`](../apps/quest/src/hdr.rs)) draws each new picture
  through a shader that takes every tap of its tent from the external texture's R'G'B' to light
  in cd/m² (PQ's EOTF, or HLG's inverse OETF and its OOTF at γ 1.2 for a 1000 cd/m² display),
  weighs the taps, and maps the weighed light once: the BT.2390 EETF on the brightest channel, as a 1024-entry table made on the CPU and kept in an `R16F`
  texture, from the movie's peak to the display's white; BT.2020 to BT.709, out-of-gamut colours
  taken towards their own luminance; then dithered into the sRGB swapchain with triangular noise
  from an integer hash of the pixel. The peak is the
  smaller of MaxCLL and the mastering display's most (4000 cd/m² for a film mastered to 4000 with
  a MaxCLL of 9877), else either, else 1000; under HDR10+ it is each scene's brightest maxscl
  ([`hdr10plus.rs`](../apps/quest/src/hdr10plus.rs)), never under the display's white, taken at
  once when it more than doubles or halves and eased to over 8 pictures otherwise; it is the
  peak of the picture the render thread acquired, found by the image's time among the last 8
  released, and goes on across a change of rung rather than starting again from the static peak. The headset
  offers HDR only once that shader has built and `debug.openloop.hdr=1` says the way it reads a
  10-bit picture (the driver's Y'CbCr conversion for the external texture) has been seen to be
  right on a headset; until then the Mac tone-maps.
- **Refresh.** With Match frame rate on, the display's refresh follows the movie
  (XR_FB_display_refresh_rate, [`refresh.rs`](../apps/quest/src/refresh.rs)): 72 Hz for
  23.976 and 24 fps, 120 Hz (else 90) for 29.97, 30, 59.94 and 60, 120 Hz for 25 and 50; back to
  90 Hz when the movie ends.
- **Debug switches** on the headset, system properties read about once a second and logged as
  they change (`adb shell setprop debug.openloop.<name> <value>`; unset is the default):
  `freeze=1` stops the movie's picture where it is while its decoder runs on, which tells a
  fault in the pictures from one in showing them; `theatre=0` turns the theatre off whatever
  the wearer chose; `mips=1` gives the next movie's swapchain a mip chain; `screen_filter=ss`
  or `auto` asks the compositor to supersample the screen, always or as its load allows
  (default `none`). Read only when the client starts: `hdr=1` offers HDR to the Mac. Read when
  a movie's decoder is made: `movie_ready`, `movie_images` and `movie_ahead_max` override the
  decoded pictures held for their time (2), the reader's images (4) and the most units in the
  decoder (32).

## Transports

One session protocol with prioritized channels runs over either link:

| Channel  | Direction    | Delivery                                  |
| -------- | ------------ | ----------------------------------------- |
| video    | Mac → Quest  | high priority, frames droppable           |
| audio    | Mac → Quest  | high priority, played by presentation time |
| poses    | Quest → Mac  | highest priority, latest wins             |
| control  | both         | reliable                                  |
| bulk     | Mac → Quest  | reliable, lowest priority                 |
| haptics  | Mac → Quest  | high priority                             |

- **USB:** USB networking (CDC-NCM, which Horizon OS gives an app that calls
  `ConnectivityManager.requestNetwork` with `TRANSPORT_USB`), with an `adb reverse` tunnel as
  the fallback. Lossless, so no FEC; higher bitrate.
- **Wi-Fi:** today one reliable QUIC stream between iroh nodes on the local network, found
  over mDNS and open only to paired headsets ([Wi-Fi](#wi-fi)). R5 adds video and audio as
  unreliable datagrams on the same connection, with FEC and adaptive bitrate.

Today USB is one TCP stream to port 47800 (`openloop_protocol::USB_PORT`), over USB networking
or through `adb reverse` to `127.0.0.1:47800`. Messages go whole, so priority works only
between them: a video frame waits for every audio packet, haptic and control message already
waiting for the link, but nothing interrupts a frame being written. At the measured ~250 MB/s
of the tunnel, a 500 KB keyframe holds the link for about 2 ms. `openloopd` keeps the tunnel up while a headset is attached: the adb server pushes
the device list (`host:track-devices`), so nothing polls while none is, and for each device
`openloopd` runs the SDK's `adb reverse tcp:47800 tcp:<its port>`, re-checked every few seconds
because Android drops it whenever USB or adb resets. With no adb server running it starts one.
`OPENLOOP_USB_PORT` moves the Mac's listeners off 47800 (`0`: any free port), which is how tests
stay away from a real headset; adb and USB networking are then left alone.

**USB networking.** Meta documents it for Horizon OS apps
(developers.meta.com/horizon/documentation/android-apps/usb-networking): the app requests a
network with `TRANSPORT_USB`, removing `NET_CAPABILITY_INTERNET` and `NET_CAPABILITY_TRUSTED`;
the headset asks its user once, in a dialog shown only while the app is in the foreground; the
headset then presents a CDC-NCM function, which macOS's own driver makes an `en` interface of,
and the link between them is IPv6 link-local. No developer mode is needed for it, though
installing the APK still is.
- **The Mac only listens.** `openloopd` finds the interface whose USB device in the I/O Registry
  has Meta's `idVendor` (0x2833), and binds its own link-local address on it,
  `[fe80::…%enN]:47800`, never `[::]`; binding to that scoped address is the access control. The
  interface comes and goes with the cable and the headset's consent, so the listener looks again
  every second and rebinds, and its accept thread never ends.
- **The headset finds the Mac** by sending an ICMPv6 echo request to the link's all-nodes group,
  `ff02::1%<interface>`, from an unprivileged ping socket. The link is point-to-point, so the one
  answer that is not the headset's own comes from the Mac's kernel, from its link-local address.
  `openloopd` sends nothing onto the link and only accepts TCP, which Apple's TN3179 exempts from
  Local Network Privacy; that matters because `openloopd` is a launchd agent, which the daemon
  exemption does not cover. So there is no Bonjour, no responder and no Info.plist key.
- **The headset picks the route.** It dials USB networking once the Mac has been found there and
  falls back to `127.0.0.1:47800` through `adb reverse`; `openloopd` accepts on both and the link
  opened last serves, as a relaunched headset's already does. The dialog usually resolves after
  the adb link is up, so while it runs over adb the headset dials the Mac over USB networking at
  each probe (every 5 s), and only once that connects hands the new stream to its link and shuts
  the adb one; the Mac replaces the adb link as soon as it accepts. When nothing on the Mac
  listens there (`--no-ncm`, the in-process runtime, a listener not yet bound) the dial is
  refused and the adb link is left alone. Links over USB networking that end within 10 s three
  times in a row (a path that connects but does not carry the stream) leave that network to adb
  until it changes. `debug.openloop.link` (`auto`, `adb`, `ncm` or `wifi`) forces one
  route; `ncm` and `wifi` have no fallback.
- **The request** is made once each time the session becomes ready, so focus moving to the
  dialog and back never asks again, and is held while the app runs, so an unplugged network comes
  back to it. If it has brought neither a network nor a link in 30 s it is given back, in case
  holding it is what keeps the headset off the Mac, and asked again only when the app is next
  opened. A refused or dismissed dialog ends the request without telling the app, so one that
  has brought no network while adb serves is made again on a later entry into the foreground,
  once it is 30 s old (so a dialog that itself restarts the session is not asked twice). JNI
  calls a plain `ConnectivityManager.NetworkCallback` and polls `getAllNetworks`, so no Java is
  needed; sockets are bound to the network with `android_setsocknetwork`, or used unbound,
  their scoped address still picking the interface, if that fails. All of it runs on its own
  thread; the render thread only stores the session's focus in atomics.
- **A pulled cable closes nothing,** so both ends drop a link that has been silent for 3 s. Each
  write on the headset's socket blocks for at most 50 ms, so a send from the render thread waits
  at most about 100 ms: any pong the net thread is writing under the writer's lock, then its
  own. A send cut short shuts the socket, since what follows a partial message would not frame.
  That lock on the render thread's send predates USB networking and is still at odds with
  § Real-Time Paths in `AI.md`; the stats thread's once-a-second `ClientStats` takes it too.
- USB networking is `openloopd`'s alone: the in-process runtime listens only on loopback. It is
  off unless the port is 47800 or `--ncm-interface` names an interface (any one, `lo0` included,
  without the Quest check), and `--no-ncm` or `OPENLOOP_NCM=off` turns it off. The headset
  protocol has no authentication, so `--ncm-interface` on a shared network such as Wi-Fi lets
  anything on it take the headset's place; `openloopd` logs a warning for any interface but
  loopback. An adb link that lasts 30 s without USB networking logs, once, what the Mac needs:
  the headset's approval, the accessory allowed on the Mac while it is unlocked, and a replug if
  the cable went in while it was locked.

### USB networking: first check on hardware

None of this has run on a headset. With the Mac unlocked, run `./scripts/openloopd.sh log` on
the Mac and `adb logcat -s OpenLoop` for the headset, open the app and allow USB networking.

| Unknown | Check | Success looks like |
| --- | --- | --- |
| macOS's CDC-NCM driver binds the function the request brings up | `ifconfig` shows a new `enN`, `status: active`, with an `fe80::` address; `ioreg -r -c IOEthernetInterface -l` shows it under the NCM driver with `idVendor` 10291 (0x2833); `system_profiler SPUSBDataType` shows the headset's new product ID | Mac: `Quest USB network on enN (fe80::…%enN)`, then `headset USB-network listener on [fe80::…%enN]:47800` |
| The I/O Registry search reaches the USB device from the interface | as above; if the interface is up but openloopd stays silent, run it with `--ncm-interface enN` | the same lines without `--ncm-interface` |
| adb stays enumerated while the request is held | `adb devices` still lists the headset; openloopd still logs its reverse checks | headset: no `no USB network and no link for 30 s` line |
| The dialog over an immersive session, whether it is remembered, whether it restarts the session | logcat's session-state lines around the dialog; reopen the app | headset: `asked for USB networking` once per entry, never in a loop |
| `getAllNetworks` lists the untrusted network to the app that asked | compare with `adb shell dumpsys connectivity` | headset: `USB network up on <iface>, <n> kbps` |
| Ping sockets reach the Mac through `ff02::1` | `adb shell ping6 -c1 ff02::1%<iface>`; `socketfilterfw --getstealthmode` on the Mac is off | headset: `found the Mac at fe80::…%<iface> in <n> ms` |
| `android_setsocknetwork` works on this network | none needed: both sockets fall back to unbound | headset: no `cannot bind sockets to the USB network` line |
| The Mac's firewall and Local Network Privacy | with the firewall on, watch for an "accept incoming connections" prompt for openloopd; System Settings › Privacy & Security › Local Network should not list it | no Local Network prompt |
| The move off adb | after allowing | headset: `moving the link from adb to USB networking`, `connected to the Mac over USB networking`; Mac: `headset connected over USB networking`; the menu ends in `· USB networking` |
| Throughput and latency against adb, on USB 2 and USB 3 | session reports with `debug.openloop.link` set to `adb`, then `ncm` | frame loss no worse than over adb |
| A pulled cable and a replug | pull it mid-stream, then plug it back in while the app runs | both logs drop the link within about 3 s, the picture does not freeze, and USB networking returns without a new dialog |
| A locked Mac or an accessory not allowed | plug in while the Mac is locked | Mac: the 30 s hint; a replug while unlocked recovers |

If a check fails, the fallbacks considered are, in order: a one-class Java `NetworkCallback`
loaded from a `classes.dex` (`hasCode="true"`, which the Quest-client rule of no Java sources
would then give way to), if polling `getAllNetworks` misses the network; finding the Mac with
a one-shot mDNS query to `ff02::fb`, which the Mac's own mDNSResponder answers, if ping sockets
are blocked; and last an `openloopd` responder or Bonjour advertisement, which as a launchd
agent needs `NSLocalNetworkUsageDescription` and the user's Local Network consent.

## Wi-Fi

Over Wi-Fi the headset and `openloopd` are two [iroh](https://iroh.computer) nodes: QUIC on the
local network, each end known by an ed25519 key, with no relay, no discovery server and nothing
beyond the LAN (iroh's `presets::Minimal`). A link is one bidirectional QUIC stream carrying the
same framed protocol as USB, so everything that runs over USB runs over Wi-Fi; `openloopd`
serves it through the same `StreamLink` behind a `Transport` whose route is Wi-Fi.
`packages/rust/wifi` (`openloop-wifi`) gives the link threads blocking `Read` and `Write` halves
and runs the endpoint on a two-thread tokio runtime of its own.

- **Only paired headsets link up.** `openloopd` keeps the keys it has paired in `wifi.json`,
  beside its own secret key `wifi-key` (mode 0600), in its state folder (`OPENLOOP_WIFI_STATE`
  moves them). The handshake proves both keys and encrypts the stream; a key not on the list is
  closed with application code 403 straight after it, before it can send a message, and the
  headset reads `PermissionDenied`. So pairing is the access control, as the scoped bind is for
  USB networking.
- **Pairing.** On every link, after its `ClientHello`, the headset sends `PairWifi` with its key.
  One that arrives over adb or USB networking is paired, the cable being the proof; on any route
  `openloopd` answers with `WifiHost`, its key, host name and addresses, which the headset keeps in
  its own storage (`wifi-macs`). Without a cable, `openloopd wifi pair` pairs the one headset
  refused in the last ten minutes, or the one whose key starts with what it is given, as
  `openloopd wifi` lists them; with no such headset it opens a two-minute window in which the next
  to connect is paired. `openloopd wifi forget KEY` unpairs one and cuts its link with the same
  403.
- **Discovery.** `openloopd` listens on UDP 47801 (`openloop_wifi::PORT`, or any free port if
  that is taken, which it logs). It advertises over mDNS as `<key>._openloop._udp.local` with its
  host name. Only the instance on USB port 47800 advertises or listens beyond loopback, so a test
  instance can be reached from this computer alone. The headset holds a Wi-Fi multicast lock,
  without which Android drops mDNS. It dials the Macs it knows that are advertising, then the
  others it knows at their kept addresses, then the advertising ones it does not know: their
  refusal lists it there for `openloopd wifi pair`. A dial gives up after 2 s, and a Mac that
  failed is not dialled again for 5 s.
- **The route.** The headset prefers USB. It dials Wi-Fi only when neither USB networking nor adb
  connects, and moves a Wi-Fi link onto USB networking as it does an adb one. `debug.openloop.link`
  `wifi` forces Wi-Fi. Refused, the headset says it is not paired and how to pair it.
- **Settings.** Wi-Fi is on by default for the instance on port 47800 and off for any other unless
  `--wifi-port` is given. `wifi` and `wifi_port` are kept in the settings, and `--no-wifi`,
  `OPENLOOP_WIFI=off` and `--wifi-port` override them.
- **Firewalls.** The port must be let in. With ufw on Linux that is `sudo ufw allow 47801/udp`;
  `openloopd` logs it, and `openloopd wifi` shows it, when ufw's rules keep the port out. On macOS
  the listener and mDNS fall under Local Network Privacy, which a launchd agent is not exempt from
  (TN3179); that has yet to be checked on a Mac.
- **Not yet.** Like USB it is one reliable stream, so a lost packet holds up what follows it until
  it is resent. That suits the media service and the library, not an app's stream at USB's
  latency, which is R5's datagrams. Neither end has yet run on a headset: the Mac's side is
  tested against the fake headset bridged onto QUIC (`apps/openloopd/tests/wifi.rs`).

## Headsets

Quest 3 is the only target today, but **the Mac side never assumes a headset.** Everything
headset-specific lives in its client and in the device profile the client sends on connect:
displays (per-eye resolution, FOV, refresh rates), decodable codecs and limits, interaction
profiles, and features (hand tracking, passthrough, boundary). `openloopd` configures itself from
that profile, so another Android OpenXR headset is a profile plus quirks, and Vision Pro is a new
client with no Mac-side change.

Nor does the headset assume a Mac. When it accepts a link's hello, and before it answers it, the
computer sends `Host` (kind 40) with the system it runs (only the clock pings, sent from the
link's start, can come before it): `HostSystem` macOS, Linux or
Windows, a byte that later systems extend. The menu names the computer by it: "the Mac", "the
Linux PC" or "the Windows PC". Before a link has said, while unlinked, from an openloopd that
does not send it, or for a code it has no name for, the menu says "the computer".

## Quest client

Pure Rust plus an `AndroidManifest.xml`: `NativeActivity` via `android-activity`, OpenXR
through the Khronos Android loader, and `AMediaCodec` decoding into an `AImageReader` whose
images GLES 3 samples through EGLImages, without copies. An image goes back to its reader with
a release fence on the GPU work already submitted (`AImage_deleteAsync`), so the decoder never
writes a picture into a buffer that draws still sample. Each eye is drawn into a swapchain the
size of the stream's eye, texel for texel (see [Video quality](#video-quality)). While no new frame arrives,
as when the app on the Mac stalls loading, the client keeps submitting the last one with the pose
it was rendered for, so the headset's compositor keeps it world-locked and head tracking stays
smooth; after 1 s it fades over 0.5 s to the waiting colour, and the next frame shows at once
(`apps/quest/src/hold.rs`). OpenLoop's menu is
a cylinder layer (a quad where the runtime lacks cylinders). The controller that last pulled its
trigger points at it: a beam runs from that controller's aim pose to where the ray meets the
panel (1.5 m into the room on a miss, stopped at the panel's surface so it never runs behind the
panel), and a ring with a dot marks the spot, tightening while the trigger is held. The beam is a
quad layer submitted after the menu's, so the compositor draws it over the panel at its true
depth in both eyes and reprojects it with the latest head pose; the quad turns about its length
to face the viewer, and its picture (soft edges, a bright core, fading in at the hand and out
towards the far end) is painted once at start. The ring is drawn by the shader that already
copies the menu's canvas into its swapchain each frame, so moving it never re-rasterises the
canvas. The canvas is rasterised on the render thread, only when what it shows changes (a hover,
the page, the media's state, the playing second; a movie's health only on the Quality page), so
each redraw must fit in a display frame: a rounded rectangle measures its coverage only near its
edge and fills the rest, and each glyph is rasterised once per size and kept. Both show only while the menu is open and the pointing controller is tracked. The APK is packaged with the SDK
command-line tools, without Gradle. The few Android features that are Java-only (USB networking,
multicast lock, system keyboard) are reached through JNI from Rust; there are no Java or Kotlin
sources.

## Video quality

The Quest 3's panel has about 25.5 pixels per degree at the lens centre, and an eye rendered at
the headset's recommended 1680x1760 has about 13: the headset's compositor magnifies every app
pixel about twice, so aliasing and any resampling on the way show as blocky pixels. Each stage is
set so the picture is resampled once on the Mac, decoded texel for texel, and magnified once, by
the headset. The numbers below are measured on an M3 Max (30-core GPU) at 90 Hz on Kenbu's
frames: quality as PSNR and SSIM of the luma the panel lights near the lens centre against a 4x
supersampled render, through OpenLoop's own compositor and VideoToolbox and a model of the client
and of the headset's bilinear resample.

**Render size.** `xrEnumerateViewConfigurationViews` recommends the headset's size times the
render scale, 1.4 by default (`openloop_stream::video`), rounded to 16: 2352x2464 for a Quest 3.
`OPENLOOP_RENDER_SCALE` (0.5 to 2.0) sets it for an app's process; an engine's own multiplier,
such as Godot's `render_target_size_multiplier`, applies on top. Supersampling antialiases
whatever the app draws: Kenbu's gameplay goes from 27.3 to 29.7 dB at the same encoded size,
for 1.3-1.7 ms more GPU time per frame (2.3-3.0 to 3.7-4.6 ms, compositor included). An app
that renders below the encoded size is encoded as it is, not scaled up.

**Encoded size.** Each eye is encoded at the app's size, or at the largest size of the same
aspect, in multiples of 16, that keeps VideoToolbox's p95 encode time inside one frame period:
`ENCODE_PIXEL_RATE`, 600 Mpx/s for both eyes, divided by the refresh rate. At 90 Hz that is
1776x1856 per eye, a 3552x1856 stream. Text is limited by this size, gameplay barely:

| Eye encoded | Encode p50 / p95 (ms) | Menu text | Gameplay |
| ----------- | --------------------- | --------- | -------- |
| 1680x1760   | 8.2-8.3 / 9.0-9.4     | 32.4 dB   | 29.7 dB  |
| 1776x1856   | 8.8-8.9 / 9.7-9.9     | 32.9 dB   | 29.7 dB  |
| 1840x1936   | 9.5-9.8 / 10.5-11.0   | 33.4 dB   | 29.8 dB  |
| 2016x2112   | 11.3 / 12.5           | 34.4 dB   | 29.8 dB  |

Encode times are 20 s runs from 2352x2464 eyes at 150 Mbps, the upper figures with the Mac
busy; quality is after encoding, from 2352x2464 eyes. The Quest 3's HEVC decoder is rated for
7.78 M blocks of 16x16 a second; 3552x1856 at 90 Hz needs 2.3 M.

**Downscale.** The compositor filters an eye larger than the encoded one with a separable
Lanczos-3 kernel stretched over each output pixel's footprint, in gamma-encoded R'G'B', in two
compute passes, the second writing the 4:2:0 planes. From 2352x2464 eyes to 1680x1760, before
encoding, menu text measures 32.4 dB with it, against 31.6 with Catmull-Rom, 31.1 with one
bilinear tap and 30.6 with a box filter; gameplay is within 0.1 dB of each. Filtering in linear
light measured 0.3-0.8 dB worse. For 2352x2464 eyes the passes take about 0.9 ms of GPU time at
full clock and up to 2.8 ms when the GPU idles between frames, against 0.15-0.7 ms for eyes read
texel for texel.

**Encoder.** HEVC Main at 150 Mbps over USB (the decoder is rated to 160), no frame
reordering, speed over quality, keyframes on demand, and:
- `RealTime` off. With it on, VideoToolbox slows itself to the frame rate after about 3 s: Kenbu
  through the runtime encoded in 15.0-15.5 ms p50 / 16.5-16.8 ms p95 before, and 8.8-8.9 /
  9.0-9.4 ms after (at 3552x1856 from 1.4x eyes, against 3360x1760 before).
- A blank frame warms every new session up and is dropped. A session's first frame took 70 ms
  and queued the next ten behind it, past the compositor's six slots, so streams lost frames as
  they started.
- Spatial adaptive QP off: it moves bits from detail to flat areas; off, text and edges keep
  them (+1.2 dB at 150 Mbps).
- Low-latency rate control stays off: it caps HEVC near 100 Mbps at these sizes and takes
  about 22 ms a frame when paced.

**Headset.** The client sizes its eye swapchains from each `ServerHello`, honours MediaCodec's
crop rectangle, and computes texture coordinates in `highp`: Adreno runs `mediump` as fp16, which
cannot address a 3000-texel-wide video, so the right eye repeated 703 of its 1680 columns and
menu text measured 24.7 dB in it (28.0 in the left). The video layer asks the compositor for
quality sharpening (Meta Quest Super Resolution) and the menu for quality supersampling,
through `XR_FB_composition_layer_settings`, with `XR_META_automatic_layer_filter`'s automatic
bit where offered so the compositor filters only where it helps; Meta documents only sharpening
for projection layers. The menu's Sharpening switch turns it off for comparison; its effect
cannot be measured off the headset. A runtime that refuses a frame for its layer settings gets
the stream without them from then on. The client logs whether the runtime offers both
extensions and how many bits `mediump` has.

**End to end**, frame 60 of each 90-frame sequence, after encoding:

| | Gameplay | Menu text |
| --- | --- | --- |
| Before: 1680x1760, 80 Mbps, `mediump` client; left / right eye | 27.0 / 25.9 dB, SSIM 0.875 / 0.847 | 28.0 / 24.7 dB, SSIM 0.950 / 0.910 |
| Now: 2352x2464 → 1776x1856, 150 Mbps; either eye | 29.7 dB, SSIM 0.919 | 32.9 dB, SSIM 0.981 |
| Now with `OPENLOOP_RENDER_SCALE=1.0` | 27.3 dB, SSIM 0.889 | 32.1 dB, SSIM 0.979 |

The runtime logs each stream's frames dropped before and lost after encoding, and its encode
and composition times, when the stream ends; `openloopd`'s session report counts the frames that
never reached it and the time from each frame's start to its encoded access unit.

## Graphics API

Apps bind with `XR_KHR_metal_enable` (ratified in OpenXR 1.1.40). Vulkan apps via
MoltenVK are out of scope until the Metal path is complete.

## Testing

- `cargo test` never touches a headset: the runtime's unit tests run without a listener, and
  link tests bind ephemeral ports on loopback. The USB-networking tests bind `::1` and
  `fe80::1%lo0` from a scripted interface finder, including one `openloopd`-shaped headset
  reached both ways at once (`packages/rust/stream/tests/routes.rs`); the headset's route rules
  (`apps/quest/src/route.rs`) are tested on the Mac.
- The app library is tested with short shell scripts as its apps: start, one run at a time, an
  exit's status recorded, SIGTERM and the SIGKILL after it, icons from generated PNGs and from
  the JPEG and ICNS `sips` makes of them. `apps/openloopd/tests/control.rs` registers, lists,
  launches, stops and removes apps on a test instance (its own socket, settings, `apps.json`,
  app-log folder and runtime manifest, on a free loopback port) through the control API and
  `openloopd apps`, while `openloop-fake-headset` checks that `Library` and `AppIcon` arrive
  after its hello and that its `LaunchApp` and `StopApp` work and fail with an `AppNotice`.
- Telemetry is tested in parts (the live window's polling and thinning, chunks written, cut short,
  read across catalogs and evicted by size, the export formats, the tar archive read back by
  `tar`, the yaw, pitch and roll, the rates, `ClientStats` on the wire and the headset's report
  building) and whole: `apps/openloopd/tests/telemetry.rs` runs a test instance with its own
  cache while `openloop-fake-headset` streams tracking and sends `ClientStats` once a second, and
  polls, exports, dumps, caps and clears through the control API.
- `scripts/e2e.sh` runs Khronos's `hello_xr` on this checkout's runtime while
  `openloop-fake-headset` stands in for the Quest on a port the kernel picks, in two modes:
  - **in-process** (`OPENLOOP_INPROCESS=1`, `OPENLOOP_USB_PORT=0`): 10 s of `hello_xr`, the fake
    headset on the port the runtime logs;
  - **openloopd**: this checkout's `openloopd`, signed as `openloopd`, under a throwaway launchd label
    that is also its Mach service, with no adb and a synthetic tone for each app's sound. One
    `hello_xr` streams and is killed mid-stream; a second starts a second later on the same
    headset link and streams for 10 s more, stopped for 1.5 s (SIGSTOP, SIGCONT) 4 s in, as an
    app that blocks its main thread loading assets.

  Either fails unless a stream of the size `openloop_stream::video` sets for the headset starts,
  the video arrives at the headset's refresh rate, every stream starts with a keyframe, frame
  indices have no gaps, the fake headset finds no protocol errors and `hello_xr` quits cleanly.
  OpenLoopd mode also fails unless the stream resumes within 0.25 s of the stall's end with no
  frame dropped and no keyframe the headset did not ask for, `openloopd` keeps its process and the
  headset its one link across the crash, drops the dead app's session, ends its stream with `StreamEnded` and writes a report
  per session; and unless the sound arrives as the tone it was, in packets with no gap in
  sequence or frames, spaced by their frames, each due about the pipeline latency after it was
  captured, and the dead app's sound stops with `AudioStop`.
  Neither touches adb, port 47800, the installed `openloopd`, Core Audio, a running app, nor any
  network interface but loopback.

## Today

R2 is at stage S2: `openloopd` owns the headset and plays the app's sound in it.
- `openloopd` (`apps/openloopd`) runs the link (USB networking and the adb tunnel), clock
  sync, the profile, focus, recenter, haptics and audio. It publishes tracking (already on the
  Mac's clock), the clock mapping and the session's levels into each session's region, and
  beats its heartbeat every 100 ms.
- The runtime still composites and encodes with VideoToolbox in the app's process (S3 moves
  that), and pushes each access unit into its session's ring. `openloopd` sends the session begun
  last: it puts each display time on the headset's clock, opens every stream with a
  `ServerHello` and a keyframe (asking the app for one through the session's keyframe-request
  counter when it must), and sends `StreamEnded` when that session ends or its app's connection
  dies. A frame that reaches `openloopd` more than half a second after both its display time and
  its encoding, the backlog of a stall on the way to the headset, is dropped and the stream
  resumes at a keyframe. A frame the app itself ended late, as an app does when it stalls loading
  assets, is the newest picture and goes on at once, with the pose it was rendered for, and the
  stream needs no keyframe. A runtime whose region's
  heartbeat is a second old holds the last pose and stops streaming.
- `openloopd` captures the sound of the session begun last (see [Audio](#audio)). Its live Core
  Audio capture has run on the tested Mac, once the System Audio Recording permission was granted
  through `scripts/openloopd.sh audio-permission`. The audio sender takes the headset state's lock and writes to the link like the
  video forwarder; neither is real-time yet (S5).
- `openloopd` writes a JSON report per session to `~/Library/Logs/OpenLoop/sessions/`, including what
  became of its sound.
- `openloopd` reads its settings file and serves the [Control API](#control-api); the API has
  run against test instances only (`apps/openloopd/tests/control.rs`), not yet against the
  installed agent or the desktop app.
- `openloopd` records [Telemetry](#telemetry) and serves it to the control API. It has run against
  test instances and the fake headset only; the Quest client's `ClientStats` (decode, display,
  battery and thermal numbers) builds and is unit-tested but has not yet been read from a headset.
- `openloopd` serves the [App library](#app-library) to the control API, `openloopd apps` and the
  headset. It has run against test instances and the fake headset only: no app has yet been
  started from the headset, nor brought to the front of a real session.
- `openloopd` serves the wearer's [Media](#media) and serves headsets over [Wi-Fi](#wi-fi). Both have
  run against test instances and the fake headset only; the installed `openloopd` has also been
  found over mDNS by a probe on the local network, and refused it as unpaired. The Quest client
  links over Wi-Fi, pairs, browses the media and plays it, tested on the host; none of it has yet
  run on a headset.
- `xrWaitFrame` still paces a local grid (S4) and no thread is real-time (S5). A `openloopd` that
  exits takes its sessions with it: the runtime queues `XR_SESSION_STATE_LOSS_PENDING` and the
  session's frame calls return `XR_SESSION_LOSS_PENDING` until the app destroys it. An app that
  then makes a new session, as `hello_xr` does, streams again through the relaunched `openloopd`;
  one that ignores the loss keeps running without video. Keeping sessions across a restart is S5.
- `OPENLOOP_INPROCESS=1` keeps the pre-R2 path for A/B comparisons until S5: the runtime binds the
  headset's port itself, so `openloopd` must be stopped first (`scripts/openloopd.sh stop`).
- `scripts/openloopd.sh` builds `openloopd`, signs a copy into `~/Library/Application Support/OpenLoop/`,
  installs `~/Library/LaunchAgents/dev.openloop.openloopd.plist` (`MachServices`, `KeepAlive`,
  `ProcessType Interactive`, `ThrottleInterval 1`, `LimitLoadToSessionType Aqua`) and logs to
  `~/Library/Logs/OpenLoop/openloopd.log`. `scripts/run.sh` runs its `ensure` before every app, which
  restarts `openloopd` only when its binary or plist changed, so the headset's link survives
  relaunching an app.
- On Linux `scripts/openloopd.sh` hands over to `scripts/openloopd-linux.sh`, which installs
  `openloopd` into `$XDG_STATE_HOME/openloop/` (`~/.local/state/openloop/` when `XDG_STATE_HOME`
  is unset) as the systemd user service `openloopd.service`, logging to `logs/openloopd.log` there
  (see [Runtime ↔ openloopd](#runtime--openloopd)). There it captures no app's sound, the tap being Core
  Audio's, and with no runtime it streams no app. Its movies are converted with VA-API on a GPU
  that encodes, else on the CPU when the headset cannot decode them (see [Media](#media)). Its tests pass on Linux and it has run as the
  installed service, but no headset has yet linked to it.

## Repository layout

```
openloop/
├── packages/rust/
│   ├── openxr-abi/     openloop-openxr-abi    — OpenXR C types generated from the SDK headers
│   ├── openxr-gen/     openloop-openxr-gen    — generates the runtime's dispatch table
│   ├── protocol/       openloop-protocol      — wire protocol, shared with the Quest client
│   ├── stream/         openloop-stream        — link, clock sync, poses, compositor, encoder
│   ├── runtime/        openloop-runtime       — the runtime dylib the loader loads
│   ├── ipc/            openloop-ipc           — runtime ↔ openloopd contract
│   ├── audiotap/       openloop-audiotap      — Core Audio process-tap capture for openloopd
│   ├── control/        openloop-control       — openloopd ↔ desktop app control API
│   ├── wifi/           openloop-wifi          — Wi-Fi links: iroh nodes, pairing, mDNS
│   ├── playout/        openloop-playout       — the headset's audio playout, host-testable
│   ├── fake-headset/   openloop-fake-headset  — scripted headset client for tests
│   └── e2e/            openloop-e2e           — the end-to-end check behind scripts/e2e.sh
├── apps/openloopd/       openloopd              — the per-user agent that owns the headset
├── apps/quest/         openloop-quest         — the Quest client
├── apps/openloop-app/  openloop-app           — the desktop app (Tauri), outside default-members
├── examples/godot/     stock Godot projects, the developer-facing acceptance test
├── scripts/            SDK build, bindings, run, e2e, Quest packaging
├── third_party/        Khronos OpenXR-SDK-Source (pinned submodule)
└── docs/
```

