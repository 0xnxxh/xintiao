import { formatMoney } from "./format.ts";
import type { TickView } from "./types";

export const HEARTBEAT_PERIOD = 1200;
const HEARTBEAT_BEAT = 552;

export function nextHeartbeatDelay(now: number): number {
  const phase = ((now % HEARTBEAT_PERIOD) + HEARTBEAT_PERIOD) % HEARTBEAT_PERIOD;
  return phase < HEARTBEAT_BEAT ? HEARTBEAT_BEAT - phase : HEARTBEAT_PERIOD - phase + HEARTBEAT_BEAT;
}

export function amountAt(tick: TickView, now: number): string | null {
  const snapshot = tick.dashboard?.snapshot;
  if (!snapshot) return null;
  if (!tick.earning) return formatMoney(snapshot.today);
  const base = snapshot.isClockLinked ? tick.atMs : Math.floor(tick.atMs / 1000) * 1000;
  const elapsed = Math.min(Math.max(now - base, 0), 2000) / 1000;
  return formatMoney(parseFloat(snapshot.today) + parseFloat(snapshot.perSecond) * elapsed);
}
