import assert from "node:assert/strict";
import { test } from "node:test";
import { createPinia } from "pinia";
import { useUpdatesStore } from "../src/stores/updates.ts";

const minute = 60_000;
const interval = 360 * minute;
const release = { version: "0.2.0", available: true, notes: "New", published: null, size: 900 };

function desktop(t) {
  t.mock.timers.enable({ apis: ["Date", "setTimeout"], now: Date.UTC(2026, 0, 1) });
  const storage = new Map();
  const calls = [];
  const responses = [];
  let store;
  const original = Object.getOwnPropertyDescriptor(globalThis, "localStorage");
  Object.defineProperty(globalThis, "localStorage", { configurable: true, value: {
    getItem: key => storage.get(key) ?? null,
    setItem: (key, value) => storage.set(key, value),
  }});
  globalThis.isTauri = true;
  globalThis.window = {
    setTimeout, clearTimeout,
    __TAURI_INTERNALS__: {
      transformCallback: () => 1,
      async invoke(command) {
        if (command === "plugin:app|version") return "0.1.2";
        calls.push(command);
        if (responses.length) throw responses.shift();
        return release;
      },
    },
  };
  t.after(() => {
    store?.$dispose();
    delete globalThis.isTauri;
    delete globalThis.window;
    if (original) Object.defineProperty(globalThis, "localStorage", original);
    else delete globalThis.localStorage;
  });
  async function tick(ms) {
    t.mock.timers.tick(ms);
    await new Promise(resolve => setImmediate(resolve));
  }
  async function start() {
    store?.$dispose();
    store = useUpdatesStore(createPinia());
    await store.start();
    await tick(0);
    return store;
  }
  return { calls, responses, storage, tick, start };
}

test("a restart, duplicate clicks and toggling automatic checks reuse a fresh result", async t => {
  const { start, tick, calls } = desktop(t);
  let store = await start();
  await store.check();
  store.setAutomatic(false);
  store.setAutomatic(true);
  await tick(minute);
  store = await start();
  assert.deepEqual(store.release, release);
  await tick(interval - minute - 1);
  assert.deepEqual(calls, ["check_app_update"]);
  await tick(1);
  assert.equal(calls.length, 2);
  await tick(minute);
  await Promise.all([store.check(), store.check()]);
  assert.equal(calls.length, 3);
  await tick(interval - 1);
  assert.equal(calls.length, 3);
});

test("automatic checks back off after errors and recover without losing the last result", async t => {
  const { start, tick, calls, responses } = desktop(t);
  const store = await start();
  responses.push("Offline", "Offline");
  await tick(interval);
  assert.equal(store.error, "Offline");
  assert.deepEqual(store.release, release);
  await tick(15 * minute - 1);
  assert.equal(calls.length, 2);
  await tick(1);
  await start();
  await tick(30 * minute - 1);
  assert.equal(calls.length, 3);
  await tick(1);
  assert.equal(calls.length, 4);
  await tick(interval - 1);
  assert.equal(calls.length, 4);
});

test("limits survive a restart and honor both Retry-After and the later reset time", async t => {
  const { start, tick, calls, responses } = desktop(t);
  responses.push({ rateLimited: true, retryAfter: "120", reset: String(Date.now() / 1000 + 300) });
  const store = await start();
  assert.ok(store.retryTime);
  await store.check();
  const restored = await start();
  await tick(5 * minute - 1);
  assert.equal(calls.length, 1);
  await tick(1);
  assert.equal(calls.length, 2);
  assert.equal(restored.retryTime, "");
});

test("manual mode respects download throttling and never retries a download by itself", async t => {
  const { start, tick, calls, responses, storage } = desktop(t);
  storage.set("kashton.updates.automatic", "off");
  storage.set("kashton.updates.cache", "{");
  const store = await start();
  assert.deepEqual(calls, []);
  await store.check();
  responses.push({ rateLimited: true, retryAfter: new Date(Date.now() + 2 * minute).toUTCString() });
  await store.download();
  await tick(minute);
  await store.check();
  await store.download();
  assert.ok(store.retryTime);
  await tick(interval);
  assert.equal(store.retryTime, "");
  assert.deepEqual(calls, ["check_app_update", "download_app_update"]);
  await store.download();
  assert.equal(store.ready, true);
  store.setAutomatic(true);
  await tick(interval);
  assert.equal(calls.length, 3);
});

test("missing retry headers trigger exponential delays capped at six hours", async t => {
  const { start, tick, calls, responses } = desktop(t);
  const minutes = [15, 30, 60, 120, 240, 360, 360];
  responses.push(...minutes.map(() => ({ rateLimited: true })));
  const store = await start();
  for (const [index, wait] of minutes.entries()) {
    assert.ok(store.retryTime);
    await tick(wait * minute - 1);
    await store.check();
    assert.equal(calls.length, index + 1);
    await tick(1);
  }
  assert.equal(store.retryTime, "");
  assert.equal(calls.length, minutes.length + 1);
});

test("the installed version invalidates cached availability after an upgrade", async t => {
  const { start, calls, storage } = desktop(t);
  await start();
  const key = "kashton.updates.cache";
  const old = JSON.parse(storage.get(key));
  storage.set(key, JSON.stringify({ ...old, current: "0.1.1" }));
  await start();
  assert.equal(calls.length, 2);
});
