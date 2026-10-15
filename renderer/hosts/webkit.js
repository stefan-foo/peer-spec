"use strict";

// Native macOS WebKit host shim. The app injects this file as a WKUserScript at document start, before the
// renderer scripts run, after a script that defines window.peerSpecProtocol from the bundled protocol.json.
// It supplies window.peerSpecHost for the shared renderer:
//   post(name, payload)  forwards to the WKScriptMessageHandler registered under the same name;
//   assetURL / documentURL / citationURL / externalURL  map the renderer's scheme-neutral references to the
//     peerspec-asset:// and peerspec-document:// URLs the app's URL scheme handler and navigation policy read.
(function () {
  if (window.peerSpecHost) {
    console.error("Peer Spec WebKit host: window.peerSpecHost is already defined.");
    return;
  }

  // Percent-encodes UTF-8 bytes, keeping only the unreserved characters A-Z a-z 0-9 - . _ ~
  // (encodeURIComponent also keeps ! ' ( ) *, which the app's URLs do not).
  function encode(value) {
    return encodeURIComponent(value).replace(/[!'()*]/g, character =>
      "%" + character.charCodeAt(0).toString(16).toUpperCase());
  }

  const reportedUnsubscribed = new Set();

  Object.defineProperty(window, "peerSpecHost", {
    value: Object.freeze({
      // A message name the app has not registered a handler for is not subscribed. It is reported once
      // per name on the console instead of vanishing. The app registers no clipboard handler: a code block's Copy
      // (copyCode) writes the clipboard here, within the click that posts it, and answers the renderer as a host
      // does. Best effort: where WebKit refuses the clipboard, the button says it could not copy.
      post(name, payload) {
        const handler = window.webkit?.messageHandlers?.[name];
        if (!handler && name === "copyCode") {
          const answer = copied => window.peerSpecCopyFinished?.(payload.copyID, copied);
          let writing;
          try {
            writing = navigator.clipboard.writeText(payload.text);
          } catch (error) {
            writing = Promise.reject(error);
          }
          writing.then(() => answer(true), () => answer(false));
        } else if (handler) {
          handler.postMessage(payload);
        } else if (!reportedUnsubscribed.has(name)) {
          reportedUnsubscribed.add(name);
          console.warn(`Peer Spec WebKit host: no message handler is registered for "${name}"; its messages are dropped.`);
        }
      },
      // { specification, path, revision } -> peerspec-asset://<id>/<encoded path>?revision=<sha-256>
      assetURL(reference) {
        const path = reference.path.split("/").map(encode).join("/");
        return `peerspec-asset://${encode(reference.specification)}/${path}?revision=${reference.revision}`;
      },
      // { path, fragment | null } -> peerspec-document:///<encoded path>[#<encoded fragment>]
      documentURL(reference) {
        const fragment = reference.fragment === null ? "" : `#${encode(reference.fragment)}`;
        return `peerspec-document:///${encode(reference.path)}${fragment}`;
      },
      // { path, line } -> peerspec-document:///citation/<encoded path>#L<line>
      citationURL(reference) {
        return `peerspec-document:///citation/${encode(reference.path)}#L${reference.line}`;
      },
      // { url } -> peerspec-external:///<encoded url>. The native reader opens no external link: its navigation
      // policy refuses the scheme and says so, as it does for every link that is not a document link.
      externalURL(reference) {
        return `peerspec-external:///${encode(reference.url)}`;
      }
    })
  });
})();
