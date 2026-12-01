// A sub-program checker that fails on whatever it is given: it throws, and
// nothing catches it, so its process ends with an error.

import { getHeapStatistics } from "node:v8";

process.on("message", () => {
  throw new Error("the checker broke");
});

process.send!({ heap: getHeapStatistics().heap_size_limit });
