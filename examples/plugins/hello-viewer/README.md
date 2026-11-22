# Hello viewer

Reference extension for the [extension SDK](../../../sdk/plugins/README.md). It claims `.hello.json` and draws each top-level
key of the JSON object as a small card, shows the parse error for invalid JSON, and follows the light or dark
appearance. Select a card, write a request and choose **Ask** (or **Ask in new discussion**) to send it to your own agent
in the background (`PeerSpecViewer.ask`). The discussion anchors to the selected top-level property as it appears in the saved JSON, including escapes. The chip shows the agent's state and opens the discussion, and **Undo** takes
an applied change back. **Full screen**, F11 (Ctrl+Cmd+F on macOS) and Escape use `PeerSpecViewer.setFullScreen`.

`viewer.js` and `peer-spec.css` are committed copies of `sdk/plugins/viewer.js` and `sdk/plugins/peer-spec.css` (a package
cannot load files from elsewhere). `peer-spec.css` gives the Peer Spec tokens (`--ps-`) and base look; `app.css` holds only
the sample's own layout. When an SDK file changes, copy it again; `package.mjs` warns when `viewer.js` differs.

```sh
node sdk/plugins/package.mjs examples/plugins/hello-viewer <out>/hello-viewer-1.0.0.zip
```

Run `node --test scripts/test-hello-viewer.mjs` from the repository root to check card selection and the Ask range.

Sample file `example.hello.json`:

```json
{ "greeting": "Hello", "count": 3, "tags": ["a", "b"] }
```
