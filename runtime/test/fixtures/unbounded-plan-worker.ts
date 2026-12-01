import { getHeapStatistics } from "node:v8";

process.on("message", (m: { id?: number }) => {
  if (m.id !== undefined) process.send!({ id: m.id, error: "checked in a worker whose heap is not bounded" });
});

process.send!({ heap: 2 * getHeapStatistics().heap_size_limit });
