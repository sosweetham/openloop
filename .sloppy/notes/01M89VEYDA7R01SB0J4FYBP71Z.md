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
updated: 2026-11-25T17:18:41.066Z
---

<!-- block 01M89VEYDAE4FT79Q9XQJECEQ2 -->

```canvas
{
  "id": "01M89VEYCWJRN7QQVFE79JVBQP",
  "nodes": [
    {"id":"nkcpnf4yjex","type":"group","x":744,"y":2032,"width":568,"height":568,"label":"Stopping"},
    {"id":"nw0cn1cdapz","type":"group","x":240,"y":1528,"width":848,"height":432,"label":"The launched app and the runtime"},
    {"id":"n2y01b72hrc","type":"group","x":520,"y":944,"width":1176,"height":512,"label":"App library: apps/openloopd/src/library.rs and launch.rs"},
    {"id":"nw10s2xr6kt","type":"group","x":0,"y":440,"width":848,"height":424,"label":"Control API: packages/rust/control and apps/openloopd/src/control.rs"},
    {"id":"nw5bsa5by6r","type":"group","x":0,"y":0,"width":848,"height":368,"label":"The desktop app"},
    {"id":"newk9mmw75m","type":"file","x":24,"y":56,"width":240,"height":88,"file":"notes/01M890702WTJZSN48GMY202PZN.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M890702WTJZSN48GMY202PZN","seen":"6bbdfc9be1bc6419"},
    {"id":"npam43gb5aj","type":"file","x":304,"y":56,"width":240,"height":88,"file":"notes/01M890701JE8RGZN3P1EDZ08YH.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M890701JE8RGZN3P1EDZ08YH","seen":"8d705a5299f40fa6"},
    {"id":"np7bf6pns66","type":"text","x":584,"y":48,"width":240,"height":104,"text":"1 · Library.svelte Launch (L242) → api.launchApp → invoke('launch_app') (api.ts L26)","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M890702WTJZSN48GMY202PZN","seen":"6bbdfc9be1bc6419"}]},
    {"id":"nspwyr07qej","type":"text","x":584,"y":216,"width":240,"height":128,"text":"2 · src-tauri control.rs launch_app L144-L146 → call_off_main L52-L56 (spawn_blocking) → call L34-L40","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M890701JE8RGZN3P1EDZ08YH","seen":"8d705a5299f40fa6"}]},
    {"id":"n03rvv6ny5p","type":"file","x":24,"y":520,"width":240,"height":88,"file":"notes/01M8626J50V8FH5WZNJ9A1FX21.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J50V8FH5WZNJ9A1FX21","seen":"23b642d8775308c4"},
    {"id":"nkrvhfjp31p","type":"file","x":304,"y":520,"width":240,"height":88,"file":"notes/01M8632R9E986YEVHSVS5E0KF9.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R9E986YEVHSVS5E0KF9","seen":"3fe73d4b49ae959d"},
    {"id":"nvpg7q4grjy","type":"text","x":584,"y":488,"width":240,"height":144,"text":"3 · call_at_with_timeout (control lib.rs L686-L699): one JSON line {\"request\":\"launch_app\",\"id\":…} on control.sock, one line back","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J50V8FH5WZNJ9A1FX21","seen":"23b642d8775308c4"}]},
    {"id":"ne7s6xsae2f","type":"text","x":584,"y":696,"width":240,"height":144,"text":"4 · openloopd-control-client thread: serve L724-L754 → Control::handle L190-L292 → Request::LaunchApp (L215-L219)","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J50V8FH5WZNJ9A1FX21","seen":"23b642d8775308c4"}]},
    {"id":"nxbamhk22q0","type":"file","x":864,"y":992,"width":240,"height":88,"file":"notes/01M8632RBH52FQE8SR3KKCFGZR.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RBH52FQE8SR3KKCFGZR","seen":"282cd40f0c0f87ee"},
    {"id":"njcdmp5gyz7","type":"file","x":1424,"y":992,"width":240,"height":88,"file":"notes/01M8632RE5TZJHTKP9XZN0EGAE.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RE5TZJHTKP9XZN0EGAE","seen":"376fb597eac4485d"},
    {"id":"nemqe6zbcbf","type":"file","x":1144,"y":992,"width":240,"height":88,"file":"notes/01M8632RETMZMQWGRYHA4RE2Y7.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RETMZMQWGRYHA4RE2Y7","seen":"a446802271df2c92"},
    {"id":"nm4kjcqew03","type":"text","x":584,"y":1000,"width":240,"height":64,"text":"5 · Library::launch L472-L522","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RBH52FQE8SR3KKCFGZR","seen":"282cd40f0c0f87ee"}]},
    {"id":"nvyqjqtxx43","type":"text","x":576,"y":1144,"width":256,"height":96,"text":"Already running?","shape":"decision"},
    {"id":"nj5n2wz1syd","type":"text","x":544,"y":1304,"width":240,"height":88,"text":"front_running L525-L547: open -a for a bundle, then bring its session forward","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RBH52FQE8SR3KKCFGZR","seen":"282cd40f0c0f87ee"},{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RFDHGZQTS9CYTKW89A7","seen":"52a816c125c61da6"}]},
    {"id":"nbcrmj01mpt","type":"text","x":824,"y":1304,"width":240,"height":128,"text":"6 · Launcher::command (launch.rs L42-L92): env XR_RUNTIME_JSON (L71), its own process group → spawn; watch L613-L621 reaps it","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RE5TZJHTKP9XZN0EGAE","seen":"376fb597eac4485d"},{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QPGSTQFKSM1FR66J8Q1","seen":"2b1c903c860c7700"}]},
    {"id":"nk7ar9p878d","type":"file","x":264,"y":1616,"width":240,"height":88,"file":"notes/01M8626J5CHG9GZJP23Q03YMXT.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT","seen":"1b3f1a3a5da8200e"},
    {"id":"nwj56s9ban2","type":"file","x":544,"y":1616,"width":240,"height":88,"file":"notes/01M8903R4479X50CVGH7VN917T.md","label":"","note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R4479X50CVGH7VN917T","seen":"1e30c2fda5af9e0c"},
    {"id":"nb0aq78344s","type":"text","x":824,"y":1576,"width":240,"height":168,"text":"7 · xrCreateInstance (instance.rs L106-L126) → link::connect over NSXPC; xrCreateSession → Daemon::create_session (daemon.rs L398-L438): region, forwarder","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT","seen":"1b3f1a3a5da8200e"},{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R4479X50CVGH7VN917T","seen":"1e30c2fda5af9e0c"}]},
    {"id":"n9bne58y69r","type":"text","x":824,"y":1808,"width":240,"height":128,"text":"8 · xrBeginSession → Daemon::begin_session L440-L452: brought forward, Phase::Running; frames stream","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R4479X50CVGH7VN917T","seen":"1e30c2fda5af9e0c"}]},
    {"id":"nb62e5ysvjf","type":"text","x":824,"y":2080,"width":240,"height":128,"text":"Request::StopSession { session } (control.rs L221) → Control::stop_session L91-L113","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J50V8FH5WZNJ9A1FX21","seen":"23b642d8775308c4"}]},
    {"id":"npfsb5hnfs8","type":"text","x":784,"y":2272,"width":320,"height":96,"text":"Did openloopd start this app?","shape":"decision"},
    {"id":"njv5ej7nfzn","type":"text","x":768,"y":2432,"width":240,"height":144,"text":"Library::stop L567-L582: SIGTERM to the process group (launch.rs signal L200), SIGKILL from escalate L593-L610 after STOP_GRACE 5 s","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RETMZMQWGRYHA4RE2Y7","seen":"a446802271df2c92"}]},
    {"id":"n5dhkgj9bm7","type":"text","x":1048,"y":2432,"width":240,"height":128,"text":"stop_process L352-L381: SIGTERM to the pid; openloopd-stop thread sends SIGKILL 5 s later if it is the same executable","cites":[{"note":"did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J50V8FH5WZNJ9A1FX21","seen":"23b642d8775308c4"}]}
  ],
  "edges": [
    {"id":"n1eyx9k4nbj","fromNode":"npfsb5hnfs8","fromSide":"bottom","toNode":"njv5ej7nfzn","toSide":"top","toEnd":"arrow","label":"yes"},
    {"id":"n2heva73z07","fromNode":"n9bne58y69r","fromSide":"bottom","toNode":"nb62e5ysvjf","toSide":"top","toEnd":"arrow","label":"later: Stop on its row, api.stopSession (Library.svelte L233)","stroke":"dashed"},
    {"id":"n4acecmwaax","fromNode":"npfsb5hnfs8","fromSide":"bottom","toNode":"n5dhkgj9bm7","toSide":"top","toEnd":"arrow","label":"no"},
    {"id":"n94e2bzcbsg","fromNode":"nvpg7q4grjy","fromSide":"bottom","toNode":"ne7s6xsae2f","toSide":"top","toEnd":"arrow"},
    {"id":"naszwdqesb9","fromNode":"nm4kjcqew03","fromSide":"bottom","toNode":"nvyqjqtxx43","toSide":"top","toEnd":"arrow"},
    {"id":"ne6kycsxbmd","fromNode":"nbcrmj01mpt","fromSide":"bottom","toNode":"nb0aq78344s","toSide":"top","toEnd":"arrow","label":"the app starts"},
    {"id":"nf7swjw63m7","fromNode":"nvyqjqtxx43","fromSide":"bottom","toNode":"nj5n2wz1syd","toSide":"top","toEnd":"arrow","label":"yes"},
    {"id":"nkbfn19srb3","fromNode":"nb62e5ysvjf","fromSide":"bottom","toNode":"npfsb5hnfs8","toSide":"top","toEnd":"arrow"},
    {"id":"nqqzjssgyk1","fromNode":"np7bf6pns66","fromSide":"bottom","toNode":"nspwyr07qej","toSide":"top","toEnd":"arrow"},
    {"id":"ns752h9444x","fromNode":"nb0aq78344s","fromSide":"bottom","toNode":"n9bne58y69r","toSide":"top","toEnd":"arrow"},
    {"id":"nsd4ywgts3b","fromNode":"nspwyr07qej","fromSide":"bottom","toNode":"nvpg7q4grjy","toSide":"top","toEnd":"arrow"},
    {"id":"nvnd5rf9fsg","fromNode":"ne7s6xsae2f","fromSide":"bottom","toNode":"nm4kjcqew03","toSide":"top","toEnd":"arrow"},
    {"id":"nzkkpwvty5n","fromNode":"nvyqjqtxx43","fromSide":"bottom","toNode":"nbcrmj01mpt","toSide":"top","toEnd":"arrow","label":"no"}
  ],
  "ink": []
}
```
