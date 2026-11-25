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
updated: 2026-11-25T17:18:41.027Z
---

<!-- block 01M89VEYC3D8C2291K7Y00WCX1 -->

```canvas
{
  "id": "01M89VEYBM9ZS9BQGHQFPT6BAE",
  "nodes": [
    {"id":"nyxv7b3mr3p","type":"group","x":0,"y":0,"width":568,"height":560,"label":"Haptics out"},
    {"id":"n3sxvmpnnpa","type":"group","x":784,"y":1424,"width":1128,"height":744,"label":"Shared memory → the runtime in the app's process"},
    {"id":"n86gr12y23d","type":"group","x":600,"y":632,"width":1128,"height":720,"label":"openloopd: thread openloop-link (stream/src/headset.rs) and the hub"},
    {"id":"nv5fdpd7bzc","type":"group","x":608,"y":8,"width":904,"height":544,"label":"The Quest client: apps/quest/src/headset.rs"},
    {"id":"nx56hd3gkgn","type":"file","x":960,"y":64,"width":240,"height":88,"file":"notes/01M8906ZYV9DCHHEYH07ZZ4BCD.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZYV9DCHHEYH07ZZ4BCD","seen":"857294cf6895ce0a"},
    {"id":"ny8m9w68nk4","type":"file","x":1240,"y":64,"width":240,"height":88,"file":"notes/01M8626J4VCHVFFTDCPPA2AZ57.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4VCHVFFTDCPPA2AZ57","seen":"a52c2b73df71f219"},
    {"id":"nyeyfh2ea6j","type":"text","x":680,"y":56,"width":240,"height":104,"text":"1 · Headset::frame → send_tracking L772-L836: head and eye views located at the frame's time","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZYV9DCHHEYH07ZZ4BCD","seen":"857294cf6895ce0a"}]},
    {"id":"nq16j453npw","type":"text","x":640,"y":224,"width":320,"height":96,"text":"Head and eye poses valid?","shape":"decision"},
    {"id":"ngnz9f9kjd7","type":"text","x":632,"y":384,"width":232,"height":64,"text":"Sample skipped this frame","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZYV9DCHHEYH07ZZ4BCD","seen":"857294cf6895ce0a"}]},
    {"id":"n529pyk0hcx","type":"text","x":904,"y":384,"width":240,"height":144,"text":"2 · Input::sample L937-L980 reads the controllers; Message::Tracking (kind 3) via Net::send (net.rs L200-L202)","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZYV9DCHHEYH07ZZ4BCD","seen":"857294cf6895ce0a"},{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5B0G7E9FWMHTXAB2XR","seen":"9d1d53333cc654e7"}]},
    {"id":"n5spgv5awt7","type":"file","x":1464,"y":680,"width":240,"height":88,"file":"notes/01M8626J5DJNP0THS5DW2SSBWN.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5DJNP0THS5DW2SSBWN","seen":"1cbd7acf80c3dfce"},
    {"id":"n2w2rar10pv","type":"file","x":1184,"y":680,"width":240,"height":88,"file":"notes/01M8632RRJFHT3VCMFNGRWK9NZ.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RRJFHT3VCMFNGRWK9NZ","seen":"7402a1f588c619da"},
    {"id":"nwj56s9ban2","type":"file","x":624,"y":680,"width":240,"height":88,"file":"notes/01M8903R4479X50CVGH7VN917T.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R4479X50CVGH7VN917T","seen":"1e30c2fda5af9e0c"},
    {"id":"nhp224j6x13","type":"text","x":904,"y":688,"width":240,"height":64,"text":"3 · Headset::handle L359-L431","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5DJNP0THS5DW2SSBWN","seen":"1cbd7acf80c3dfce"}]},
    {"id":"nm492exmedr","type":"text","x":864,"y":832,"width":320,"height":96,"text":"tracking_is_sane? (L443-L449)","shape":"decision"},
    {"id":"n9a1p67nej9","type":"text","x":888,"y":992,"width":160,"height":64,"text":"Dropped","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5DJNP0THS5DW2SSBWN","seen":"1cbd7acf80c3dfce"}]},
    {"id":"na8dvs02ycq","type":"text","x":1088,"y":992,"width":240,"height":128,"text":"4 · Sample time → Mac clock with ClockSync::to_mac (time.rs L55-L57) once synced; Change::Tracking","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RRJFHT3VCMFNGRWK9NZ","seen":"7402a1f588c619da"}]},
    {"id":"n4z8tvtwn8k","type":"text","x":1088,"y":1184,"width":240,"height":144,"text":"5 · Hub::changed (daemon.rs L199-L259) → Session::reflect L170-L208 → publish_tracking L248-L252 (shared.rs tracking_sample L47-L73)","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R4479X50CVGH7VN917T","seen":"1e30c2fda5af9e0c"}]},
    {"id":"nympwqzanfj","type":"file","x":1648,"y":1496,"width":240,"height":88,"file":"notes/01M8632QWB4A307CGG2NKVQDHR.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QWB4A307CGG2NKVQDHR","seen":"4a98a3dbbfb1f709"},
    {"id":"nk7ar9p878d","type":"file","x":1368,"y":1496,"width":240,"height":88,"file":"notes/01M8626J5CHG9GZJP23Q03YMXT.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT","seen":"1b3f1a3a5da8200e"},
    {"id":"n69vqcj2he7","type":"file","x":808,"y":1496,"width":240,"height":88,"file":"notes/01M8632QS5FB45PBS1R3NKD3PH.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QS5FB45PBS1R3NKD3PH","seen":"4a967ead29ae9a90"},
    {"id":"njs8bstnr9x","type":"text","x":1088,"y":1472,"width":240,"height":144,"text":"6 · OpenLoopdSession::tracked (link.rs L434-L439): tracking.latest() → shared::tracked L76-L109, extrapolated","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QWB4A307CGG2NKVQDHR","seen":"4a98a3dbbfb1f709"},{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT","seen":"1b3f1a3a5da8200e"}]},
    {"id":"n005akgzfdk","type":"text","x":1088,"y":1680,"width":240,"height":88,"text":"7 · xrLocateViews (space.rs L329-L369), xrLocateSpace (L231-L272)","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT","seen":"1b3f1a3a5da8200e"}]},
    {"id":"nbwf5hccwkf","type":"text","x":1048,"y":1832,"width":320,"height":160,"text":"Session FOCUSED? (xrSyncActions, actions.rs L425-L459)","shape":"decision"},
    {"id":"njbygpfnh5k","type":"text","x":1040,"y":2056,"width":240,"height":64,"text":"XR_SESSION_NOT_FOCUSED: controllers are not read","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QS5FB45PBS1R3NKD3PH","seen":"4a967ead29ae9a90"}]},
    {"id":"nn3x69aw04r","type":"text","x":1320,"y":2056,"width":240,"height":88,"text":"8 · Controller poses and buttons reach the app's actions","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QS5FB45PBS1R3NKD3PH","seen":"4a967ead29ae9a90"}]},
    {"id":"n7x5d8mwras","type":"file","x":24,"y":72,"width":240,"height":88,"file":"notes/01M8903R5HRJGK3243QENF0DY3.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R5HRJGK3243QENF0DY3","seen":"769c9d8ba552b263"},
    {"id":"nz0pr4azen8","type":"text","x":304,"y":48,"width":240,"height":128,"text":"xrApplyHapticFeedback (actions.rs L711-L739) → SessionLink::haptic (link.rs L362-L374): Event in the to_openloopd ring","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QS5FB45PBS1R3NKD3PH","seen":"4a967ead29ae9a90"},{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QWPX60A4CCEG15YSNKP","seen":"f90b93722dd3bce4"}]},
    {"id":"n8q8h522w61","type":"text","x":304,"y":240,"width":240,"height":144,"text":"Forwarder haptic (session.rs L411-L435) → Stage::haptic (stage.rs L198-L200, session in front only) → Haptics (kind 8)","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R4479X50CVGH7VN917T","seen":"1e30c2fda5af9e0c"},{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R5HRJGK3243QENF0DY3","seen":"769c9d8ba552b263"}]},
    {"id":"ngjqbcrxcvz","type":"text","x":304,"y":448,"width":240,"height":88,"text":"Quest pump_network → Input::haptics (headset.rs L982-L998)","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZYV9DCHHEYH07ZZ4BCD","seen":"857294cf6895ce0a"}]}
  ],
  "edges": [
    {"id":"n16bjrvv7ge","fromNode":"nz0pr4azen8","fromSide":"bottom","toNode":"n8q8h522w61","toSide":"top","toEnd":"arrow"},
    {"id":"n3sfeefg6e8","fromNode":"n4z8tvtwn8k","fromSide":"bottom","toNode":"njs8bstnr9x","toSide":"top","toEnd":"arrow","label":"Snapshots publish"},
    {"id":"n4c6zp7j3fk","fromNode":"n8q8h522w61","fromSide":"bottom","toNode":"ngjqbcrxcvz","toSide":"top","toEnd":"arrow"},
    {"id":"n4n5d5bx6a3","fromNode":"nbwf5hccwkf","fromSide":"bottom","toNode":"njbygpfnh5k","toSide":"top","toEnd":"arrow","label":"no"},
    {"id":"n5hn9a1qxn7","fromNode":"nbwf5hccwkf","fromSide":"bottom","toNode":"nn3x69aw04r","toSide":"top","toEnd":"arrow","label":"yes"},
    {"id":"nbs1wxtvyjz","fromNode":"na8dvs02ycq","fromSide":"bottom","toNode":"n4z8tvtwn8k","toSide":"top","toEnd":"arrow"},
    {"id":"ncsqp0mmxz1","fromNode":"nm492exmedr","fromSide":"bottom","toNode":"n9a1p67nej9","toSide":"top","toEnd":"arrow","label":"no"},
    {"id":"nctjtwb6h6s","fromNode":"nhp224j6x13","fromSide":"bottom","toNode":"nm492exmedr","toSide":"top","toEnd":"arrow"},
    {"id":"ndeqj9byz0h","fromNode":"njs8bstnr9x","fromSide":"bottom","toNode":"n005akgzfdk","toSide":"top","toEnd":"arrow"},
    {"id":"nje7d4kc7ht","fromNode":"n005akgzfdk","fromSide":"bottom","toNode":"nbwf5hccwkf","toSide":"top","toEnd":"arrow"},
    {"id":"njfemt9bzq8","fromNode":"nm492exmedr","fromSide":"bottom","toNode":"na8dvs02ycq","toSide":"top","toEnd":"arrow","label":"yes"},
    {"id":"nv25ptxqewj","fromNode":"n529pyk0hcx","fromSide":"bottom","toNode":"nhp224j6x13","toSide":"top","toEnd":"arrow","label":"Tracking over TCP"},
    {"id":"nvas3kp7t7g","fromNode":"nyeyfh2ea6j","fromSide":"bottom","toNode":"nq16j453npw","toSide":"top","toEnd":"arrow"},
    {"id":"nyvmk3yey49","fromNode":"nq16j453npw","fromSide":"bottom","toNode":"n529pyk0hcx","toSide":"top","toEnd":"arrow","label":"yes"},
    {"id":"nz13v0985rh","fromNode":"nq16j453npw","fromSide":"bottom","toNode":"ngnz9f9kjd7","toSide":"top","toEnd":"arrow","label":"no"}
  ],
  "ink": []
}
```
