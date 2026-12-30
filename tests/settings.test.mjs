import assert from "node:assert/strict";
import { test } from "node:test";
import { defaults, loadDemoSettings, saveDemoSettings, validateSettings } from "../src/lib/settings.ts";

test("only distinct, integer ports are allowed, with zero reserved for optional listeners", () => {
  assert.equal(validateSettings(defaults), undefined);
  assert.equal(validateSettings({ ...defaults, mixedPort: 1, socksPort: 65535 }), undefined);
  for (const mixedPort of [0, -1, 1.5, 65536, NaN, "7890", ""]) {
    assert.equal(validateSettings({ ...defaults, mixedPort }).key, "mixedPort");
  }
  assert.equal(validateSettings({ ...defaults, httpPort: 7890 }).key, "httpPort");
  assert.equal(validateSettings({ ...defaults, httpPort: 8080, socksPort: 8080 }).key, "socksPort");
  assert.ok(validateSettings({ ...defaults, logLevel: "warn" }));
  assert.ok(validateSettings({ ...defaults, ipv6: "true" }));
});

test("preview restores valid settings and ignores invalid or unavailable storage", t => {
  const data = new Map();
  globalThis.window = { localStorage: {
    setItem: (key, value) => data.set(key, value),
    getItem: key => data.get(key),
  }};
  t.after(() => { delete globalThis.window; });
  assert.deepEqual(loadDemoSettings(), defaults);
  const settings = { mixedPort: 17890, httpPort: 8080, socksPort: 1080, logLevel: "debug", ipv6: false };
  assert.equal(saveDemoSettings(settings), true);
  assert.deepEqual(loadDemoSettings(), settings);
  assert.equal(saveDemoSettings({ ...settings, mixedPort: 0 }), false);
  assert.deepEqual(loadDemoSettings(), settings);
  window.localStorage.getItem = () => "{";
  assert.deepEqual(loadDemoSettings(), defaults);
  window.localStorage = null;
  assert.deepEqual(loadDemoSettings(), defaults);
  assert.equal(saveDemoSettings(settings), false);
});
