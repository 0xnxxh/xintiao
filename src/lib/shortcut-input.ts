type ShortcutKeyEvent = Pick<KeyboardEvent, "code" | "ctrlKey" | "altKey" | "metaKey" | "shiftKey">;

export function shortcutFromKey(event: ShortcutKeyEvent): string | null {
  if ((!event.ctrlKey && !event.altKey && !event.metaKey)
      || !event.code || event.code === "Unidentified"
      || /^(Control|Alt|Meta|Shift)/.test(event.code)) return null;
  return [
    event.ctrlKey ? "Control" : null,
    event.altKey ? "Alt" : null,
    event.shiftKey ? "Shift" : null,
    event.metaKey ? "Super" : null,
    event.code,
  ].filter(Boolean).join("+");
}

export function shortcutLabel(accelerator: string): string {
  return accelerator.split("+").map((part) => {
    switch (part.toLowerCase()) {
      case "control": case "ctrl": return "⌃";
      case "alt": case "option": return "⌥";
      case "shift": return "⇧";
      case "super": case "command": return "⌘";
      case "space": return "空格";
      default: return part.replace(/^Key(?=[A-Z]$)/, "").replace(/^Digit(?=\d$)/, "");
    }
  }).join("");
}
