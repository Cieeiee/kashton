import assert from "node:assert/strict";
import { test } from "node:test";
import { setImmediate } from "node:timers/promises";
import { effectScope, ref } from "vue";
import { compareLatency, useNodeHealth } from "../src/stores/health.ts";

function fixture(t, probe, count = 4) {
  const scope = effectScope();
  t.after(() => scope.stop());
  const nodes = Array.from({ length: count }, (_, i) => ({ name: String(i), latency: null }));
  const profile = ref({ id: 1, url: "demo", updatedAt: 1, nodes });
  const running = ref(true);
  const busy = ref(false);
  const health = scope.run(() => useNodeHealth(profile, running, busy, probe));
  return { nodes, profile, running, busy, health };
}

test("latency sort keeps ties stable and unknown / failed entries last in both directions", () => {
  const values = ["timeout", 55, null, 16, 55, 0, "unavailable", "error"];
  const order = direction => values.map((_, i) => i).sort((a, b) => compareLatency(values[a], values[b], direction));
  assert.deepEqual(order(1), [3, 1, 4, 0, 2, 5, 6, 7]);
  assert.deepEqual(order(-1), [1, 4, 3, 0, 2, 5, 6, 7]);
});

test("filtered batch deduplicates, reports partial failures and sorts only at the end", async t => {
  const finish = Promise.withResolvers();
  const { health, nodes } = fixture(t, async (id, node) => {
    assert.equal(id, 1);
    if (node.name === "0") return 70;
    if (node.name === "1") throw new Error("offline");
    return finish.promise;
  });
  const task = health.check([nodes[0], nodes[0], nodes[1], nodes[2]]);
  await setImmediate();
  assert.deepEqual(health.progress, { done: 2, total: 3 });
  assert.equal(health.result(nodes[0]), 70);
  assert.equal(health.sortKey(nodes[0]), null);
  assert.equal(health.result(nodes[1]), "error");
  assert.match(health.error, /offline/);
  finish.resolve("timeout");
  await task;
  assert.equal(health.progress, undefined);
  assert.equal(health.sortKey(nodes[0]), 70);
  assert.equal(health.result(nodes[2]), "timeout");
  assert.equal(health.result(nodes[3]), null);
});

test("cancellation stops queued work, caps concurrency across retries and discards late results", async t => {
  const gate = Promise.withResolvers();
  let calls = 0;
  const { health, nodes } = fixture(t, () => ++calls <= 6 ? gate.promise : 25, 30);
  const old = health.check();
  await setImmediate();
  assert.equal(calls, 6);
  health.cancel();
  const retry = health.check([nodes[0]]);
  await setImmediate();
  assert.equal(calls, 6);
  gate.resolve(999);
  await Promise.all([old, retry]);
  assert.equal(calls, 7);
  assert.equal(health.result(nodes[0]), 25);
  assert.equal(health.result(nodes[1]), null);
});

test("switching profiles or refreshing invalidates results for same-name nodes", async t => {
  const gate = Promise.withResolvers();
  const { health, profile, nodes } = fixture(t, () => gate.promise);
  const task = health.check([nodes[0]]);
  await setImmediate();
  profile.value.id++;
  gate.resolve(90);
  await task;
  assert.equal(health.result(nodes[0]), null);
  await health.check([nodes[0]]);
  assert.equal(health.result(nodes[0]), 90);
  profile.value.updatedAt++;
  assert.equal(health.result(nodes[0]), null);
});

test("automatic checks run immediately and every five minutes, skip busy periods and stop with the kernel", async t => {
  let tick;
  globalThis.window = {
    setInterval(fn, ms) { assert.equal(ms, 300000); tick = fn; return 1; },
    clearInterval() { tick = undefined; },
  };
  t.after(() => { delete globalThis.window; });
  let calls = 0;
  const { health, running, busy } = fixture(t, async () => ++calls);
  health.automatic = true;
  await setImmediate();
  assert.equal(calls, 4);
  busy.value = true;
  tick();
  await setImmediate();
  assert.equal(calls, 4);
  busy.value = false;
  tick();
  await setImmediate();
  assert.equal(calls, 8);
  running.value = false;
  await setImmediate();
  assert.equal(tick, undefined);
  assert.equal(health.automatic, false);
});
