import { getContext, setContext, type Snippet } from "svelte";

/** 弹窗向内部表单提供的宿主：关闭弹窗，以及标题栏里的操作按钮和提示。 */
export type ModalHost = { close(): void; actions: Snippet | null; status: Snippet | null };

const key = Symbol("modal");

export const provideModal = (host: ModalHost) => setContext(key, host);
export const useModal = () => getContext<ModalHost | undefined>(key);
