// Exercise the shipped extension shim against a local mock, never an installed extension or user profile.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import vm from 'node:vm';
import test from 'node:test';

const source = readFileSync(new URL('../../crates/kite-app/src/extension_bridge.rs', import.meta.url), 'utf8');
const bridge = source.match(/pub const BRIDGE_JS: &str = r#"([\s\S]*?)"#;/)[1];

function fixture({granted = true, worker = false} = {}) {
  const calls = [], timers = new Map();
  let next = 0;
  const page = {
    location: {protocol: 'chrome-extension:'},
    chrome: {tabs: {create() {}, query() {}}},
    kitePopup: true,
    kiteExtension: payload => calls.push(JSON.parse(payload)),
    setTimeout(fn) {timers.set(++next, fn); return next;},
    clearTimeout(id) {timers.delete(id);},
  };
  page.window = page;
  if (worker) {
    delete page.kitePopup;
    delete page.kiteExtension;
    page.chrome.runtime = {sendMessage: (...args) => calls.push(args)};
  }
  const script = granted ? bridge.replace('/*KITE_CAPTURE*/ null', '"fixture-capability"') : bridge;
  vm.runInNewContext(script, page);
  return {page, calls, timers};
}

test('popup close and out-of-order duplicate screenshot callbacks are idempotent', async () => {
  const {page, calls, timers} = fixture();
  let callbacks = 0;
  const one = page.chrome.tabs.captureVisibleTab(() => callbacks++);
  const two = page.chrome.tabs.captureVisibleTab({format: 'png'});
  page.kiteShot(calls[1].shot, 'second');
  page.kiteShot(calls[0].shot, 'first');
  page.kiteShot(calls[0].shot, 'stale');
  page.kiteShot(-1);
  assert.deepEqual(await Promise.all([one, two]), ['first', 'second']);
  assert.equal(callbacks, 1);
  page.close();
  assert.deepEqual(calls.at(-1), {close: true});
  assert.equal(timers.size, 0);
});

test('a burst and dropped replies cannot accumulate pending captures or strand callbacks', async () => {
  const {page, calls, timers} = fixture();
  const burst = Array.from({length: 1000}, () => page.chrome.tabs.captureVisibleTab());
  assert.ok(calls.length > 0 && calls.length <= 4, 'bound concurrent captures');
  assert.equal(timers.size, calls.length);
  for (const expire of [...timers.values()]) expire();
  for (const {shot} of calls) page.kiteShot(shot, 'late');
  assert.ok((await Promise.all(burst)).every(result => result === undefined));
  assert.equal(timers.size, 0);
  const next = page.chrome.tabs.captureVisibleTab();
  page.kiteShot(calls.at(-1).shot, 'fresh');
  assert.equal(await next, 'fresh');
  assert.equal(timers.size, 0);
});

test('workers and popups without a scoped grant return no image without a request', async () => {
  for (const options of [{granted: false}, {worker: true, granted: false}, {worker: true}]) {
    const {page, calls, timers} = fixture(options);
    const result = page.chrome.tabs.captureVisibleTab();
    assert.equal(calls.length, 0);
    assert.equal(timers.size, 0);
    assert.equal(await result, undefined);
  }
});

test('a popup request uses its own grant, never a caller-selected profile or target', async () => {
  const {page, calls} = fixture();
  const result = page.chrome.tabs.captureVisibleTab({format: 'png', profile: 'ignored', tab: 123});
  assert.deepEqual(calls, [{shot: 1, format: 'png', capture: 'fixture-capability'}]);
  page.kiteShot(1, 'authorized');
  assert.equal(await result, 'authorized');
});
