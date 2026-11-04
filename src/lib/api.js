import { invoke, isTauri } from "@tauri-apps/api/core";

export { isTauri };

export function call(command, args) {
  if (!isTauri()) {
    return Promise.reject(new Error("请打开桌面应用后连接设备。"));
  }
  return invoke(command, args);
}
