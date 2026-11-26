---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M89VEY938HRHNCSHFVFT8S7R
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5DJNP0THS5DW2SSBWN
address: 1e4
tags:
  - openloopd
  - runtime
  - stream
  - video
title: "The streaming pipeline: one frame through the runtime, the ring and openloopd"
created: 2026-11-25T17:18:40.931Z
updated: 2026-11-26T03:40:49.454Z
---

<!-- block 01M89VEY94BZMSR814TB90QSD8 -->

## Steps 1–5: from the app's frame into openloopd

```canvas
{
  "id": "01M89VEY8BPVXPV04BSV41FKFT",
  "title": "Streaming pipeline, steps 1–5",
  "nodes": [
    {"id":"n6a5t9es6gv","type":"text","x":0,"y":0,"width":216,"height":80,"text":"1 · Compose the eye images","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT","seen":"1b3f1a3a5da8200e"},{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZVWZ13V9JGXE14D36Z5","seen":"294f6dbb53194051"}]},
    {"id":"n9jc6kvffnt","type":"text","x":0,"y":128,"width":216,"height":64,"text":"2 · Encode HEVC","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZXCECZMKS4828XN1QZH","seen":"a2abfbc212704afb"}]},
    {"id":"n29gs348yw9","type":"text","x":264,"y":120,"width":216,"height":80,"text":"3 · Record latency histograms","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M863KXZR4QEPJXB68F0AN02S","seen":"8055b9fdf8824713"}]},
    {"id":"nebdpp89rjg","type":"text","x":0,"y":240,"width":216,"height":80,"text":"4 · Push the unit into the ring","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QWPX60A4CCEG15YSNKP","seen":"f90b93722dd3bce4"}]},
    {"id":"nmxhr7b474z","type":"text","x":0,"y":360,"width":216,"height":64,"text":"Ring the doorbell","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QXFH6WV5YYZV2C38M5S","seen":"1645024d0141006f"}]},
    {"id":"n59m7s43k7z","type":"text","x":0,"y":464,"width":216,"height":80,"text":"5 · The forwarder wakes and pops it","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R4479X50CVGH7VN917T","seen":"1e30c2fda5af9e0c"}]}
  ],
  "edges": [
    {"id":"n1y6t3c92t7","fromNode":"n9jc6kvffnt","fromSide":"bottom","toNode":"nebdpp89rjg","toSide":"top","toEnd":"arrow"},
    {"id":"ncj19be1fz1","fromNode":"nmxhr7b474z","fromSide":"bottom","toNode":"n59m7s43k7z","toSide":"top","toEnd":"arrow"},
    {"id":"ne0abyssd71","fromNode":"nebdpp89rjg","fromSide":"bottom","toNode":"nmxhr7b474z","toSide":"top","toEnd":"arrow"},
    {"id":"nhedqj4v4aj","fromNode":"n6a5t9es6gv","fromSide":"bottom","toNode":"n9jc6kvffnt","toSide":"top","toEnd":"arrow"},
    {"id":"njet82vtq7c","fromNode":"n9jc6kvffnt","fromSide":"right","toNode":"n29gs348yw9","toSide":"left","toEnd":"arrow"}
  ],
  "ink": []
}
```

<!-- block 01M8AXDCRX0078DX5BNGVAKCX8 -->

## Steps 6–8: openloopd to the headset

```canvas
{
  "id": "01M8AXDCRXN4KH1J1X4BXGNMX3",
  "title": "Streaming pipeline, steps 6–8",
  "nodes": [
    {"id":"nedj7r0kg66","type":"text","x":0,"y":0,"width":216,"height":80,"text":"6 · The stage forwards the unit","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R4479X50CVGH7VN917T","seen":"1e30c2fda5af9e0c"},{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R5HRJGK3243QENF0DY3","seen":"769c9d8ba552b263"}]},
    {"id":"n4nqm71q0kj","type":"text","x":264,"y":0,"width":216,"height":80,"text":"Only the session in front","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QZ8NFR65FATSY9D9ENM","seen":"c13d7c63115ed2dd"}]},
    {"id":"nfr2xckbnsc","type":"text","x":0,"y":120,"width":216,"height":80,"text":"7 · Start the stream, send video","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R5HRJGK3243QENF0DY3","seen":"769c9d8ba552b263"},{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5DJNP0THS5DW2SSBWN","seen":"1cbd7acf80c3dfce"}]},
    {"id":"nsvt9pmbdje","type":"text","x":0,"y":240,"width":216,"height":80,"text":"8 · Write it on the video lane","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5DJNP0THS5DW2SSBWN","seen":"1cbd7acf80c3dfce"},{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8634NQ2FMB73SBQW941Y4S3","seen":"87f4283545567028"}]},
    {"id":"n4f1xzpmbda","type":"text","x":0,"y":360,"width":216,"height":64,"text":"The Quest client","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4VCHVFFTDCPPA2AZ57","seen":"a52c2b73df71f219"}]}
  ],
  "edges": [
    {"id":"nb93p1yv5kw","fromNode":"n4nqm71q0kj","fromSide":"left","toNode":"nedj7r0kg66","toSide":"right","toEnd":"arrow"},
    {"id":"nf0mqqbtaz3","fromNode":"nsvt9pmbdje","fromSide":"bottom","toNode":"n4f1xzpmbda","toSide":"top","toEnd":"arrow","label":"TCP :47800"},
    {"id":"nj0bj5bp65n","fromNode":"nfr2xckbnsc","fromSide":"bottom","toNode":"nsvt9pmbdje","toSide":"top","toEnd":"arrow"},
    {"id":"nr0bbp5v5bk","fromNode":"nedj7r0kg66","fromSide":"bottom","toNode":"nfr2xckbnsc","toSide":"top","toEnd":"arrow"}
  ],
  "ink": []
}
```

<!-- block 01M8AXDCRXKY04B6FDSY7BKMRA -->

## Steps 9–10: the latency fed back

```canvas
{
  "id": "01M8AXDCRXVTEKG0MZ1EBNZ04Y",
  "title": "Streaming pipeline, steps 9–10",
  "nodes": [
    {"id":"nyxgkwnwc7x","type":"group","x":-20,"y":214,"width":256,"height":270,"label":"Read by the app's next frames"},
    {"id":"nef8btg34ry","type":"text","x":0,"y":0,"width":216,"height":80,"text":"The Quest: ClientStats, once a second","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4VCHVFFTDCPPA2AZ57","seen":"a52c2b73df71f219"}]},
    {"id":"nqzrk24dewy","type":"text","x":0,"y":120,"width":216,"height":80,"text":"9 · Learn the display latency","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RS63D24K5N3PKZRNQ26","seen":"c2309da71807e15c"}]},
    {"id":"nbs2hdxzgbh","type":"text","x":0,"y":240,"width":216,"height":80,"text":"Published in the records","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QWB4A307CGG2NKVQDHR","seen":"4a98a3dbbfb1f709"}]},
    {"id":"nv3030a8077","type":"text","x":264,"y":240,"width":216,"height":80,"text":"openloopd asks for a keyframe","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R4479X50CVGH7VN917T","seen":"1e30c2fda5af9e0c"}]},
    {"id":"n7xqpgex43m","type":"text","x":0,"y":360,"width":216,"height":104,"text":"10 · xrWaitFrame predicts the display time","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QTZ9S4D1W0571C5DPQF","seen":"b31ff9c439413241"}]}
  ],
  "edges": [
    {"id":"navm45ftprk","fromNode":"nef8btg34ry","fromSide":"bottom","toNode":"nqzrk24dewy","toSide":"top","toEnd":"arrow"},
    {"id":"ncbraws6kbs","fromNode":"nqzrk24dewy","fromSide":"bottom","toNode":"nbs2hdxzgbh","toSide":"top","toEnd":"arrow"},
    {"id":"nmnk1c9h91m","fromNode":"nbs2hdxzgbh","fromSide":"bottom","toNode":"n7xqpgex43m","toSide":"top","toEnd":"arrow"},
    {"id":"ntx7jqa1taq","fromNode":"nv3030a8077","fromSide":"left","toNode":"nbs2hdxzgbh","toSide":"right","toEnd":"arrow","stroke":"dashed"}
  ],
  "ink": []
}
```

<!-- block 01M8AXDCRYCVNEZHHJK50M4A0G -->

## Each step in the code

The app's thread runs [runtime/src/frame.rs#submit](code:packages/rust/runtime/src/frame.rs#L208-L357) from `xrEndFrame` ([session.rs](code:packages/rust/runtime/src/session.rs#L496-L523)); Metal's completion and VideoToolbox's threads are still in the app's process.

1. **Compose.** `compose(queue, eyes)` ([stream/src/compositor.rs](code:packages/rust/stream/src/compositor.rs#L455-L507)).
2. **Encode.** When the compose is done, `encode(…, keyframe)` ([stream/src/encoder.rs](code:packages/rust/stream/src/encoder.rs#L253-L282)).
3. **Histograms.** `output` ([encoder.rs#L292-L316](code:packages/rust/stream/src/encoder.rs#L292-L316)) records the compose and encode latencies.
4. **Into the ring.** `Sink::send` ([runtime/src/frame.rs#L172-L203](code:packages/rust/runtime/src/frame.rs#L172-L203)) → `push_access_unit` ([runtime/src/link.rs#L460-L477](code:packages/rust/runtime/src/link.rs#L460-L477)); the ring rings `openloopd_bell`.
5. **Forwarder.** The bell wakes openloopd's thread `openloopd-session-<id>`, `forward` in [openloopd/src/session.rs](code:apps/openloopd/src/session.rs#L306-L400), which pops the unit (`pop_into`).
6. **Stage.** `Stage::forward` ([openloopd/src/stage.rs](code:apps/openloopd/src/stage.rs#L74-L130)), only for the session in front.
7. **Send.** `start_stream` (a `ServerHello`) and `send_video` ([stream/src/headset.rs](code:packages/rust/stream/src/headset.rs#L254-L276)), on openloop-stream's threads `openloop-link` and `openloop-ping`.
8. **Video lane.** `StreamLink` writes it on the Video lane ([stream/src/link.rs#L457-L461](code:packages/rust/stream/src/link.rs#L457-L461)), over TCP port 47800 to the Quest.
9. **Display latency.** The Quest's `ClientStats`, once a second, go to `DisplayLatency::observe` ([stream/src/latency.rs](code:packages/rust/stream/src/latency.rs#L41-L55)) → `publish_timing`.
10. **Prediction.** `latency_ns` becomes `predictedDisplayTime` in `xr_wait_frame` ([runtime/src/session.rs#L412-L464](code:packages/rust/runtime/src/session.rs#L412-L464)).

Beside the steps, openloopd's `request_keyframe` ([session.rs#L211-L215](code:apps/openloopd/src/session.rs#L211-L215)) bumps `keyframe_requests` in the same records, which the next `submit` reads ([frame.rs#L300-L307](code:packages/rust/runtime/src/frame.rs#L300-L307)).
