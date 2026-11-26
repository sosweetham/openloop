---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M89VEYAP0TTK9D4XXQRBTW2C
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5DJNP0THS5DW2SSBWN
address: 1e5
tags:
  - quest
  - stream
  - transport
  - video
title: "Flow: a frame from the Mac app to the headset display"
created: 2026-11-25T17:18:40.982Z
updated: 2026-11-26T04:02:10.981Z
---

<!-- block 01M89VEYAQD2KV6Z7262RMKMGC -->

## Steps 1–3: in the app's process

```canvas
{
  "id": "01M89VEYA1FT7KV1WKBJY4BT34",
  "title": "A frame to the headset, steps 1–3",
  "nodes": [
    {"id":"n80sh87wvc5","type":"text","x":0,"y":0,"width":216,"height":80,"text":"1 · xrEndFrame → frame::submit","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT","seen":"1b3f1a3a5da8200e"}]},
    {"id":"nkb240vjwag","type":"text","x":0,"y":120,"width":216,"height":96,"text":"Linked, at the same size?","shape":"decision"},
    {"id":"n6qpr2qpykv","type":"text","x":264,"y":128,"width":216,"height":80,"text":"No: owe a keyframe, drop this frame","shape":"terminal","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT","seen":"1b3f1a3a5da8200e"}]},
    {"id":"n2ye7h4wtm8","type":"text","x":0,"y":256,"width":216,"height":80,"text":"2 · A keyframe if one is asked for or owed","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT","seen":"1b3f1a3a5da8200e"},{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QZ8NFR65FATSY9D9ENM","seen":"c13d7c63115ed2dd"}]},
    {"id":"n6q00sy4bhh","type":"text","x":0,"y":376,"width":216,"height":112,"text":"A free compositor slot?","shape":"decision"},
    {"id":"nz8f2v80vs1","type":"text","x":264,"y":392,"width":216,"height":80,"text":"No: dropped before encode","shape":"terminal","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M863KXZR4QEPJXB68F0AN02S","seen":"8055b9fdf8824713"}]},
    {"id":"n3h8ew37gq7","type":"text","x":0,"y":528,"width":216,"height":80,"text":"3 · Compose: side by side, 4:2:0","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZVWZ13V9JGXE14D36Z5","seen":"294f6dbb53194051"},{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RWH11X0VA8BQNH450YD","seen":"38aa11359f71328c"}]}
  ],
  "edges": [
    {"id":"n0pff4e2t7f","fromNode":"nkb240vjwag","fromSide":"right","toNode":"n6qpr2qpykv","toSide":"left","toEnd":"arrow","label":"no"},
    {"id":"n2fexw21746","fromNode":"n80sh87wvc5","fromSide":"bottom","toNode":"nkb240vjwag","toSide":"top","toEnd":"arrow"},
    {"id":"n2ytbr6gt7z","fromNode":"nkb240vjwag","fromSide":"bottom","toNode":"n2ye7h4wtm8","toSide":"top","toEnd":"arrow","label":"yes"},
    {"id":"n9jzq0smdgw","fromNode":"n6q00sy4bhh","fromSide":"bottom","toNode":"n3h8ew37gq7","toSide":"top","toEnd":"arrow","label":"yes"},
    {"id":"nf1t9ew320n","fromNode":"n2ye7h4wtm8","fromSide":"bottom","toNode":"n6q00sy4bhh","toSide":"top","toEnd":"arrow"},
    {"id":"nqmmg03x887","fromNode":"n6q00sy4bhh","fromSide":"right","toNode":"nz8f2v80vs1","toSide":"left","toEnd":"arrow","label":"no"}
  ],
  "ink": []
}
```

<!-- block 01M8AXDCRZ96Q68JABVY0YWFVC -->

## Steps 4–5: encoded, and handed to openloopd

```canvas
{
  "id": "01M8AXDCRZFXFVWDECKX260NKN",
  "title": "A frame to the headset, steps 4–5",
  "nodes": [
    {"id":"nt06a8s9gr9","type":"text","x":0,"y":0,"width":216,"height":64,"text":"4 · Encode HEVC","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZXCECZMKS4828XN1QZH","seen":"a2abfbc212704afb"},{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RXBMKN37ECWR68HEXBH","seen":"9d789a042014fbc6"}]},
    {"id":"n95wntn8n8v","type":"text","x":0,"y":104,"width":216,"height":96,"text":"Room in the ring?","shape":"decision"},
    {"id":"njv4yjrb90b","type":"text","x":264,"y":120,"width":216,"height":64,"text":"No: lost after encode","shape":"terminal","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M863KXZR4QEPJXB68F0AN02S","seen":"8055b9fdf8824713"}]},
    {"id":"nk5ar2c1hdr","type":"text","x":0,"y":240,"width":216,"height":80,"text":"5 · The forwarder pops the unit","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R4479X50CVGH7VN917T","seen":"1e30c2fda5af9e0c"},{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QWPX60A4CCEG15YSNKP","seen":"f90b93722dd3bce4"}]},
    {"id":"njj87atspae","type":"text","x":0,"y":360,"width":216,"height":112,"text":"In front, headset ready, not stale?","shape":"decision"},
    {"id":"nmk33r92a49","type":"text","x":264,"y":376,"width":216,"height":80,"text":"No: owe a keyframe; if stale, ask for one","shape":"terminal","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R4479X50CVGH7VN917T","seen":"1e30c2fda5af9e0c"},{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R5HRJGK3243QENF0DY3","seen":"769c9d8ba552b263"}]},
    {"id":"nfr8r74e4yn","type":"text","x":0,"y":512,"width":216,"height":112,"text":"Stream announced, or a keyframe?","shape":"decision"},
    {"id":"ngbe69k9ctr","type":"text","x":264,"y":528,"width":216,"height":80,"text":"No: dropped until a keyframe","shape":"terminal","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R5HRJGK3243QENF0DY3","seen":"769c9d8ba552b263"},{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QZ8NFR65FATSY9D9ENM","seen":"c13d7c63115ed2dd"}]},
    {"id":"nek4wa217gv","type":"text","x":0,"y":664,"width":216,"height":56,"text":"Yes: on to step 6","shape":"terminal"}
  ],
  "edges": [
    {"id":"n475vf7atf2","fromNode":"njj87atspae","fromSide":"right","toNode":"nmk33r92a49","toSide":"left","toEnd":"arrow","label":"no"},
    {"id":"n5n5chkcwsg","fromNode":"nk5ar2c1hdr","fromSide":"bottom","toNode":"njj87atspae","toSide":"top","toEnd":"arrow"},
    {"id":"n86vqpkvpjc","fromNode":"nfr8r74e4yn","fromSide":"bottom","toNode":"nek4wa217gv","toSide":"top","toEnd":"arrow","label":"yes"},
    {"id":"naf3z06ygn0","fromNode":"nt06a8s9gr9","fromSide":"bottom","toNode":"n95wntn8n8v","toSide":"top","toEnd":"arrow"},
    {"id":"nnpfzcjs019","fromNode":"nfr8r74e4yn","fromSide":"right","toNode":"ngbe69k9ctr","toSide":"left","toEnd":"arrow","label":"no"},
    {"id":"nycvtxegkmt","fromNode":"n95wntn8n8v","fromSide":"bottom","toNode":"nk5ar2c1hdr","toSide":"top","toEnd":"arrow","label":"yes"},
    {"id":"nz7s73k87bp","fromNode":"njj87atspae","fromSide":"bottom","toNode":"nfr8r74e4yn","toSide":"top","toEnd":"arrow","label":"yes"},
    {"id":"nzxppf6ngcj","fromNode":"n95wntn8n8v","fromSide":"right","toNode":"njv4yjrb90b","toSide":"left","toEnd":"arrow","label":"no"}
  ],
  "ink": []
}
```

<!-- block 01M8AXDCRZENV8WCYPW6GP75MX -->

## Steps 6–7: onto the wire

```canvas
{
  "id": "01M8AXDCRZZZ3EVSD7YR9EJVPA",
  "title": "A frame to the headset, steps 6–7",
  "nodes": [
    {"id":"nwys0161j53","type":"text","x":0,"y":0,"width":216,"height":56,"text":"Yes, from step 5","shape":"terminal"},
    {"id":"ngbhh52p8ht","type":"text","x":0,"y":96,"width":216,"height":80,"text":"6 · Start the stream if new; send video","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R5HRJGK3243QENF0DY3","seen":"769c9d8ba552b263"},{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5DJNP0THS5DW2SSBWN","seen":"1cbd7acf80c3dfce"}]},
    {"id":"nxmcd2687tw","type":"text","x":0,"y":216,"width":216,"height":64,"text":"7 · The video lane","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R0ZMSR38XBDZNN3Z2M1","seen":"5b873c4cb78ad0f0"},{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8634NQ2FMB73SBQW941Y4S3","seen":"87f4283545567028"}]},
    {"id":"ngze95bs4bz","type":"text","x":0,"y":320,"width":216,"height":112,"text":"The Quest: USB networking up?","shape":"decision","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8634NRE9S5H1242T5NGZG1Q","seen":"7c01d16be0038926"}]},
    {"id":"nmr89sqje8g","type":"text","x":0,"y":472,"width":216,"height":104,"text":"USB networking: the Mac’s link-local address","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903RCJFJV261PRSWEBYR6F","seen":"479171032fb8105e"},{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R2AVSD2GV3SJ1PKAEJ3","seen":"49505e140ef30ef7"}]},
    {"id":"ntxbpesweyg","type":"text","x":264,"y":484,"width":216,"height":80,"text":"adb fallback: 127.0.0.1:47800","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903RB3SKRH33HNSM1KPB1Y","seen":"f218f9e1752230c7"}]}
  ],
  "edges": [
    {"id":"nady0gg3nff","fromNode":"nxmcd2687tw","fromSide":"bottom","toNode":"ngze95bs4bz","toSide":"top","toEnd":"arrow"},
    {"id":"nbt8zyszxfk","fromNode":"ngbhh52p8ht","fromSide":"bottom","toNode":"nxmcd2687tw","toSide":"top","toEnd":"arrow"},
    {"id":"nh1zasbnb1x","fromNode":"nwys0161j53","fromSide":"bottom","toNode":"ngbhh52p8ht","toSide":"top","toEnd":"arrow"},
    {"id":"nvb59mz60yf","fromNode":"ngze95bs4bz","fromSide":"bottom","toNode":"nmr89sqje8g","toSide":"top","toEnd":"arrow","label":"yes"},
    {"id":"nzyjtab3q52","fromNode":"ngze95bs4bz","fromSide":"right","toNode":"ntxbpesweyg","toSide":"top","toEnd":"arrow","label":"no"}
  ],
  "ink": []
}
```

<!-- block 01M8AXDCRZ5E9JQVR8Q7HDTQWZ -->

## Steps 8–11: on the Quest

```canvas
{
  "id": "01M8AXDCRZ0F1TWZZYF3VEYJRP",
  "title": "A frame to the headset, steps 8–11",
  "nodes": [
    {"id":"n1wzqg820ef","type":"text","x":0,"y":0,"width":216,"height":80,"text":"8 · Decode messages, hand the frame on","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4VCHVFFTDCPPA2AZ57","seen":"a52c2b73df71f219"}]},
    {"id":"n3h14qwn2am","type":"text","x":0,"y":120,"width":216,"height":80,"text":"9 · Keep its pose by frame index; submit","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZYV9DCHHEYH07ZZ4BCD","seen":"857294cf6895ce0a"}]},
    {"id":"n7b7evg7zv0","type":"text","x":0,"y":240,"width":216,"height":96,"text":"Decoder backlog over 8?","shape":"decision"},
    {"id":"nkpwjq6gnt7","type":"text","x":264,"y":248,"width":216,"height":80,"text":"Yes: drop it, ask the Mac for a keyframe","shape":"terminal","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632S4GRAPRVRF0XPY5PKGB","seen":"bae9519b55bae334"},{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QZ8NFR65FATSY9D9ENM","seen":"c13d7c63115ed2dd"}]},
    {"id":"nv9dgvc0219","type":"text","x":0,"y":376,"width":216,"height":104,"text":"10 · MediaCodec decodes; a frame waits for a buffer","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632S4GRAPRVRF0XPY5PKGB","seen":"bae9519b55bae334"}]},
    {"id":"nsrw9qrg5jp","type":"text","x":0,"y":520,"width":216,"height":80,"text":"11 · Drawn with the pose sent with it","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZYV9DCHHEYH07ZZ4BCD","seen":"857294cf6895ce0a"}]}
  ],
  "edges": [
    {"id":"n1sewqmgp87","fromNode":"n7b7evg7zv0","fromSide":"right","toNode":"nkpwjq6gnt7","toSide":"left","toEnd":"arrow","label":"yes"},
    {"id":"n4gvmra7gn1","fromNode":"n3h14qwn2am","fromSide":"bottom","toNode":"n7b7evg7zv0","toSide":"top","toEnd":"arrow"},
    {"id":"n7r71tct9jt","fromNode":"n1wzqg820ef","fromSide":"bottom","toNode":"n3h14qwn2am","toSide":"top","toEnd":"arrow"},
    {"id":"nd5dww4vp46","fromNode":"n7b7evg7zv0","fromSide":"bottom","toNode":"nv9dgvc0219","toSide":"top","toEnd":"arrow","label":"no"},
    {"id":"nnnc5gtm8ev","fromNode":"nv9dgvc0219","fromSide":"bottom","toNode":"nsrw9qrg5jp","toSide":"top","toEnd":"arrow"}
  ],
  "ink": []
}
```

<!-- block 01M8AXDCRZFZ530AZR6JK47P6W -->

## Each step in the code

1. **Submit.** `xrEndFrame` ([runtime/src/session.rs#L496-L523](code:packages/rust/runtime/src/session.rs#L496-L523)) → `frame::submit` ([runtime/src/frame.rs#L208-L357](code:packages/rust/runtime/src/frame.rs#L208-L357)). Linked to openloopd and the stream the same size ([L231-L287](code:packages/rust/runtime/src/frame.rs#L231-L287))? If not linked, `needs_keyframe` and return; at a new size, `Streamer::new` and this frame is dropped.
2. **Keyframe.** A keyframe when the session's `keyframe_requests` changed, or `needs_keyframe` ([L289-L307](code:packages/rust/runtime/src/frame.rs#L289-L307)). With none of the 6 compositor slots free: `dropped_before_encode` and `needs_keyframe` ([L347-L355](code:packages/rust/runtime/src/frame.rs#L347-L355)).
3. **Compose.** `Compositor::compose` ([stream/src/compositor.rs#L455-L507](code:packages/rust/stream/src/compositor.rs#L455-L507)): Lanczos to side-by-side 4:2:0 on the app's command queue.
4. **Encode.** `Encoder::encode` ([stream/src/encoder.rs#L253-L282](code:packages/rust/stream/src/encoder.rs#L253-L282)), HEVC with `ForceKeyFrame` when asked → `output` ([L292-L316](code:packages/rust/stream/src/encoder.rs#L292-L316)), Annex-B. No room in the access-unit ring (`push_access_unit`, [runtime/src/link.rs#L460-L477](code:packages/rust/runtime/src/link.rs#L460-L477)): `lost_after_encode` and `needs_keyframe` ([frame.rs#L123](code:packages/rust/runtime/src/frame.rs#L123-L123)).
5. **Forward.** openloopd's `forward` ([openloopd/src/session.rs#L306-L400](code:apps/openloopd/src/session.rs#L306-L400)) wakes on `openloopd_bell` and pops the unit, then `stage.rs`'s `forward` ([L74-L130](code:apps/openloopd/src/stage.rs#L74-L130)). Background, NoHeadset or Stale (over 500 ms late): `needs_keyframe`, and Stale asks the app for one (`ask_for_keyframe`, [session.rs#L402-L409](code:apps/openloopd/src/session.rs#L402-L409)). AwaitingKeyframe: dropped until one comes.
6. **Send.** `start_stream` (`ServerHello`) if the stream is new; the display time is mapped with `clock.to_client`; `Headset::send_video` ([stream/src/headset.rs#L254-L257](code:packages/rust/stream/src/headset.rs#L254-L257)).
7. **Wire.** `StreamLink::send_video` on the Video lane ([stream/src/link.rs#L457-L461](code:packages/rust/stream/src/link.rs#L457-L461)), one TCP stream to port 47800. The Quest's `connect` ([quest/src/net.rs#L239-L271](code:apps/quest/src/net.rs#L239-L271)) takes a ready USB-network stream, or `usbnet::dial` ([usbnet.rs#L460-L484](code:apps/quest/src/usbnet.rs#L460-L484)): the Mac listens on its link-local address (`NcmTransport::accept`, [stream/src/link.rs#L283-L316](code:packages/rust/stream/src/link.rs#L283-L316)). Otherwise TCP to 127.0.0.1:47800, the tunnel openloopd's adb keeper keeps ([openloopd/src/adb.rs#run](code:apps/openloopd/src/adb.rs#L210-L229)).
8. **Serve.** [quest/src/net.rs#serve](code:apps/quest/src/net.rs#L318-L451) decodes messages and hands each `VideoFrame` to the render thread.
9. **Pump.** `Headset::pump_network` ([quest/src/headset.rs#L479-L539](code:apps/quest/src/headset.rs#L479-L539)) keeps `(views, display_time)` by frame index, then `Decoder::submit` ([decoder.rs#L83-L89](code:apps/quest/src/decoder.rs#L83-L89)). With a decoder backlog over 8 ([decoder.rs#run](code:apps/quest/src/decoder.rs#L122-L198)) it drops the backlog, sets `needs_keyframe`, and sends a `KeyframeRequest` to the Mac ([headset.rs#L532-L538](code:apps/quest/src/headset.rs#L532-L538)).
10. **Decode.** MediaCodec HEVC, low latency, into an `AImageReader`; with no free input buffer the frame waits.
11. **Draw.** `Headset::frame` ([quest/src/headset.rs#L590-L740](code:apps/quest/src/headset.rs#L590-L740)): `latest_video` ([L574-L588](code:apps/quest/src/headset.rs#L574-L588)), `Renderer::eye` ([render.rs#L115-L140](code:apps/quest/src/render.rs#L115-L140)), a projection layer with the pose sent with the frame, and `frame_stream.end`.
