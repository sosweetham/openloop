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
updated: 2026-11-25T17:18:40.983Z
---

<!-- block 01M89VEYAQD2KV6Z7262RMKMGC -->

```canvas
{
  "id": "01M89VEYA1FT7KV1WKBJY4BT34",
  "nodes": [
    {"id":"nrn7w6ycs03","type":"group","x":344,"y":3168,"width":1128,"height":976,"label":"The Quest client"},
    {"id":"nrkkzy7tptz","type":"group","x":80,"y":2400,"width":1408,"height":696,"label":"Transport: one TCP stream to port 47800"},
    {"id":"n44z6rdcw3p","type":"group","x":248,"y":1544,"width":848,"height":776,"label":"openloopd: session.rs forward L306-L400 → stage.rs forward L74-L130"},
    {"id":"n23kka3ngzr","type":"group","x":0,"y":0,"width":1128,"height":1472,"label":"The app's process: runtime/src/frame.rs"},
    {"id":"nk7ar9p878d","type":"file","x":584,"y":48,"width":240,"height":88,"file":"notes/01M8626J5CHG9GZJP23Q03YMXT.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT","seen":"1b3f1a3a5da8200e"},
    {"id":"ntc17g68v17","type":"file","x":24,"y":48,"width":240,"height":88,"file":"notes/01M8906ZVWZ13V9JGXE14D36Z5.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZVWZ13V9JGXE14D36Z5","seen":"294f6dbb53194051"},
    {"id":"nxq9p0a5tqg","type":"file","x":864,"y":48,"width":240,"height":88,"file":"notes/01M8906ZXCECZMKS4828XN1QZH.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZXCECZMKS4828XN1QZH","seen":"a2abfbc212704afb"},
    {"id":"nvz8hrnxgcq","type":"text","x":304,"y":48,"width":240,"height":88,"text":"1 · xrEndFrame (session.rs L496-L523) → frame::submit L208-L357","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT","seen":"1b3f1a3a5da8200e"}]},
    {"id":"n88qx6p53y6","type":"text","x":264,"y":200,"width":320,"height":160,"text":"Linked to openloopd and the stream the same size? (L231-L287)","shape":"decision"},
    {"id":"n9xje6qntze","type":"text","x":248,"y":424,"width":240,"height":104,"text":"Not linked: needs_keyframe, return. New size: Streamer::new, this frame dropped","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT","seen":"1b3f1a3a5da8200e"}]},
    {"id":"nbe93qz3ghz","type":"text","x":528,"y":424,"width":240,"height":128,"text":"2 · keyframe = the session's keyframe_requests changed, or needs_keyframe (L289-L307)","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT","seen":"1b3f1a3a5da8200e"},{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QZ8NFR65FATSY9D9ENM","seen":"c13d7c63115ed2dd"}]},
    {"id":"nh8tgbvbdzp","type":"text","x":488,"y":616,"width":320,"height":96,"text":"A free compositor slot? (6 slots)","shape":"decision"},
    {"id":"nka8p9wsjha","type":"text","x":760,"y":776,"width":240,"height":64,"text":"dropped_before_encode, needs_keyframe (L347-L355)","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M863KXZR4QEPJXB68F0AN02S","seen":"8055b9fdf8824713"}]},
    {"id":"nvakk7ex6n6","type":"text","x":480,"y":776,"width":240,"height":104,"text":"3 · Compositor::compose L455-L507: Lanczos to side-by-side 4:2:0 on the app's command queue","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZVWZ13V9JGXE14D36Z5","seen":"294f6dbb53194051"},{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RWH11X0VA8BQNH450YD","seen":"38aa11359f71328c"}]},
    {"id":"njnvk34c3zb","type":"text","x":480,"y":944,"width":240,"height":128,"text":"4 · Encoder::encode L253-L282 (HEVC, ForceKeyFrame when asked) → output L292-L316, Annex-B","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZXCECZMKS4828XN1QZH","seen":"a2abfbc212704afb"},{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RXBMKN37ECWR68HEXBH","seen":"9d789a042014fbc6"}]},
    {"id":"nnqn9x8gft4","type":"text","x":440,"y":1136,"width":320,"height":160,"text":"Room in the access-unit ring? (push_access_unit link.rs L460-L477)","shape":"decision"},
    {"id":"n4zejatzgqw","type":"text","x":424,"y":1360,"width":240,"height":88,"text":"lost_after_encode, needs_keyframe (frame.rs L123)","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M863KXZR4QEPJXB68F0AN02S","seen":"8055b9fdf8824713"}]},
    {"id":"nwj56s9ban2","type":"file","x":832,"y":1592,"width":240,"height":88,"file":"notes/01M8903R4479X50CVGH7VN917T.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R4479X50CVGH7VN917T","seen":"1e30c2fda5af9e0c"},
    {"id":"n7x5d8mwras","type":"file","x":272,"y":1592,"width":240,"height":88,"file":"notes/01M8903R5HRJGK3243QENF0DY3.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R5HRJGK3243QENF0DY3","seen":"769c9d8ba552b263"},
    {"id":"njmkq1ahz7a","type":"text","x":552,"y":1592,"width":240,"height":88,"text":"5 · Forwarder wakes on openloopd_bell, pop_into the unit","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R4479X50CVGH7VN917T","seen":"1e30c2fda5af9e0c"},{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QWPX60A4CCEG15YSNKP","seen":"f90b93722dd3bce4"}]},
    {"id":"nsxe4qdhswb","type":"text","x":512,"y":1744,"width":320,"height":120,"text":"In front, headset ready, under 500 ms late?","shape":"decision"},
    {"id":"nxerd47g28y","type":"text","x":288,"y":1928,"width":240,"height":128,"text":"Background / NoHeadset / Stale: needs_keyframe; Stale asks the app for one (ask_for_keyframe L402-L409)","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R4479X50CVGH7VN917T","seen":"1e30c2fda5af9e0c"},{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R5HRJGK3243QENF0DY3","seen":"769c9d8ba552b263"}]},
    {"id":"n5fa6snhm5z","type":"text","x":568,"y":1928,"width":320,"height":160,"text":"Stream announced and no keyframe owed, or this unit a keyframe?","shape":"decision"},
    {"id":"n3jv25zmqwh","type":"text","x":384,"y":2152,"width":240,"height":64,"text":"AwaitingKeyframe: dropped until one comes","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R5HRJGK3243QENF0DY3","seen":"769c9d8ba552b263"},{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QZ8NFR65FATSY9D9ENM","seen":"c13d7c63115ed2dd"}]},
    {"id":"n5ecv4w4k56","type":"text","x":664,"y":2152,"width":240,"height":144,"text":"6 · start_stream (ServerHello) if new; display time mapped with clock.to_client; Headset::send_video (headset.rs L254-L257)","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R5HRJGK3243QENF0DY3","seen":"769c9d8ba552b263"},{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5DJNP0THS5DW2SSBWN","seen":"1cbd7acf80c3dfce"}]},
    {"id":"n2dmtbtydr4","type":"file","x":104,"y":2464,"width":240,"height":88,"file":"notes/01M8632R0ZMSR38XBDZNN3Z2M1.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R0ZMSR38XBDZNN3Z2M1","seen":"5b873c4cb78ad0f0"},
    {"id":"n732m0rz7xz","type":"file","x":384,"y":2464,"width":240,"height":88,"file":"notes/01M8634NRE9S5H1242T5NGZG1Q.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8634NRE9S5H1242T5NGZG1Q","seen":"7c01d16be0038926"},
    {"id":"nxvxej9aby7","type":"file","x":944,"y":2464,"width":240,"height":88,"file":"notes/01M8903RB3SKRH33HNSM1KPB1Y.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903RB3SKRH33HNSM1KPB1Y","seen":"f218f9e1752230c7"},
    {"id":"nnm3gh3xew5","type":"file","x":1224,"y":2464,"width":240,"height":88,"file":"notes/01M8903RCJFJV261PRSWEBYR6F.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903RCJFJV261PRSWEBYR6F","seen":"479171032fb8105e"},
    {"id":"n3k86zvdrn8","type":"text","x":664,"y":2448,"width":240,"height":128,"text":"7 · StreamLink::send_video, Video lane (stream/src/link.rs L457-L461)","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R0ZMSR38XBDZNN3Z2M1","seen":"5b873c4cb78ad0f0"},{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8634NQ2FMB73SBQW941Y4S3","seen":"87f4283545567028"}]},
    {"id":"n9gxyjazfkr","type":"text","x":624,"y":2640,"width":320,"height":240,"text":"Quest net.rs connect L239-L271: a ready USB-network stream, or usbnet::dial (usbnet.rs L460-L484) succeeds?","shape":"decision"},
    {"id":"nv9qtswr1vz","type":"text","x":888,"y":2944,"width":240,"height":128,"text":"USB networking (CDC-NCM): Mac listens on its link-local address (NcmTransport::accept link.rs L283-L316)","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903RCJFJV261PRSWEBYR6F","seen":"479171032fb8105e"},{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R2AVSD2GV3SJ1PKAEJ3","seen":"49505e140ef30ef7"}]},
    {"id":"n1g5gap5kxt","type":"text","x":608,"y":2944,"width":240,"height":128,"text":"adb fallback: TCP to 127.0.0.1:47800, the tunnel openloopd's adb Keeper keeps (adb.rs run L210-L229)","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903RB3SKRH33HNSM1KPB1Y","seen":"f218f9e1752230c7"}]},
    {"id":"ny8m9w68nk4","type":"file","x":1208,"y":3224,"width":240,"height":88,"file":"notes/01M8626J4VCHVFFTDCPPA2AZ57.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4VCHVFFTDCPPA2AZ57","seen":"a52c2b73df71f219"},
    {"id":"nx56hd3gkgn","type":"file","x":928,"y":3224,"width":240,"height":88,"file":"notes/01M8906ZYV9DCHHEYH07ZZ4BCD.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZYV9DCHHEYH07ZZ4BCD","seen":"857294cf6895ce0a"},
    {"id":"nwtv0hx8bpj","type":"file","x":368,"y":3224,"width":240,"height":88,"file":"notes/01M8632S4GRAPRVRF0XPY5PKGB.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632S4GRAPRVRF0XPY5PKGB","seen":"bae9519b55bae334"},
    {"id":"n97dr6q2gz8","type":"text","x":648,"y":3216,"width":240,"height":104,"text":"8 · net.rs serve L318-L451: decode messages, hand VideoFrame to the render thread","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4VCHVFFTDCPPA2AZ57","seen":"a52c2b73df71f219"}]},
    {"id":"nc3xxnxmz2e","type":"text","x":648,"y":3384,"width":240,"height":128,"text":"9 · Headset::pump_network L479-L539: keep (views, display_time) by frame index; Decoder::submit (decoder.rs L83-L89)","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZYV9DCHHEYH07ZZ4BCD","seen":"857294cf6895ce0a"}]},
    {"id":"n3xnbrp5xpf","type":"text","x":608,"y":3576,"width":320,"height":120,"text":"Decoder backlog over 8? (decoder.rs run L122-L198)","shape":"decision"},
    {"id":"n28g32d4vyk","type":"text","x":592,"y":3760,"width":240,"height":104,"text":"Drop the backlog, needs_keyframe → KeyframeRequest to the Mac (headset.rs L532-L538)","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632S4GRAPRVRF0XPY5PKGB","seen":"bae9519b55bae334"},{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QZ8NFR65FATSY9D9ENM","seen":"c13d7c63115ed2dd"}]},
    {"id":"n78xggz3qzc","type":"text","x":872,"y":3760,"width":240,"height":128,"text":"10 · MediaCodec HEVC low-latency into an AImageReader; no free input buffer → the frame waits","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632S4GRAPRVRF0XPY5PKGB","seen":"bae9519b55bae334"}]},
    {"id":"nn3ft3wshn7","type":"text","x":872,"y":3952,"width":240,"height":168,"text":"11 · Headset::frame L590-L740: latest_video L574-L588, Renderer::eye (render.rs L115-L140), projection layer with the pose sent with the frame, frame_stream.end","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZYV9DCHHEYH07ZZ4BCD","seen":"857294cf6895ce0a"}]}
  ],
  "edges": [
    {"id":"n0twszjcgts","fromNode":"nvz8hrnxgcq","fromSide":"bottom","toNode":"n88qx6p53y6","toSide":"top","toEnd":"arrow"},
    {"id":"n1apmzf3p6c","fromNode":"nc3xxnxmz2e","fromSide":"bottom","toNode":"n3xnbrp5xpf","toSide":"top","toEnd":"arrow"},
    {"id":"n2kajsqt6k4","fromNode":"nbe93qz3ghz","fromSide":"bottom","toNode":"nh8tgbvbdzp","toSide":"top","toEnd":"arrow"},
    {"id":"n333z89vqem","fromNode":"n88qx6p53y6","fromSide":"bottom","toNode":"n9xje6qntze","toSide":"top","toEnd":"arrow","label":"no"},
    {"id":"n33jxdjyv3t","fromNode":"njmkq1ahz7a","fromSide":"bottom","toNode":"nsxe4qdhswb","toSide":"top","toEnd":"arrow"},
    {"id":"n35wrdwg86c","fromNode":"n5fa6snhm5z","fromSide":"bottom","toNode":"n5ecv4w4k56","toSide":"top","toEnd":"arrow","label":"yes"},
    {"id":"n588mgxby2w","fromNode":"nh8tgbvbdzp","fromSide":"bottom","toNode":"nvakk7ex6n6","toSide":"top","toEnd":"arrow","label":"yes"},
    {"id":"n5k9np0bas9","fromNode":"n5ecv4w4k56","fromSide":"bottom","toNode":"n3k86zvdrn8","toSide":"top","toEnd":"arrow"},
    {"id":"n63hnr8ak9r","fromNode":"njnvk34c3zb","fromSide":"bottom","toNode":"nnqn9x8gft4","toSide":"top","toEnd":"arrow"},
    {"id":"n7cs2rgxz5z","fromNode":"n78xggz3qzc","fromSide":"bottom","toNode":"nn3ft3wshn7","toSide":"top","toEnd":"arrow"},
    {"id":"ncg50qrgsks","fromNode":"n3k86zvdrn8","fromSide":"bottom","toNode":"n9gxyjazfkr","toSide":"top","toEnd":"arrow"},
    {"id":"ndsdpsy4rte","fromNode":"n3xnbrp5xpf","fromSide":"bottom","toNode":"n78xggz3qzc","toSide":"top","toEnd":"arrow","label":"no"},
    {"id":"nea4qj1yc5y","fromNode":"n3xnbrp5xpf","fromSide":"bottom","toNode":"n28g32d4vyk","toSide":"top","toEnd":"arrow","label":"yes"},
    {"id":"nf0hzmw6fap","fromNode":"n9gxyjazfkr","fromSide":"bottom","toNode":"nv9qtswr1vz","toSide":"top","toEnd":"arrow","label":"yes"},
    {"id":"nh8qd4jsen3","fromNode":"n1g5gap5kxt","fromSide":"bottom","toNode":"n97dr6q2gz8","toSide":"top","toEnd":"arrow"},
    {"id":"nhh551vrsrn","fromNode":"nv9qtswr1vz","fromSide":"bottom","toNode":"n97dr6q2gz8","toSide":"top","toEnd":"arrow"},
    {"id":"nhpjnvcemyr","fromNode":"nsxe4qdhswb","fromSide":"bottom","toNode":"n5fa6snhm5z","toSide":"top","toEnd":"arrow","label":"yes"},
    {"id":"nknhgq8j69x","fromNode":"n5fa6snhm5z","fromSide":"bottom","toNode":"n3jv25zmqwh","toSide":"top","toEnd":"arrow","label":"no"},
    {"id":"nmc2h1pkbqw","fromNode":"nvakk7ex6n6","fromSide":"bottom","toNode":"njnvk34c3zb","toSide":"top","toEnd":"arrow"},
    {"id":"npd23evzwnz","fromNode":"n88qx6p53y6","fromSide":"bottom","toNode":"nbe93qz3ghz","toSide":"top","toEnd":"arrow","label":"yes"},
    {"id":"nr8tf8xzv9r","fromNode":"n9gxyjazfkr","fromSide":"bottom","toNode":"n1g5gap5kxt","toSide":"top","toEnd":"arrow","label":"no"},
    {"id":"nss1dt9nyzf","fromNode":"nsxe4qdhswb","fromSide":"bottom","toNode":"nxerd47g28y","toSide":"top","toEnd":"arrow","label":"no"},
    {"id":"nt82d6sdxr0","fromNode":"n97dr6q2gz8","fromSide":"bottom","toNode":"nc3xxnxmz2e","toSide":"top","toEnd":"arrow"},
    {"id":"nx7a8vtc411","fromNode":"nnqn9x8gft4","fromSide":"right","toNode":"njmkq1ahz7a","toSide":"right","toEnd":"arrow","label":"yes"},
    {"id":"nxznpg1gpz6","fromNode":"nh8tgbvbdzp","fromSide":"bottom","toNode":"nka8p9wsjha","toSide":"top","toEnd":"arrow","label":"no"},
    {"id":"ny9pfje0p53","fromNode":"nnqn9x8gft4","fromSide":"bottom","toNode":"n4zejatzgqw","toSide":"top","toEnd":"arrow","label":"no"}
  ],
  "ink": []
}
```
