import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import vm from 'node:vm';

const source = readFileSync(new URL('./viewer.js', import.meta.url), 'utf8');
function freshFrame() {
  const sent = [], listeners = [], keys = [];
  const parent = { postMessage(message) { sent.push(structuredClone(message)); } };
  const window = { parent, addEventListener(name, callback) { if (name === 'message') listeners.push(callback); if (name === 'keydown') keys.push(callback); } };
  const context = vm.createContext({ window, document: { documentElement: { dataset: {} } }, TextEncoder, Blob });
  vm.runInContext(source, context);
  const receive = data => listeners[0]({ source: parent, data });
  return { sent, receive, key: event => keys.forEach(handler => handler(event)), run: code => vm.runInContext(code, context), answer: (id, result = { discussion: 'c1', conversation: 'started' }) => receive({ type: 'peer-spec/response', id, result }) };
}

function viewer(askContext, refineContext = false, revealArtifact = false) {
  const frame = freshFrame();
  frame.receive({ type: 'peer-spec/load', version: 1, document: { path: 'list.inventory.json', revision: 'r1', source: '{}' }, appearance: 'light', capabilities: { ask: true, refine: true, ...(askContext ? { askContext: true } : {}), ...(refineContext ? { refineContext: true } : {}), ...(revealArtifact ? { revealArtifact: true } : {}) } });
  return frame;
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

test('agent pointing accepts a reviewed draft capability without enabling direct actions', () => {
  const page = freshFrame();
  const document = { path: 'lesson.json', revision: 'r1', source: '{}' };
  const load = { type: 'peer-spec/load', version: 1, document, appearance: 'dark' };
  const point = () => page.run("window.PeerSpecViewer.setPointerMode('own_agent')");
  page.receive({ ...load, capabilities: { compose: true, refine: false, refineContext: true } });
  point();
  assert.deepEqual(page.sent.at(-1), {
    type: 'peer-spec/pointer-mode', mode: 'own_agent', path: document.path, revision: document.revision,
  });
  const count = page.sent.length;
  page.receive({ ...load, capabilities: { refineContext: true } });
  point();
  assert.equal(page.sent.length, count);
  page.run('window.PeerSpecViewer.setPointerMode(null)');
  assert.equal(page.sent.at(-1).mode, null);
});

test('an import preview needs a separate user-launched host, never an ordinary loaded viewer', () => {
  const input = { type: 'peer-spec/import', version: 1, session: 'first', title: 'Board', source: null, maxBytes: 10, appearance: 'dark' };
  const frame = freshFrame();
  frame.receive(input);
  frame.run('window.PeerSpecViewer.onImport(data => {window.input = data;})');
  assert.equal(frame.run('window.input.title'), 'Board');
  const prepare = 'window.PeerSpecViewer.prepareImport({source:"{}",summary:"Two cards"})';
  frame.run(prepare);
  assert.equal(frame.sent.at(-1).type, 'peer-spec/import-preview');
  assert.throws(() => frame.run('window.PeerSpecViewer.prepareImport({source:"ø".repeat(6),summary:"a"})'), /bounded/);
  assert.equal(frame.sent.at(-1).session, 'first');
  assert.equal(frame.sent.at(-1).result, null, 'an invalid update withdraws the previous preview');
  frame.run('window.PeerSpecViewer.prepareImport(null)');
  assert.equal(frame.sent.at(-1).result, null);
  frame.key({ key: 'Escape', defaultPrevented: true });
  assert.equal(frame.sent.at(-1).type, 'peer-spec/import-preview');
  frame.key({ key: 'Escape' });
  assert.equal(frame.sent.at(-1).type, 'peer-spec/import-cancel');
  assert.equal(frame.sent.at(-1).session, 'first');
  const ordinary = viewer(false);
  ordinary.receive(input);
  assert.throws(() => ordinary.run(prepare), /project menu/);
});

test('an import strips file metadata and withdraws the old preview if a replacement cannot be sent', () => {
  const frame = freshFrame();
  frame.receive({ type: 'peer-spec/import', version: 1, session: 'files', title: 'Notes', source: null, maxBytes: 1024, appearance: 'light' });
  frame.run(`window.offer = file => window.PeerSpecViewer.prepareImport({
    source: JSON.stringify({digest:'a'.repeat(64)}), summary: 'One document', files: [file]
  })`);
  const valid = `window.offer({digest:'a'.repeat(64), bytes:new Blob(['page']), onProgress() {}})`;
  frame.run(valid);
  const file = frame.sent.at(-1).result.files[0];
  assert.deepEqual(Object.keys(file).sort(), ['bytes', 'digest']);
  assert.equal(file.bytes.size, 4);
  assert.throws(() => frame.run("window.offer({digest:'a'.repeat(64), bytes() {}})"), { name: 'DataCloneError' });
  assert.deepEqual(frame.sent.at(-1), { type: 'peer-spec/import-preview', session: 'files', result: null });
  frame.run(valid);
  assert.throws(() => frame.run("window.offer({get bytes() {throw new Error('File unavailable')}})"), /File unavailable/);
  assert.equal(frame.sent.at(-1).result, null);
});

test('private handles preserve the issuing scope and require a version even after clearing', async () => {
  const frame = freshFrame();
  frame.run('window.PeerSpecViewer.onLoad(load => {window.data = load.privateState;})');
  const load = { type:'peer-spec/load', version:1, document:{ path:'a',revision:'r',source:'{}' }, appearance:'light' };
  frame.receive(load);
  assert.equal(frame.run('window.data'), null);
  frame.receive({ ...load, privateStateScope:'original', capabilities:{privateState:true} });
  frame.run('window.prior = window.data');
  frame.receive({ ...load, privateStateScope:'other', capabilities:{privateState:true} });
  const clear = frame.run('window.prior.save("v1", null)');
  const request = frame.sent.at(-1);
  assert.equal(request.scope, 'original');
  assert.equal(request.expected, 'v1');
  assert.equal(request.value, null);
  frame.answer(request.id, {version:'v2',value:null});
  assert.equal((await clear).version, 'v2');
  await assert.rejects(frame.run('window.data.save(undefined, {})'), /version/);
});

test('composer requests never downgrade to an ask or send agent context to peers', async () => {
  const v = freshFrame();
  const load = capabilities => v.receive({ type: 'peer-spec/load', version: 1, document: {path:'a.json',source:'{}',revision:'r'}, appearance:'light',capabilities });
  const prepare = options => v.run(`window.PeerSpecViewer.compose({start_utf16:0,end_utf16:2}, ${options})`);
  const image = 'new Blob(["photo"],{type:"image/jpeg"})';
  load({ask:true});
  await assert.rejects(prepare('{recipient:"agent",message:"Explain"}'), /unsent draft/);
  load({compose:true,peerDraft:'text',refineContext:true});
  await assert.rejects(prepare('{recipient:"agent",message:"Question"}'), /context for review/);
  await assert.rejects(prepare(`{recipient:"peers",message:"Compare",images:[${image}]}`), /cannot share/);
  await assert.rejects(prepare('{recipient:"peers",message:"Compare",context:{label:"Mine",instructions:"local"}}'), /cannot share/);
  await assert.rejects(prepare('{recipient:"agent",message:"Question",images:["https://example.org"]}'), /JPEG/);
  await assert.rejects(prepare('{recipient:"agent",message:"č".repeat(8193)}'), /16 KiB/);
  assert.equal(v.sent.length, 1);
  const agent = prepare(`{recipient:"agent",message:"Check",images:[${image}],context:{label:"Hint",instructions:"Explain the error"}}`);
  const request = v.sent.at(-1);
  assert.equal(request.action, 'compose');
  assert.equal(request.context.instructions, 'Explain the error');
  assert.equal(request.draft.recipient, 'agent');
  assert.equal(request.draft.images[0].size, 5);
  assert.equal(Object.hasOwn(request,'text'), false);
  v.answer(request.id,null);
  await agent;
  const peer = prepare('{recipient:"peers",message:"Compare"}');
  assert.equal(v.sent.at(-1).draft.recipient,'peers');
  v.answer(v.sent.at(-1).id,null);
  await peer;
});

test('opening a link transmits a span in the current revision and never a supplied address', async () => {
  const frame = freshFrame();
  const call = 'window.PeerSpecViewer.openLink({start_utf16:0,end_utf16:20})';
  await assert.rejects(frame.run(call), /cannot open/);
  frame.receive({type:'peer-spec/load',version:1,document:{path:'sources.json',revision:'a',source:'https://example.org/'},appearance:'light',capabilities:{openLink:true}});
  const result = frame.run(call);
  const request = frame.sent.at(-1);
  assert.equal(request.action,'openLink');
  assert.equal(request.revision,'a');
  assert.equal(request.selection.end_utf16,20);
  assert.equal('url' in request,false);
  frame.answer(request.id,null);
  assert.equal(await result,null);
});

test('locally retained files carry a digest and the scope of their original handle', async () => {
  const page = freshFrame();
  page.run('window.PeerSpecViewer.onLoad(load=>{window.state=load.privateState})');
  const load = {type:"peer-spec/load",version:1,appearance:"light",document:{path:"source",revision:"1",source:"{}"},capabilities:{privateState:true}};
  page.receive({...load, privateStateScope:"one"});
  page.run("window.previous = window.state");
  page.receive({...load, privateStateScope:"two"});
  const save = page.run('window.previous.saveFile("a".repeat(64),new Blob(["a"]))');
  const request=page.sent.at(-1);
  assert.equal(request.scope,"one");
  assert.equal(request.action,"saveFile");
  assert.equal(request.bytes.size,1);
  page.answer(request.id,null);
  await save;
  const read=page.run('window.state.readFile("a".repeat(64))');
  assert.equal(page.sent.at(-1).scope,"two");
  page.answer(page.sent.at(-1).id,new Blob(["a"]));
  assert.equal((await read).size,1);
});

test('a reader cannot undo a local change without edit access', async () => {
  const v = viewer(false);
  await assert.rejects(v.run("window.PeerSpecViewer.undoEdit(1)"));
  assert.equal(v.sent.length, 1);
});

test('autosave sends a whole object to the issuing record without a path or a guessed version', async () => {
  const frame = freshFrame();
  frame.run('window.PeerSpecViewer.onLoad(load => {window.state = load.privateState;})');
  frame.receive({type:'peer-spec/load',version:1,document:{path:'notes',revision:'r1',source:'{}'},
    appearance:'light',capabilities:{privateState:true},privateStateScope:'one'});
  await assert.rejects(frame.run("window.state.autosave(null)"));
  const work = frame.run("window.state.autosave({answer:'A'})");
  const request = frame.sent.at(-1);
  assert.deepEqual(JSON.parse(JSON.stringify(request)), {
    id:request.id,type:'peer-spec/private-state',scope:'one',action:'autosave',value:{answer:'A'},
  });
  frame.answer(request.id, {version:'2'});
  assert.equal((await work).version, '2');
});
