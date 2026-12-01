// A sub-program checker that keeps everything it makes, as a check of a
// pathological program would. It stops at 128 MB and says so: a worker whose
// heap is limited below that ends before it gets there.

import { getHeapStatistics } from "node:v8";

process.on("message", (m: { id?: number }) => {
  if (m.id === undefined) return;
  const kept: number[][] = [];
  // 2^16 numbers are half a megabyte.
  while (kept.length < 256) kept.push(new Array<number>(1 << 16).fill(kept.length));
  process.send!({ id: m.id, error: `kept ${kept.length / 2} MB` });
});

process.send!({ heap: getHeapStatistics().heap_size_limit });
