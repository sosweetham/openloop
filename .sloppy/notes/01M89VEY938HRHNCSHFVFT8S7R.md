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
updated: 2026-11-25T17:18:40.932Z
---

<!-- block 01M89VEY94BZMSR814TB90QSD8 -->

```canvas
{
  "id": "01M89VEY8BPVXPV04BSV41FKFT",
  "nodes": [
    {"id":"nqeer10jcf5","type":"group","x":0,"y":1928,"width":288,"height":312,"label":"Read back by the app's next frames"},
    {"id":"nj7e01wxv2e","type":"group","x":128,"y":1544,"width":568,"height":312,"label":"openloop-stream threads openloop-link and openloop-ping"},
    {"id":"nx80dqh3em8","type":"group","x":168,"y":1160,"width":568,"height":312,"label":"openloopd thread openloopd-session-<id>: session.rs forward L306-L400"},
    {"id":"npg1ka7je27","type":"group","x":168,"y":776,"width":288,"height":312,"label":"Shared memory (openloop-ipc)"},
    {"id":"nhfgec48hy1","type":"group","x":32,"y":384,"width":328,"height":312,"label":"Metal completion and VideoToolbox threads (still the app's process)"},
    {"id":"ndr6ykagb5q","type":"group","x":72,"y":0,"width":288,"height":312,"label":"The app's thread: runtime/src/frame.rs submit L208-L357, from xrEndFrame (session.rs L496-L523)"},
    {"id":"ny8m9w68nk4","type":"file","x":392,"y":1928,"width":240,"height":88,"file":"notes/01M8626J4VCHVFFTDCPPA2AZ57.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4VCHVFFTDCPPA2AZ57","seen":"a52c2b73df71f219"},
    {"id":"nk7ar9p878d","type":"file","x":96,"y":48,"width":240,"height":88,"file":"notes/01M8626J5CHG9GZJP23Q03YMXT.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT","seen":"1b3f1a3a5da8200e"},
    {"id":"ntc17g68v17","type":"file","x":96,"y":200,"width":240,"height":88,"file":"notes/01M8906ZVWZ13V9JGXE14D36Z5.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZVWZ13V9JGXE14D36Z5","seen":"294f6dbb53194051"},
    {"id":"nxq9p0a5tqg","type":"file","x":96,"y":432,"width":240,"height":88,"file":"notes/01M8906ZXCECZMKS4828XN1QZH.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZXCECZMKS4828XN1QZH","seen":"a2abfbc212704afb"},
    {"id":"ndwx59pttfa","type":"file","x":56,"y":584,"width":240,"height":88,"file":"notes/01M863KXZR4QEPJXB68F0AN02S.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M863KXZR4QEPJXB68F0AN02S","seen":"8055b9fdf8824713"},
    {"id":"nac70cyggny","type":"file","x":192,"y":824,"width":240,"height":88,"file":"notes/01M8632QWPX60A4CCEG15YSNKP.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QWPX60A4CCEG15YSNKP","seen":"f90b93722dd3bce4"},
    {"id":"nybkqdfje0r","type":"file","x":192,"y":976,"width":240,"height":88,"file":"notes/01M8632QXFH6WV5YYZV2C38M5S.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QXFH6WV5YYZV2C38M5S","seen":"1645024d0141006f"},
    {"id":"nwj56s9ban2","type":"file","x":192,"y":1208,"width":240,"height":88,"file":"notes/01M8903R4479X50CVGH7VN917T.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R4479X50CVGH7VN917T","seen":"1e30c2fda5af9e0c"},
    {"id":"n7x5d8mwras","type":"file","x":432,"y":1360,"width":240,"height":88,"file":"notes/01M8903R5HRJGK3243QENF0DY3.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R5HRJGK3243QENF0DY3","seen":"769c9d8ba552b263"},
    {"id":"n8c14hh5bxe","type":"file","x":472,"y":1208,"width":240,"height":88,"file":"notes/01M8632QZ8NFR65FATSY9D9ENM.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QZ8NFR65FATSY9D9ENM","seen":"c13d7c63115ed2dd"},
    {"id":"n5spgv5awt7","type":"file","x":432,"y":1592,"width":240,"height":88,"file":"notes/01M8626J5DJNP0THS5DW2SSBWN.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5DJNP0THS5DW2SSBWN","seen":"1cbd7acf80c3dfce"},
    {"id":"nm5pmv57w9n","type":"file","x":432,"y":1744,"width":240,"height":88,"file":"notes/01M8634NQ2FMB73SBQW941Y4S3.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8634NQ2FMB73SBQW941Y4S3","seen":"87f4283545567028"},
    {"id":"n2tvyefgffp","type":"file","x":152,"y":1592,"width":240,"height":88,"file":"notes/01M8632RS63D24K5N3PKZRNQ26.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RS63D24K5N3PKZRNQ26","seen":"c2309da71807e15c"},
    {"id":"nympwqzanfj","type":"file","x":24,"y":1976,"width":240,"height":88,"file":"notes/01M8632QWB4A307CGG2NKVQDHR.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QWB4A307CGG2NKVQDHR","seen":"4a98a3dbbfb1f709"},
    {"id":"nkkd0xbyz2v","type":"file","x":24,"y":2128,"width":240,"height":88,"file":"notes/01M8632QTZ9S4D1W0571C5DPQF.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QTZ9S4D1W0571C5DPQF","seen":"b31ff9c439413241"}
  ],
  "edges": [
    {"id":"n0p96r5t3pa","fromNode":"n8c14hh5bxe","fromSide":"bottom","toNode":"n7x5d8mwras","toSide":"top","toEnd":"arrow","label":"only the session in front"},
    {"id":"n182b03rtx4","fromNode":"n7x5d8mwras","fromSide":"bottom","toNode":"n5spgv5awt7","toSide":"top","toEnd":"arrow","label":"7 · start_stream (ServerHello), send_video (headset.rs L254-L276)"},
    {"id":"n1nvrn46j93","fromNode":"ny8m9w68nk4","fromSide":"left","toNode":"n2tvyefgffp","toSide":"right","toEnd":"arrow","label":"ClientStats, once a second"},
    {"id":"n2bw73zqkzc","fromNode":"nxq9p0a5tqg","fromSide":"bottom","toNode":"ndwx59pttfa","toSide":"top","toEnd":"arrow","label":"3 · output L292-L316 → compose / encode histograms"},
    {"id":"n2g97bysqwq","fromNode":"nac70cyggny","fromSide":"bottom","toNode":"nybkqdfje0r","toSide":"top","toEnd":"arrow","label":"rings openloopd_bell"},
    {"id":"n55n6qpw2vx","fromNode":"n5spgv5awt7","fromSide":"bottom","toNode":"nm5pmv57w9n","toSide":"top","toEnd":"arrow","label":"8 · StreamLink write on the Video lane (link.rs L457-L461)"},
    {"id":"n98h8pyrex7","fromNode":"nwj56s9ban2","fromSide":"bottom","toNode":"n7x5d8mwras","toSide":"top","toEnd":"arrow","label":"6 · Stage::forward, stage.rs L74-L130"},
    {"id":"n9f3hw49rtw","fromNode":"n2tvyefgffp","fromSide":"bottom","toNode":"nympwqzanfj","toSide":"top","toEnd":"arrow","label":"9 · DisplayLatency::observe (latency.rs L41-L55) → publish_timing"},
    {"id":"nawjvrenbtq","fromNode":"ntc17g68v17","fromSide":"bottom","toNode":"nxq9p0a5tqg","toSide":"top","toEnd":"arrow","label":"2 · done → encode(…, keyframe), encoder.rs L253-L282"},
    {"id":"neyrd614b5d","fromNode":"nk7ar9p878d","fromSide":"bottom","toNode":"ntc17g68v17","toSide":"top","toEnd":"arrow","label":"1 · compose(queue, eyes), compositor.rs L455-L507"},
    {"id":"ng7kzcf95ek","fromNode":"nm5pmv57w9n","fromSide":"bottom","toNode":"ny8m9w68nk4","toSide":"top","toEnd":"arrow","label":"TCP :47800"},
    {"id":"nmv7hpf66y3","fromNode":"nxq9p0a5tqg","fromSide":"right","toNode":"nac70cyggny","toSide":"top","toEnd":"arrow","label":"4 · Sink::send L172-L203 → push_access_unit (link.rs L460-L477)"},
    {"id":"nnmdvqyd0g0","fromNode":"nympwqzanfj","fromSide":"bottom","toNode":"nkkd0xbyz2v","toSide":"top","toEnd":"arrow","label":"10 · latency_ns → predictedDisplayTime (xr_wait_frame session.rs L412-L464)"},
    {"id":"nr5ksz2kamp","fromNode":"nwj56s9ban2","fromSide":"left","toNode":"nympwqzanfj","toSide":"top","toEnd":"arrow","label":"request_keyframe L211-L215 → keyframe_requests (frame.rs L300-L307)","stroke":"dashed"},
    {"id":"nrx8enqt8k5","fromNode":"nybkqdfje0r","fromSide":"bottom","toNode":"nwj56s9ban2","toSide":"top","toEnd":"arrow","label":"5 · wakes the forwarder; pop_into"}
  ],
  "ink": []
}
```
