type Focusable = { focus(): void };
type Opener = Focusable & { isConnected: boolean };

const activeElement = (): Opener | null =>
  typeof document !== "undefined" && document.activeElement instanceof HTMLElement ? document.activeElement : null;

/**
 * 内联编辑区与入口按钮互相替换时的焦点交接：编辑区出现时聚焦首个字段；
 * 关闭后回到触发它的按钮，该按钮已不在页面上时回到入口按钮。
 */
export function focusHandoff() {
  let entered = false;
  let opener: Opener | null = null;
  return {
    enter(node: Focusable, from: Opener | null = activeElement()) {
      entered = true;
      opener = from;
      node.focus();
    },
    leave(node: Focusable) {
      if (!entered) return;
      entered = false;
      (opener?.isConnected ? opener : node).focus();
      opener = null;
    },
  };
}
