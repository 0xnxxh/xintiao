//! 薪跳小程序引擎。计算核心和政策数据编译进同一个 WebAssembly 模块，
//! 宿主（小程序 JS）用 JSON 请求调用、读 JSON 应答，薪资数据不离开本机。

mod describe;
mod engine;
#[allow(dead_code)]
#[path = "../../../src-tauri/src/calendar.rs"]
mod calendar;

pub use engine::{call, embedded_holiday_years};

#[cfg(target_arch = "wasm32")]
mod abi {
    #[link(wasm_import_module = "env")]
    unsafe extern "C" {
        /// 宿主往 `[ptr, ptr + len)` 填随机字节。只用于生成记录标识，不用于密钥。
        fn host_random(ptr: *mut u8, len: usize);
    }

    /// getrandom 的自定义后端（见 .cargo/config.toml），uuid 生成记录标识时经由这里取随机数。
    #[unsafe(no_mangle)]
    unsafe extern "Rust" fn __getrandom_v03_custom(dest: *mut u8, len: usize) -> Result<(), getrandom::Error> {
        unsafe { host_random(dest, len) };
        Ok(())
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn xt_alloc(len: usize) -> *mut u8 {
        let mut buffer = Vec::<u8>::with_capacity(len);
        let pointer = buffer.as_mut_ptr();
        std::mem::forget(buffer);
        pointer
    }

    /// # Safety
    /// `ptr` 须来自 `xt_alloc(len)`，或来自 `xt_call` 且 `len` 为 4 + 应答长度。
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn xt_free(ptr: *mut u8, len: usize) {
        drop(unsafe { Vec::from_raw_parts(ptr, 0, len) });
    }

    /// 处理一个 JSON 请求。返回值指向 `[u32 小端长度][JSON 字节]`，
    /// 读完后用 `xt_free(ptr, 4 + 长度)` 释放。不返回 64 位整数，避免宿主需要 BigInt。
    ///
    /// # Safety
    /// `[ptr, ptr + len)` 须是 `xt_alloc(len)` 给出且已写满的缓冲区。
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn xt_call(ptr: *const u8, len: usize) -> *mut u8 {
        let reply = crate::call(unsafe { std::slice::from_raw_parts(ptr, len) });
        let mut out = Vec::with_capacity(4 + reply.len());
        out.extend_from_slice(&(reply.len() as u32).to_le_bytes());
        out.extend_from_slice(&reply);
        debug_assert_eq!(out.capacity(), out.len());
        let pointer = out.as_mut_ptr();
        std::mem::forget(out);
        pointer
    }
}
