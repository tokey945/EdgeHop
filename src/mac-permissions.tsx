import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ExternalLink, ShieldCheck } from "lucide-react";

export function MacPermissions({ controller }: { controller: boolean }) {
  type State = [
    post: boolean,
    listen: boolean,
    picker: boolean,
    mac27: boolean,
  ];
  const [state, setState] = useState<State>();
  const [error, setError] = useState("");
  const [opened, setOpened] = useState(false);
  useEffect(() => {
    let closed = false;
    let timer: ReturnType<typeof setTimeout>;
    async function check() {
      clearTimeout(timer);
      try {
        const next = await invoke<State>("permission_state");
        if (closed) return;
        setState(next);
        clearTimeout(timer);
        if (!next[0] || !next[1]) timer = setTimeout(check, 2000);
      } catch {
        if (!closed) setError("无法读取系统权限，请重新打开 EdgeHop。");
      }
    }
    void check();
    window.addEventListener("focus", check);
    return () => {
      closed = true;
      clearTimeout(timer);
      window.removeEventListener("focus", check);
    };
  }, []);
  async function open(input: boolean) {
    setError("");
    try {
      await invoke("open_permission", { input });
      setOpened(true);
    } catch (e) {
      setError(String(e));
    }
  }
  if (!state) return error ? <p role="alert">{error}</p> : null;
  const [post, listen, picker, mac27] = state;
  const grants = [post, listen];
  const control = picker
    ? "系统与App保护覆盖"
    : mac27
      ? "设备控制与数据访问"
      : "辅助功能";
  if (post && listen) return null;
  return (
    <section className="box permissions" aria-label="Mac 系统权限">
      <div className="line row">
        <ShieldCheck className="blue" />
        <div className="fill">
          <strong>Mac 系统权限</strong>
          <small>
            {picker
              ? "点「去设置」后检查 EdgeHop。若未列出，点「+」从「最近请求」中选择，或点「选取App…」。"
              : "打开系统设置，将悬浮窗里的 EdgeHop 图标拖入列表，再打开开关。已有条目可直接开启。"}
          </small>
        </div>
      </div>
      {[control, "输入监控"].map((name, i) =>
        grants[i] ? null : (
          <div className="line row" key={name}>
            <div className="fill">
              <strong>{name}</strong>
              <small>
                {i === 0
                  ? "允许另一台设备控制这台 Mac。"
                  : controller
                    ? "主控端需要此权限来读取本机键鼠操作。"
                    : "仅接收时可跳过。从 Mac 反向跨屏时需要开启。"}
              </small>
            </div>
            <button
              aria-label={"打开" + name + "设置"}
              onClick={() => void open(i === 1)}
            >
              去设置
              <ExternalLink />
            </button>
          </div>
        ),
      )}
      {opened && (
        <p className="line">
          在文件选择窗口按
          ⇧⌘G，粘贴悬浮窗复制的应用路径并回车。若已授权但状态未更新，请退出并重新打开
          EdgeHop。
        </p>
      )}
      {error && (
        <p className="line alert" role="alert">
          {error}
        </p>
      )}
    </section>
  );
}
