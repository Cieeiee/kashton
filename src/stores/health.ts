import { onScopeDispose, reactive, ref, shallowRef, watch, type Ref } from "vue";
import type { PolicyGroup, Profile } from "./demo";

type ProbeResult = number | "timeout" | "unavailable";
export type LatencyResult = ProbeResult | "error";
type Node = Profile["nodes"][number];
type Probe = (id: number, node: Node) => Promise<ProbeResult>;

const concurrency = 6;
const interval = 5 * 60_000;

export function latencyTone(value: LatencyResult | null) {
  if (value === null) return "unknown";
  if (typeof value !== "number" || value <= 0) return "failed";
  return value < 150 ? "low" : "high";
}

// Follow the active route for a displayed delay. A batch instead visits every
// reachable subscription node, ignoring built-in policies and duplicate paths.
export function groupHealth(nodes: Node[], groups: PolicyGroup[], automaticNode?: Node) {
  const byName = new Map(nodes.map(node => [node.name, node]));
  const policies = new Map(groups.map(group => [group.name, group]));
  function current(name: string) {
    for (let depth = 0; depth <= groups.length; depth++) {
      const group = policies.get(name);
      if (!group) return byName.get(name) ?? (name === "AUTO" ? automaticNode : undefined);
      if (!group.now) return;
      name = group.now;
    }
  }
  function targets(members: string[]) {
    const queue = new Set(members);
    const result: Node[] = [];
    for (const name of queue) {
      const group = policies.get(name);
      if (group) {
        for (const member of group.members) queue.add(member);
      } else {
        const node = byName.get(name);
        if (node) result.push(node);
      }
    }
    return result;
  }
  function view(search: string, opened?: string) {
    const term = search.trim().toLowerCase();
    const visible = groups.flatMap(group => {
      if (!group.members.length) return [];
      if (!term || group.name.toLowerCase().includes(term)) return [group];
      const members = group.members.filter(name => name.toLowerCase().includes(term));
      return members.length ? [{ ...group, members }] : [];
    });
    const expanded = visible.find(group => group.name === opened);
    // A search always applies across groups, even if one is open.
    const members = !term && expanded ? expanded.members : visible.flatMap(group => group.members);
    return { visible, expanded, batch: targets(members) };
  }
  return { current, targets, view, policies };
}

export function compareLatency(a: LatencyResult | null, b: LatencyResult | null, order: number) {
  const left = typeof a === "number" && a > 0;
  const right = typeof b === "number" && b > 0;
  if (left && right) return order * (a - b);
  // Unmeasured and failed nodes stay below measured nodes in both directions.
  return Number(right) - Number(left);
}

export function useNodeHealth(
  profile: Ref<Profile | undefined>, running: Ref<boolean>, busy: Ref<boolean>, probe: Probe,
) {
  const results = reactive(new Map<string, LatencyResult>());
  const testing = reactive(new Set<string>());
  const progress = ref<{ done: number; total: number }>();
  const automatic = ref(false);
  const error = ref("");
  // Freeze the sort keys until the batch finishes so rows don't move under the cursor.
  const previous = shallowRef<Map<string, LatencyResult | null>>();
  let generation = 0;
  // A cancelled call can still be in transit to Mihomo. Reuse its slot only
  // when the request settles, even if the user starts another batch.
  const slots = Array.from({ length: concurrency }, () => Promise.resolve());

  function result(node: Node) {
    return results.get(node.name) ?? (node.latency === 0 ? "unavailable" : node.latency);
  }

  function sortKey(node: Node) {
    return previous.value ? previous.value.get(node.name) ?? null : result(node);
  }

  function cancel() {
    generation++;
    testing.clear();
    progress.value = undefined;
    previous.value = undefined;
  }

  function reset() {
    cancel();
    results.clear();
    error.value = "";
  }

  async function check(targets = profile.value?.nodes ?? []) {
    const source = profile.value;
    if (!source || !running.value || busy.value || progress.value || !targets.length) return;
    const job = ++generation;
    const queue = Array.from(new Map(targets.map(node => [node.name, node])).values());
    previous.value = new Map(source.nodes.map(node => [node.name, result(node)]));
    const batch = reactive({ done: 0, total: queue.length });
    progress.value = batch;
    error.value = "";
    let next = 0;

    async function worker(id: number) {
      while (job === generation && next < queue.length) {
        const node = queue[next++];
        testing.add(node.name);
        try {
          const value = await probe(id, node);
          if (job === generation) results.set(node.name, value);
        } catch (reason) {
          if (job !== generation) return;
          error.value = String(reason);
          results.set(node.name, "error");
        }
        if (job !== generation) return;
        testing.delete(node.name);
        batch.done++;
      }
    }

    const workers = slots.slice(0, queue.length).map((available, index) => {
      slots[index] = available.then(() => worker(source.id));
      return slots[index];
    });
    await Promise.all(workers);
    if (job === generation) cancel();
  }

  watch([() => profile.value?.id, () => profile.value?.url, () => profile.value?.updatedAt, running],
    () => {
      reset();
      if (!running.value) automatic.value = false;
    }, { flush: "sync" });

  watch(automatic, (enabled, _, cleanup) => {
    if (!enabled) return;
    void check();
    const timer = window.setInterval(() => void check(), interval);
    cleanup(() => window.clearInterval(timer));
  });
  onScopeDispose(cancel);

  return reactive({ automatic, testing, progress, error, check, result, sortKey, cancel, reset });
}
