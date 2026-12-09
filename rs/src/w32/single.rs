//! 命名互斥体单实例锁：防止两份实例抢键盘双发。

use super::ffi::*;

pub struct SingleInstance {
    handle: HANDLE,
    acquired: bool,
}

impl SingleInstance {
    pub fn acquire(name: &str) -> Self {
        let mutex_name = super::ffi::wide(&format!("Local\\{name}"));
        unsafe {
            let handle = CreateMutexW(std::ptr::null(), 0, mutex_name.as_ptr());
            if handle.is_null() {
                return Self {
                    handle,
                    acquired: true, // 拿不到句柄就不要假装被占用
                };
            }
            let acquired = GetLastError() != ERROR_ALREADY_EXISTS;
            Self { handle, acquired }
        }
    }

    pub fn acquired(&self) -> bool {
        self.acquired
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                CloseHandle(self.handle);
            }
        }
    }
}
