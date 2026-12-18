export function shouldApplyView(current: number | null, incoming: number): boolean {
  return current === null || incoming >= current;
}
