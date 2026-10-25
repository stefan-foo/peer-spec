# Hello viewer

Reference extension for the [extension SDK](../../../sdk/plugins/README.md). It claims `.hello.json` and draws each top-level
key of the JSON object as a small card, shows the parse error for invalid JSON, and follows the light or dark
appearance.

`viewer.js` and `peer-spec.css` are committed copies of `sdk/plugins/viewer.js` and `sdk/plugins/peer-spec.css` (a package
cannot load files from elsewhere). `peer-spec.css` gives the Peer Spec tokens (`--ps-`) and base look; `app.css` holds only
the sample's own layout. When an SDK file changes, copy it again; `package.mjs` warns when `viewer.js` differs.

```sh
node sdk/plugins/package.mjs examples/plugins/hello-viewer <out>/hello-viewer-1.0.0.zip
```

Sample file `example.hello.json`:

```json
{ "greeting": "Hello", "count": 3, "tags": ["a", "b"] }
```
