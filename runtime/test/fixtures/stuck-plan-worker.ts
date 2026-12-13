// A sub-program checker that never answers: it spins in its process, as a
// check of a pathological program would. Only ending the process stops it.

import { getHeapStatistics } from "node:v8";

process.on("message", () => {
  for (;;) {
    // Busy, so that no timer or message of its own could end it.
  }
});

process.send!({ heap: getHeapStatistics().heap_size_limit });
