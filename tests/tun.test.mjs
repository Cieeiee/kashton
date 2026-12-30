import assert from "node:assert/strict";
import { test } from "node:test";
import { previewTun, savePreviewTun, tunDefaults, validateTun } from "../src/lib/tun.ts";

test("TUN device, stack, MTU and routing options match desktop constraints", () => {
  for (const mtu of [1280, 1500, 9000]) {
    assert.equal(validateTun({ ...tunDefaults, mtu, device: "utun0" }, "macos"), undefined);
  }
  for (const device of ["en0", "utun", "utun-1", "utun01", "utun32768"]) {
    assert.ok(validateTun({ ...tunDefaults, device }, "macos"));
  }
  for (const invalid of [
    { mtu: 1279 }, { mtu: 9001 }, { mtu: 1500.5 }, { stack: "bad" }, { device: "../bin" },
    { outbound: "Wi-Fi\n" }, { device: "Test", outbound: "Test" }, { strictRoute: true, autoRoute: false },
    { dnsHijack: true, dnsServer: "127.0.0.1" }, { dnsHijack: true, dnsServer: "8.8.8.256" },
  ]) assert.ok(validateTun({ ...tunDefaults, ...invalid }, "windows"));
  assert.equal(validateTun({ ...tunDefaults, device: "Mihomo-1", outbound: "Wi-Fi", strictRoute: true, dnsHijack: true }, "windows"), undefined);
});

test("preview restores adapter preferences but never an enabled TUN session", t => {
  const data = new Map();
  globalThis.window = { localStorage: {
    setItem: (key, value) => data.set(key, value), getItem: key => data.get(key),
  }};
  t.after(() => { delete globalThis.window; });
  const settings = { ...tunDefaults, mtu: 1420, stack: "gvisor" };
  assert.equal(savePreviewTun(settings), true);
  const state = previewTun();
  assert.deepEqual(state.settings, settings);
  state.enabled = true;
  assert.equal(previewTun().enabled, false);
  window.localStorage.getItem = () => "{";
  assert.deepEqual(previewTun().settings, tunDefaults);
});
