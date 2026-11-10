import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import vm from 'node:vm';

const source = readFileSync(new URL('./viewer.js', import.meta.url), 'utf8');
function viewer(askContext, refineContext = false, revealArtifact = false) {
  const sent = [], listeners = [];
  const parent = { postMessage(message) { sent.push(message); } };
  const window = { parent, addEventListener(name, callback) { if (name === 'message') listeners.push(callback); } };
  const context = vm.createContext({ window, document: { documentElement: { dataset: {} } }, TextEncoder });
  vm.runInContext(source, context);
  listeners[0]({ source: parent, data: { type: 'peer-spec/load', version: 1, document: { path: 'list.inventory.json', revision: 'r1', source: '{}' }, appearance: 'light', capabilities: { ask: true, refine: true, ...(askContext ? { askContext: true } : {}), ...(refineContext ? { refineContext: true } : {}), ...(revealArtifact ? { revealArtifact: true } : {}) } } });
  return { sent, run: (code) => vm.runInContext(code, context), answer: (id, result = { discussion: 'c1', conversation: 'started' }) => listeners[0]({ source: parent, data: { type: 'peer-spec/response', id, result } }) };
}

test('native reveal sends only an opaque artifact id and resolves void', async () => {
  const v = viewer(false, false, true);
  const pending = v.run(`window.PeerSpecViewer.revealArtifact('r123456-12345678')`);
  const request = v.sent.at(-1);
  assert.deepEqual(Object.keys(request).sort(), ['artifactId', 'id', 'type']);
  assert.equal(request.type, 'peer-spec/reveal-artifact');
  assert.equal(request.artifactId, 'r123456-12345678');
  v.answer(request.id, null);
  assert.equal(await pending, undefined);
  for (const id of ['../render.png', 'https://example.com/image.png', '', 'a'.repeat(129)]) {
    await assert.rejects(v.run(`window.PeerSpecViewer.revealArtifact(${JSON.stringify(id)})`), /artifact id/);
  }
  assert.equal(v.sent.length, 2);
});

test('native reveal refuses unsupported hosts without posting', async () => {
  const v = viewer(false);
  await assert.rejects(v.run(`window.PeerSpecViewer.revealArtifact('render1')`), /cannot reveal/);
  assert.equal(v.sent.length, 1);
});

test('a pointed unsent draft retains context without inventing human text or starting an ask', async () => {
  const v = viewer(true, true);
  const pending = v.run(`window.PeerSpecViewer.refine({start_utf16:0,end_utf16:2},{context:{label:'Item · Stock shelf',instructions:'[sel=L17 view=list at=120,140 box={"pad":60}]'}})`);
  const request = v.sent.at(-1);
  assert.equal(request.action, 'refine');
  assert.equal(request.context.label, 'Item · Stock shelf');
  assert.equal(Object.hasOwn(request, 'text'), false);
  v.answer(request.id, null);
  assert.equal(await pending, null);
});

test('context-bearing refine refuses unsupported hosts while context-free refine remains usable', async () => {
  const v = viewer(true);
  await assert.rejects(v.run(`window.PeerSpecViewer.refine({start_utf16:0,end_utf16:2},{context:{label:'Item',instructions:'sel=L17'}})`), /Update Peer Spec/);
  assert.equal(v.sent.length, 1);
  const pending = v.run(`window.PeerSpecViewer.refine({start_utf16:0,end_utf16:2})`);
  const request = v.sent.at(-1);
  assert.equal(request.action, 'refine');
  assert.equal(Object.hasOwn(request, 'context'), false);
  v.answer(request.id, null);
  await pending;
});

test('ask keeps literal human text distinct from bounded private context', async () => {
  const v = viewer(true);
  const promise = v.run(`window.PeerSpecViewer.ask({start_utf16:0,end_utf16:2}, 'Please keep [sel=L17 view=list] as my words', {context:{label:'Item · Stock shelf',instructions:'[sel=L17 view=list box={"pad":60}]'}})`);
  const request = v.sent.at(-1);
  assert.equal(request.text, 'Please keep [sel=L17 view=list] as my words');
  assert.equal(request.context.label, 'Item · Stock shelf');
  assert.match(request.context.instructions, /box=/);
  v.answer(request.id);
  await promise;
});

test('an older host refuses separate context without posting or silently dropping it', async () => {
  const v = viewer(false);
  await assert.rejects(v.run(`window.PeerSpecViewer.ask({start_utf16:0,end_utf16:2},'Move it',{context:{label:'Item',instructions:'sel=L17'}})`), /Update Peer Spec/);
  assert.equal(v.sent.length, 1, 'only the startup ready message was sent');
  const promise = v.run(`window.PeerSpecViewer.ask({start_utf16:0,end_utf16:2},'Ordinary request')`);
  const request = v.sent.at(-1);
  assert.equal(request.text, 'Ordinary request');
  assert.equal(Object.hasOwn(request, 'context'), false);
  v.answer(request.id);
  await promise;
});

test('context bounds count Unicode labels and UTF-8 instruction bytes', async () => {
  const v = viewer(true);
  for (const value of [`{label:'',instructions:'x'}`, `{label:'x'.repeat(161),instructions:'x'}`, `{label:'Item',instructions:'é'.repeat(8193)}`, `{label:'Item',instructions:' '}`]) {
    await assert.rejects(v.run(`window.PeerSpecViewer.ask({start_utf16:0,end_utf16:2},'Move it',{context:${value}})`), /Agent context needs/);
  }
  const promise = v.run(`window.PeerSpecViewer.ask({start_utf16:0,end_utf16:2},'Move it',{context:{label:'🛋'.repeat(160),instructions:'é'.repeat(8192)}})`);
  v.answer(v.sent.at(-1).id);
  await promise;
});
