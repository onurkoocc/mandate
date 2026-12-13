// Fault injection: failure moments are reproducible.
// A test arms a named point; when execution reaches it, the worker "dies"
// with a Crash, exactly as if the process had stopped there.
//
//   after_dispatch   dispatch recorded and budget reserved, adapter not called
//   before_record    adapter returned, result not journaled
//   after_record     result journaled
//   after_commit     authorization consumed and outbox written, adapter not called
//   after_execute    adapter returned, action result not recorded
//   after_operation  a step of a claim across runs recorded (language 0.8, spec/assurance.md); its kind is the
//                    step's name: claim, take_over, confirm, reconcile, hold, reuse or conflict; and `asked`, where
//                    another run's query has its answer and nothing of it is recorded yet
//
// A test may also hold a point with a barrier: execution waits there, without crashing, until the test lets it go.

import { Crash } from "./signals.js";

export type FaultPoint = "after_dispatch" | "before_record" | "after_record" | "after_commit" | "after_execute" | "after_operation";

export interface FaultInfo {
  id: string;
  kind: string;
}

/** A point held until the test lets it go: `reached` settles when execution arrives there, `release` lets it on. */
export interface Barrier {
  reached: Promise<FaultInfo>;
  release(): void;
}

export class Faults {
  private readonly armed: Array<{ point: FaultPoint; when: (i: FaultInfo) => boolean }> = [];
  private readonly held: Array<{ point: FaultPoint; when: (i: FaultInfo) => boolean; arrive: (i: FaultInfo) => void; gate: Promise<void> }> = [];

  /** Crash once at `point`, optionally only for commands matching `when`. */
  arm(point: FaultPoint, when: (i: FaultInfo) => boolean = () => true): this {
    this.armed.push({ point, when });
    return this;
  }

  /** Hold execution once at `point`, optionally only where `when` matches, until the barrier is released. */
  barrier(point: FaultPoint, when: (i: FaultInfo) => boolean = () => true): Barrier {
    let arrive!: (i: FaultInfo) => void;
    let release!: () => void;
    const reached = new Promise<FaultInfo>((r) => (arrive = r));
    const gate = new Promise<void>((r) => (release = r));
    this.held.push({ point, when, arrive, gate });
    return { reached, release };
  }

  check(point: FaultPoint, info: FaultInfo): void {
    const i = this.armed.findIndex((a) => a.point === point && a.when(info));
    if (i < 0) return;
    this.armed.splice(i, 1);
    throw new Crash(`${point} ${info.id}`);
  }

  /** `check`, and then the wait at a barrier armed for the point. */
  async at(point: FaultPoint, info: FaultInfo): Promise<void> {
    this.check(point, info);
    const i = this.held.findIndex((h) => h.point === point && h.when(info));
    if (i < 0) return;
    const [h] = this.held.splice(i, 1);
    h!.arrive(info);
    await h!.gate;
  }
}
