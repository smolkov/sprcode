# Writing a client

A program (a panel, an editor plugin, a bridge to a web page) talks to
the server through the socket: one JSON object per line. It does not have
to follow `sprcode`'s versions: it says `bridge: 1` and gets a contract
that keeps old messages working and only adds new ones. Skip what you do
not know (a field, an event, a notice); an `error` carries a `code` to
act on. The whole contract: [`spec/protocol.md`](../spec/protocol.md).

```sh
sprcode server start                     # once; exits 0 when it answers
socat - UNIX-CONNECT:"$(sprcode server socket)"
```

```
→ {"type":"hello","bridge":1,"kind":"bridge","name":"my-panel","answers":true}
← {"type":"hello","version":20,"bridges":[1],"features":["seq","client_id","watch","labels","mcp"],"connection":1797183363325,"pid":4242,...}
→ {"type":"request","id":1,"request":{"command":"new","workspace":"/home/me/ws/api","name":"panel-1","labels":["my-panel"]}}
← {"type":"response","id":1,"result":{"ok":{"kind":"session","session":{"id":1797183363354,"name":"panel-1",...}}}}
→ {"type":"request","id":2,"request":{"command":"watch","on":true}}
← {"type":"notice","notice":{"kind":"session_state","session":1797183363354,"name":"panel-1","state":"idle","labels":["my-panel"]}}
← {"type":"response","id":2,"result":{"ok":{"kind":"done"}}}
→ {"type":"request","id":3,"request":{"command":"send","session":"panel-1","text":"run the tests","client_id":"m-1"}}
← {"type":"response","id":3,"result":{"ok":{"kind":"done"}}}
← {"type":"notice","notice":{"kind":"question_opened","session":1797183363354,"question":{"id":"q1","plain":"run_command: cargo test\n…",...}}}
→ {"type":"request","id":4,"request":{"command":"answer","session":"panel-1","question":"q1","answer":{"choice":"allow"}}}
```

`watch` tells about every session without attaching; `attach` with
`since` (the last `seq` you saw) sends only the events you missed; a
`send` retried with the same `client_id` is not queued twice; `ls --label`
and `list` with `label` find your sessions.
