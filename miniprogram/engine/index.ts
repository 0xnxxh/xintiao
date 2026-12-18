// 载入随代码包发布的计算引擎。整个小程序共用一个实例。
import { createCall, hostImports, type Call, type EngineExports } from "./bridge";

let loading: Promise<Call> | undefined;

export function engine(): Promise<Call> {
  if (!loading) {
    let exports: EngineExports | undefined;
    loading = WXWebAssembly.instantiate("/engine/xintiao.wasm.br", hostImports(() => exports!.memory)).then(
      (result) => {
        // 实际返回 { instance, module }，与 miniprogram-api-typings 声明的 Instance 不符
        const { instance } = result as unknown as { instance: WXWebAssembly.Instance };
        exports = instance.exports as unknown as EngineExports;
        return createCall(exports);
      },
      (error) => {
        // 载入失败不记住，下次调用重新尝试
        loading = undefined;
        throw new Error(`计算引擎载入失败：${error instanceof Error ? error.message : String(error)}`);
      },
    );
  }
  return loading;
}
