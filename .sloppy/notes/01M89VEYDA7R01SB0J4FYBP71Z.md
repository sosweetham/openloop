---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M89VEYDA7R01SB0J4FYBP71Z
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J50V8FH5WZNJ9A1FX21
address: 1d8e
tags:
  - app-library
  - control-api
  - desktop-app
  - openloopd
title: "Flow: launching and stopping an app through the control API"
created: 2026-11-25T17:18:41.066Z
updated: 2026-11-26T03:40:49.456Z
---

<!-- block 01M89VEYDAE4FT79Q9XQJECEQ2 -->

## Steps 1–4: the request

```canvas
{
  "id": "01M89VEYCWJRN7QQVFE79JVBQP",
  "title": "Launch, steps 1–4",
  "nodes": [
    {"id":"ne05yfqvzp7","type":"text","x":0,"y":0,"width":216,"height":80,"text":"1 · Library page: Launch","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M890702WTJZSN48GMY202PZN","seen":"6bbdfc9be1bc6419"}]},
    {"id":"n3d8tdzbgtm","type":"text","x":0,"y":120,"width":216,"height":80,"text":"2 · Tauri command, off the main thread","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M890701JE8RGZN3P1EDZ08YH","seen":"8d705a5299f40fa6"}]},
    {"id":"nbggfhq2mwm","type":"text","x":0,"y":240,"width":216,"height":80,"text":"3 · One JSON line on control.sock","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J50V8FH5WZNJ9A1FX21","seen":"23b642d8775308c4"},{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R9E986YEVHSVS5E0KF9","seen":"3fe73d4b49ae959d"}]},
    {"id":"nndm2vahwnd","type":"text","x":0,"y":360,"width":216,"height":80,"text":"4 · openloopd handles LaunchApp","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J50V8FH5WZNJ9A1FX21","seen":"23b642d8775308c4"}]}
  ],
  "edges": [
    {"id":"nbynkjmnxj8","fromNode":"ne05yfqvzp7","fromSide":"bottom","toNode":"n3d8tdzbgtm","toSide":"top","toEnd":"arrow"},
    {"id":"njznk3jrm2b","fromNode":"nbggfhq2mwm","fromSide":"bottom","toNode":"nndm2vahwnd","toSide":"top","toEnd":"arrow","label":"one line back"},
    {"id":"nkp6mek72sq","fromNode":"n3d8tdzbgtm","fromSide":"bottom","toNode":"nbggfhq2mwm","toSide":"top","toEnd":"arrow"}
  ],
  "ink": []
}
```

<!-- block 01M8AXDCS198XY3FK6PDN1MCYC -->

## Steps 5–8: launching

```canvas
{
  "id": "01M8AXDCS1BE2V3KAVH3302EGF",
  "title": "Launch, steps 5–8",
  "nodes": [
    {"id":"nh1a7yfbjv7","type":"text","x":0,"y":0,"width":216,"height":80,"text":"5 · The app library launches it","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RBH52FQE8SR3KKCFGZR","seen":"282cd40f0c0f87ee"}]},
    {"id":"nh6gpnwer2e","type":"text","x":0,"y":120,"width":216,"height":96,"text":"Already running?","shape":"decision"},
    {"id":"n0wnnq16zwq","type":"text","x":264,"y":128,"width":216,"height":80,"text":"Yes: bring it to the front","shape":"terminal","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RBH52FQE8SR3KKCFGZR","seen":"282cd40f0c0f87ee"},{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RFDHGZQTS9CYTKW89A7","seen":"52a816c125c61da6"}]},
    {"id":"n5bm8hqzr0c","type":"text","x":0,"y":256,"width":216,"height":80,"text":"6 · Spawn it with OpenLoop as its runtime","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RE5TZJHTKP9XZN0EGAE","seen":"376fb597eac4485d"},{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QPGSTQFKSM1FR66J8Q1","seen":"2b1c903c860c7700"}]},
    {"id":"nmxt184qsg2","type":"text","x":0,"y":376,"width":216,"height":80,"text":"7 · The app creates its OpenXR session","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT","seen":"1b3f1a3a5da8200e"},{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R4479X50CVGH7VN917T","seen":"1e30c2fda5af9e0c"}]},
    {"id":"n84thtc6ey4","type":"text","x":0,"y":496,"width":216,"height":80,"text":"8 · xrBeginSession: frames stream","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R4479X50CVGH7VN917T","seen":"1e30c2fda5af9e0c"}]}
  ],
  "edges": [
    {"id":"n74ydh3bkg4","fromNode":"nh1a7yfbjv7","fromSide":"bottom","toNode":"nh6gpnwer2e","toSide":"top","toEnd":"arrow"},
    {"id":"n7jx2bc7bnk","fromNode":"n5bm8hqzr0c","fromSide":"bottom","toNode":"nmxt184qsg2","toSide":"top","toEnd":"arrow","label":"it starts"},
    {"id":"nbwhfybxjt2","fromNode":"nh6gpnwer2e","fromSide":"bottom","toNode":"n5bm8hqzr0c","toSide":"top","toEnd":"arrow","label":"no"},
    {"id":"ncw13r13t8w","fromNode":"nh6gpnwer2e","fromSide":"right","toNode":"n0wnnq16zwq","toSide":"left","toEnd":"arrow","label":"yes"},
    {"id":"nd8hfrpt28t","fromNode":"nmxt184qsg2","fromSide":"bottom","toNode":"n84thtc6ey4","toSide":"top","toEnd":"arrow"}
  ],
  "ink": []
}
```

<!-- block 01M8AXDCS1QFCWWAJ9TQ56SAPA -->

## Stopping

```canvas
{
  "id": "01M8AXDCS1KWTT0D99VV87KYWX",
  "title": "Stop",
  "nodes": [
    {"id":"n79ah78qrw3","type":"text","x":132,"y":0,"width":216,"height":80,"text":"Stop on its row: StopSession","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J50V8FH5WZNJ9A1FX21","seen":"23b642d8775308c4"}]},
    {"id":"nw3qp9pt2et","type":"text","x":132,"y":120,"width":216,"height":96,"text":"Did openloopd start this app?","shape":"decision"},
    {"id":"njfktvtgy4b","type":"text","x":0,"y":268,"width":216,"height":80,"text":"SIGTERM to its group, SIGKILL after 5 s","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RETMZMQWGRYHA4RE2Y7","seen":"a446802271df2c92"}]},
    {"id":"nc3n4wgrwkc","type":"text","x":264,"y":256,"width":216,"height":104,"text":"SIGTERM to the pid, SIGKILL after 5 s if the same executable","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J50V8FH5WZNJ9A1FX21","seen":"23b642d8775308c4"}]}
  ],
  "edges": [
    {"id":"nb46sdprb2p","fromNode":"n79ah78qrw3","fromSide":"bottom","toNode":"nw3qp9pt2et","toSide":"top","toEnd":"arrow"},
    {"id":"nndjjvxpav9","fromNode":"nw3qp9pt2et","fromSide":"left","toNode":"njfktvtgy4b","toSide":"top","toEnd":"arrow","label":"yes"},
    {"id":"npp1b24zwef","fromNode":"nw3qp9pt2et","fromSide":"right","toNode":"nc3n4wgrwkc","toSide":"top","toEnd":"arrow","label":"no"}
  ],
  "ink": []
}
```

<!-- block 01M8AXDCS1AVQ842GR4E6T3J3G -->

## Each step in the code

1. **Launch.** [Library.svelte](code:apps/openloop-app/src/lib/Library.svelte#L242-L242) Launch → `api.launchApp` → `invoke('launch_app')` ([api.ts](code:apps/openloop-app/src/lib/api.ts#L26-L26)).
2. **Tauri.** `launch_app` ([src-tauri/src/control.rs#L144-L146](code:apps/openloop-app/src-tauri/src/control.rs#L144-L146)) → `call_off_main` ([L52-L56](code:apps/openloop-app/src-tauri/src/control.rs#L52-L56), `spawn_blocking`) → `call` ([L34-L40](code:apps/openloop-app/src-tauri/src/control.rs#L34-L40)).
3. **The line.** `call_at_with_timeout` ([packages/rust/control/src/lib.rs#L686-L699](code:packages/rust/control/src/lib.rs#L686-L699)) writes one JSON line, `{"request":"launch_app","id":…}`, on `control.sock` and reads one line back.
4. **Handled.** openloopd's `openloopd-control-client` thread: `serve` ([openloopd/src/control.rs#L724-L754](code:apps/openloopd/src/control.rs#L724-L754)) → `Control::handle` ([L190-L292](code:apps/openloopd/src/control.rs#L190-L292)) → `Request::LaunchApp` ([L215-L219](code:apps/openloopd/src/control.rs#L215-L219)).
5. **Library.** `Library::launch` ([openloopd/src/library.rs#L472-L522](code:apps/openloopd/src/library.rs#L472-L522)). Already running: `front_running` ([L525-L547](code:apps/openloopd/src/library.rs#L525-L547)) runs `open -a` for a bundle, then brings its session forward.
6. **Spawn.** `Launcher::command` ([openloopd/src/launch.rs#L42-L92](code:apps/openloopd/src/launch.rs#L42-L92)) sets `XR_RUNTIME_JSON` ([L71](code:apps/openloopd/src/launch.rs#L71-L71)) and its own process group, then spawns; `watch` ([library.rs#L613-L621](code:apps/openloopd/src/library.rs#L613-L621)) reaps it.
7. **Session.** `xrCreateInstance` ([runtime/src/instance.rs#L106-L126](code:packages/rust/runtime/src/instance.rs#L106-L126)) → `link::connect` over NSXPC; `xrCreateSession` → `Daemon::create_session` ([openloopd/src/daemon.rs#L398-L438](code:apps/openloopd/src/daemon.rs#L398-L438)): the region and the forwarder.
8. **Begin.** `xrBeginSession` → `Daemon::begin_session` ([L440-L452](code:apps/openloopd/src/daemon.rs#L440-L452)): brought forward, `Phase::Running`, and frames stream.

**Stop.** Later, Stop on the app's row calls `api.stopSession` ([Library.svelte#L233](code:apps/openloop-app/src/lib/Library.svelte#L233-L233)): `Request::StopSession { session }` ([openloopd/src/control.rs#L221](code:apps/openloopd/src/control.rs#L221-L221)) → `Control::stop_session` ([L91-L113](code:apps/openloopd/src/control.rs#L91-L113)). For an app openloopd started, `Library::stop` ([library.rs#L567-L582](code:apps/openloopd/src/library.rs#L567-L582)) sends SIGTERM to the process group (`signal`, [launch.rs#L200](code:apps/openloopd/src/launch.rs#L200-L200)) and `escalate` ([library.rs#L593-L610](code:apps/openloopd/src/library.rs#L593-L610)) sends SIGKILL after `STOP_GRACE`, 5 s. For any other, `stop_process` ([control.rs#L352-L381](code:apps/openloopd/src/control.rs#L352-L381)) sends SIGTERM to the pid, and the `openloopd-stop` thread sends SIGKILL 5 s later if it is still the same executable.
