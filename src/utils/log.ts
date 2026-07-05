import { invoke } from "@tauri-apps/api/core";

export const log = (msg: string) => {
    console.log(msg);
    invoke("write_log", { message: msg }).catch(() => { });
};
