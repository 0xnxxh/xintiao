// 小程序 JS 与计算引擎（WebAssembly）之间的桥。这里不碰 wx API，可在 Node 里直接测试。
// 小程序运行环境没有 TextEncoder / TextDecoder，UTF-8 编解码自己做。

/** crates/xintiao-wasm/src/lib.rs 导出的接口。 */
export interface EngineExports {
  memory: { buffer: ArrayBuffer };
  xt_alloc(length: number): number;
  xt_free(pointer: number, length: number): void;
  xt_call(pointer: number, length: number): number;
}

/** 引擎给出的失败原因，文字可直接展示。 */
export class EngineError extends Error {}

export type Call = (op: string, args?: unknown) => unknown;

export function encodeUtf8(text: string): Uint8Array {
  const bytes: number[] = [];
  for (let index = 0; index < text.length; index += 1) {
    let code = text.charCodeAt(index);
    if (code >= 0xd800 && code <= 0xdbff) {
      const low = text.charCodeAt(index + 1);
      if (low >= 0xdc00 && low <= 0xdfff) {
        code = 0x10000 + ((code - 0xd800) << 10) + (low - 0xdc00);
        index += 1;
      } else {
        code = 0xfffd;
      }
    } else if (code >= 0xdc00 && code <= 0xdfff) {
      code = 0xfffd;
    }
    if (code < 0x80) bytes.push(code);
    else if (code < 0x800) bytes.push(0xc0 | (code >> 6), 0x80 | (code & 0x3f));
    else if (code < 0x10000) bytes.push(0xe0 | (code >> 12), 0x80 | ((code >> 6) & 0x3f), 0x80 | (code & 0x3f));
    else bytes.push(0xf0 | (code >> 18), 0x80 | ((code >> 12) & 0x3f), 0x80 | ((code >> 6) & 0x3f), 0x80 | (code & 0x3f));
  }
  return Uint8Array.from(bytes);
}

/** 输入须是合法的 UTF-8；引擎的应答由 serde_json 生成，总是合法。 */
export function decodeUtf8(bytes: Uint8Array): string {
  const parts: string[] = [];
  let units: number[] = [];
  for (let index = 0; index < bytes.length; ) {
    const first = bytes[index];
    let code: number;
    if (first < 0x80) {
      code = first;
      index += 1;
    } else if (first < 0xe0) {
      code = ((first & 0x1f) << 6) | (bytes[index + 1] & 0x3f);
      index += 2;
    } else if (first < 0xf0) {
      code = ((first & 0x0f) << 12) | ((bytes[index + 1] & 0x3f) << 6) | (bytes[index + 2] & 0x3f);
      index += 3;
    } else {
      code = ((first & 0x07) << 18) | ((bytes[index + 1] & 0x3f) << 12)
        | ((bytes[index + 2] & 0x3f) << 6) | (bytes[index + 3] & 0x3f);
      index += 4;
    }
    if (code < 0x10000) {
      units.push(code);
    } else {
      code -= 0x10000;
      units.push(0xd800 + (code >> 10), 0xdc00 + (code & 0x3ff));
    }
    // 分段拼接，避免一次传给 fromCharCode 的参数过多
    if (units.length >= 8192) {
      parts.push(String.fromCharCode.apply(null, units));
      units = [];
    }
  }
  parts.push(String.fromCharCode.apply(null, units));
  return parts.join("");
}

/**
 * 实例化引擎时要提供的导入。`memory` 在实例化之后才有，所以用函数取。
 * 随机数只用于生成记录标识，不用于密钥。
 */
export function hostImports(memory: () => { buffer: ArrayBuffer }) {
  return {
    env: {
      host_random(pointer: number, length: number) {
        const view = new Uint8Array(memory().buffer, pointer, length);
        for (let index = 0; index < length; index += 1) view[index] = Math.floor(Math.random() * 256);
      },
    },
  };
}

/** 包成 `call(op, args)`：成功返回结果，引擎报告的失败抛 `EngineError`。 */
export function createCall(exports: EngineExports): Call {
  return (op, args) => {
    const request = encodeUtf8(JSON.stringify({ op, args }));
    const input = exports.xt_alloc(request.length);
    new Uint8Array(exports.memory.buffer, input, request.length).set(request);
    const output = exports.xt_call(input, request.length);
    exports.xt_free(input, request.length);
    // 调用可能让内存增长，buffer 须在调用之后重新取
    const length = new DataView(exports.memory.buffer).getUint32(output, true);
    const text = decodeUtf8(new Uint8Array(exports.memory.buffer, output + 4, length));
    exports.xt_free(output, 4 + length);
    const reply = JSON.parse(text) as { ok?: unknown; error?: string };
    if (typeof reply.error === "string") throw new EngineError(reply.error);
    if (!("ok" in reply)) throw new Error(`引擎应答格式不正确：${text.slice(0, 200)}`);
    return reply.ok;
  };
}
