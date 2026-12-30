import assert from "node:assert/strict";
import { test } from "node:test";
import { setImmediate } from "node:timers/promises";
import { effectScope, ref } from "vue";
import { compareLatency, groupHealth, latencyTone, useNodeHealth } from "../src/stores/health.ts";

test("only failed probes are red, even very slow successes stay yellow", () => {
  assert.equal(latencyTone(null), "unknown");
  for (const failed of [0, "timeout", "unavailable", "error"]) assert.equal(latencyTone(failed), "failed");
  assert.equal(latencyTone(149), "low");
  assert.equal(latencyTone(150), "high");
  assert.equal(latencyTone(3200), "high");
});

test("one batch action follows the open group, with search taking priority across groups", t => {
  const { nodes } = fixture(t, async () => 20);
  const { view } = groupHealth(nodes, [
    { name: "Video", members: ["0", "1", "DIRECT"], now: "0" },
    { name: "Music", members: ["1", "2"], now: "2" },
    { name: "Shared", members: ["Music", "REJECT"], now: "Music" },
  ]);
  assert.deepEqual(view("").batch, nodes.slice(0, 3));
  assert.deepEqual(view(" ", "Video").batch, nodes.slice(0, 2));
  assert.deepEqual(view("", "Shared").batch, nodes.slice(1, 3));
  assert.deepEqual(view("2", "Video").batch, [nodes[2]]);
  assert.deepEqual(view("1", "Music").batch, [nodes[1]]);
  assert.deepEqual(view(" video ", "Music").batch, nodes.slice(0, 2));
  assert.deepEqual(view("DIRECT").batch, []);
  assert.deepEqual(view("missing", "Music").visible, []);
  assert.equal(view("missing", "Music").expanded, undefined);
});

test("group health resolves nested choices, tests unique leaves and shares node results", async t => {
  const { nodes, health } = fixture(t, async (_, node) => node.name === "1" ? "timeout" : 29);
  const groups = [
    { name: "Media", members: ["Region", "0", "DIRECT", "REJECT"], now: "Region" },
    { name: "Region", members: ["0", "1"], now: "1" },
    { name: "Other", members: ["2"], now: "2" },
  ];
  const index = groupHealth(nodes, groups);
  assert.deepEqual(index.targets(["Media"]), nodes.slice(0, 2));
  assert.deepEqual(index.targets(["1", "DIRECT", "missing"]), [nodes[1]]);
  await health.check(index.targets(["Media", "Region"]));
  assert.equal(health.result(index.current("Media")), "timeout");
  assert.equal(health.result(nodes[0]), 29);
  assert.equal(health.result(nodes[2]), null);
  groups[0].now = "DIRECT";
  assert.equal(index.current("Media"), undefined);
  groups[0].now = "AUTO";
  assert.equal(groupHealth(nodes, groups, nodes[2]).current("Media"), nodes[2]);
  groups[0].now = "Media";
  groups[0].members.push("Media");
  assert.equal(index.current("Media"), undefined);
  assert.equal(index.targets(["Media"]).length, 2);
});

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
