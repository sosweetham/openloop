---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M89VEYC2TK1FXW5SBAH5CSQT
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5DJNP0THS5DW2SSBWN
address: 1e6
tags:
  - quest
  - runtime
  - stream
  - time
title: "Flow: pose and input from the headset back to the Mac app, and haptics out"
created: 2026-11-25T17:18:41.026Z
updated: 2026-11-26T03:40:49.456Z
---

<!-- block 01M89VEYC3D8C2291K7Y00WCX1 -->

## Steps 1–4: from the Quest to openloopd

```canvas
{
  "id": "01M89VEYBM9ZS9BQGHQFPT6BAE",
  "title": "Pose and input back, steps 1–4",
  "nodes": [
    {"id":"nm9zfskrpzw","type":"text","x":0,"y":0,"width":216,"height":104,"text":"1 · Locate head and eyes at the frame's time","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZYV9DCHHEYH07ZZ4BCD","seen":"857294cf6895ce0a"}]},
    {"id":"nyaafr8bp8n","type":"text","x":0,"y":144,"width":216,"height":96,"text":"Head and eye poses valid?","shape":"decision"},
    {"id":"nwmg9ncqmfc","type":"text","x":264,"y":152,"width":216,"height":80,"text":"No: skipped this frame","shape":"terminal","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZYV9DCHHEYH07ZZ4BCD","seen":"857294cf6895ce0a"}]},
    {"id":"nryhv6j46vr","type":"text","x":0,"y":280,"width":216,"height":104,"text":"2 · Read the controllers; send Tracking","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZYV9DCHHEYH07ZZ4BCD","seen":"857294cf6895ce0a"},{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5B0G7E9FWMHTXAB2XR","seen":"9d1d53333cc654e7"}]},
    {"id":"nd1g6hycdms","type":"text","x":0,"y":424,"width":216,"height":112,"text":"3 · openloopd: tracking sane?","shape":"decision","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5DJNP0THS5DW2SSBWN","seen":"1cbd7acf80c3dfce"}]},
    {"id":"n2ej7nc0s96","type":"text","x":264,"y":448,"width":216,"height":64,"text":"No: dropped","shape":"terminal","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5DJNP0THS5DW2SSBWN","seen":"1cbd7acf80c3dfce"}]},
    {"id":"n9k3gg2mxk2","type":"text","x":0,"y":576,"width":216,"height":80,"text":"4 · Sample time onto the Mac's clock","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RRJFHT3VCMFNGRWK9NZ","seen":"7402a1f588c619da"}]}
  ],
  "edges": [
    {"id":"n7snc01jrge","fromNode":"nryhv6j46vr","fromSide":"bottom","toNode":"nd1g6hycdms","toSide":"top","toEnd":"arrow","label":"over TCP"},
    {"id":"nbx2ps11e95","fromNode":"nd1g6hycdms","fromSide":"bottom","toNode":"n9k3gg2mxk2","toSide":"top","toEnd":"arrow","label":"yes"},
    {"id":"njc1at0rp7a","fromNode":"nyaafr8bp8n","fromSide":"right","toNode":"nwmg9ncqmfc","toSide":"left","toEnd":"arrow","label":"no"},
    {"id":"nk3ak7fmaqj","fromNode":"nm9zfskrpzw","fromSide":"bottom","toNode":"nyaafr8bp8n","toSide":"top","toEnd":"arrow"},
    {"id":"nmpaaw27adq","fromNode":"nd1g6hycdms","fromSide":"right","toNode":"n2ej7nc0s96","toSide":"left","toEnd":"arrow","label":"no"},
    {"id":"nxcx3ymq1f5","fromNode":"nyaafr8bp8n","fromSide":"bottom","toNode":"nryhv6j46vr","toSide":"top","toEnd":"arrow","label":"yes"}
  ],
  "ink": []
}
```

<!-- block 01M8AXDCS0N7SHFSZXATMCDEM6 -->

## Steps 5–8: into the app

```canvas
{
  "id": "01M8AXDCS0NVQPEW57AQQ5WK0A",
  "title": "Pose and input back, steps 5–8",
  "nodes": [
    {"id":"n98z8jcb95h","type":"text","x":0,"y":0,"width":216,"height":80,"text":"5 · Publish it in shared memory","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R4479X50CVGH7VN917T","seen":"1e30c2fda5af9e0c"}]},
    {"id":"ngb3c6je3yt","type":"text","x":0,"y":120,"width":216,"height":104,"text":"6 · The runtime reads the latest, extrapolated","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QWB4A307CGG2NKVQDHR","seen":"4a98a3dbbfb1f709"},{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT","seen":"1b3f1a3a5da8200e"}]},
    {"id":"nejmsqktqfc","type":"text","x":0,"y":264,"width":216,"height":80,"text":"7 · xrLocateViews, xrLocateSpace","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT","seen":"1b3f1a3a5da8200e"}]},
    {"id":"n75xyrqq7kh","type":"text","x":0,"y":384,"width":216,"height":96,"text":"Session FOCUSED?","shape":"decision"},
    {"id":"nz9t72kxndh","type":"text","x":264,"y":392,"width":216,"height":80,"text":"No: controllers not read","shape":"terminal","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QS5FB45PBS1R3NKD3PH","seen":"4a967ead29ae9a90"}]},
    {"id":"nek2r3htqhz","type":"text","x":0,"y":520,"width":216,"height":80,"text":"8 · Poses and buttons reach the app's actions","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QS5FB45PBS1R3NKD3PH","seen":"4a967ead29ae9a90"}]}
  ],
  "edges": [
    {"id":"n6bjk3aab7q","fromNode":"n98z8jcb95h","fromSide":"bottom","toNode":"ngb3c6je3yt","toSide":"top","toEnd":"arrow","label":"snapshots"},
    {"id":"n6ncw5w0bn9","fromNode":"n75xyrqq7kh","fromSide":"bottom","toNode":"nek2r3htqhz","toSide":"top","toEnd":"arrow","label":"yes"},
    {"id":"n83vr2vz5fw","fromNode":"n75xyrqq7kh","fromSide":"right","toNode":"nz9t72kxndh","toSide":"left","toEnd":"arrow","label":"no"},
    {"id":"nawfdy5zjmd","fromNode":"nejmsqktqfc","fromSide":"bottom","toNode":"n75xyrqq7kh","toSide":"top","toEnd":"arrow"},
    {"id":"nkvp1cetfhy","fromNode":"ngb3c6je3yt","fromSide":"bottom","toNode":"nejmsqktqfc","toSide":"top","toEnd":"arrow"}
  ],
  "ink": []
}
```

<!-- block 01M8AXDCS0PTVAQRX752YN4C0N -->

## Haptics out

```canvas
{
  "id": "01M8AXDCS1QRV43MEWNTH77T6H",
  "title": "Haptics out",
  "nodes": [
    {"id":"nkx4b9zceta","type":"text","x":0,"y":0,"width":216,"height":80,"text":"The app: xrApplyHapticFeedback","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QS5FB45PBS1R3NKD3PH","seen":"4a967ead29ae9a90"},{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QWPX60A4CCEG15YSNKP","seen":"f90b93722dd3bce4"}]},
    {"id":"nk9jn6hybn4","type":"text","x":0,"y":120,"width":216,"height":80,"text":"openloopd: to the session in front","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R4479X50CVGH7VN917T","seen":"1e30c2fda5af9e0c"},{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R5HRJGK3243QENF0DY3","seen":"769c9d8ba552b263"}]},
    {"id":"nmdxa1vdrn9","type":"text","x":0,"y":240,"width":216,"height":64,"text":"The Quest plays it","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZYV9DCHHEYH07ZZ4BCD","seen":"857294cf6895ce0a"}]}
  ],
  "edges": [
    {"id":"n3sfjqmsb4f","fromNode":"nkx4b9zceta","fromSide":"bottom","toNode":"nk9jn6hybn4","toSide":"top","toEnd":"arrow","label":"ring"},
    {"id":"nqzysnshaj9","fromNode":"nk9jn6hybn4","fromSide":"bottom","toNode":"nmdxa1vdrn9","toSide":"top","toEnd":"arrow","label":"Haptics"}
  ],
  "ink": []
}
```

<!-- block 01M8AXDCS17MF503APNEY0MD3V -->

## Each step in the code

1. **Locate.** On the Quest ([quest/src/headset.rs](code:apps/quest/src/headset.rs)), `Headset::frame` → `send_tracking` ([L772-L836](code:apps/quest/src/headset.rs#L772-L836)) locates the head and eye views at the frame's time. With an invalid pose the sample is skipped this frame.
2. **Send.** `Input::sample` ([L937-L980](code:apps/quest/src/headset.rs#L937-L980)) reads the controllers; `Message::Tracking` (kind 3) goes out through `Net::send` ([net.rs#L200-L202](code:apps/quest/src/net.rs#L200-L202)).
3. **Sane?** In openloopd, on thread `openloop-link`, `Headset::handle` ([stream/src/headset.rs#L359-L431](code:packages/rust/stream/src/headset.rs#L359-L431)) drops a sample that fails `tracking_is_sane` ([L443-L449](code:packages/rust/stream/src/headset.rs#L443-L449)).
4. **Mac time.** Once synced, the sample time goes onto the Mac's clock with `ClockSync::to_mac` ([stream/src/time.rs#L55-L57](code:packages/rust/stream/src/time.rs#L55-L57)), as a `Change::Tracking`.
5. **Publish.** `Hub::changed` ([openloopd/src/daemon.rs#L199-L259](code:apps/openloopd/src/daemon.rs#L199-L259)) → `Session::reflect` ([session.rs#L170-L208](code:apps/openloopd/src/session.rs#L170-L208)) → `publish_tracking` ([L248-L252](code:apps/openloopd/src/session.rs#L248-L252)), through `tracking_sample` ([stream/src/shared.rs#L47-L73](code:packages/rust/stream/src/shared.rs#L47-L73)).
6. **Read.** In the app, `OpenLoopdSession::tracked` ([runtime/src/link.rs#L434-L439](code:packages/rust/runtime/src/link.rs#L434-L439)): `tracking.latest()` → `shared::tracked` ([L76-L109](code:packages/rust/stream/src/shared.rs#L76-L109)), extrapolated.
7. **Locate in the app.** `xrLocateViews` ([runtime/src/space.rs#L329-L369](code:packages/rust/runtime/src/space.rs#L329-L369)) and `xrLocateSpace` ([L231-L272](code:packages/rust/runtime/src/space.rs#L231-L272)).
8. **Actions.** `xrSyncActions` ([runtime/src/actions.rs#L425-L459](code:packages/rust/runtime/src/actions.rs#L425-L459)) reads the controllers only when the session is FOCUSED; otherwise `XR_SESSION_NOT_FOCUSED`.

**Haptics.** `xrApplyHapticFeedback` ([runtime/src/actions.rs#L711-L739](code:packages/rust/runtime/src/actions.rs#L711-L739)) → `SessionLink::haptic` ([runtime/src/link.rs#L362-L374](code:packages/rust/runtime/src/link.rs#L362-L374)) puts an Event in the `to_openloopd` ring. The forwarder's `haptic` ([openloopd/src/session.rs#L411-L435](code:apps/openloopd/src/session.rs#L411-L435)) → `Stage::haptic` ([stage.rs#L198-L200](code:apps/openloopd/src/stage.rs#L198-L200)), for the session in front only → `Haptics` (kind 8). On the Quest, `pump_network` → `Input::haptics` ([quest/src/headset.rs#L982-L998](code:apps/quest/src/headset.rs#L982-L998)).
