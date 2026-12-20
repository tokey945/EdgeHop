import { version } from "../package.json";
import { useEffect, useRef, useState } from "react";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { ArrowDownToLine, ArrowUpFromLine, CloudUpload, X } from "lucide-react";

type Transfer = {
  id: number;
  incoming: boolean;
  name: string;
  total: number;
  done: number;
  state: string;
  can_reveal: boolean;
};
type Snapshot = { enabled: boolean; clipboard: string; items: Transfer[] };
const bytes = (n: number) =>
  n < 1024
    ? n + " B"
    : n < 1048576
      ? (n / 1024).toFixed(1) + " KiB"
      : (n / 1048576).toFixed(1) + " MiB";
const wait = () => new Promise((resolve) => setTimeout(resolve, 200));

export function TransferCenter({
  connected,
  visible,
  peer,
  settings,
}: {
  settings: React.ReactNode;
  connected: boolean;
  visible: boolean;
  peer: string;
}) {
  const [view, setView] = useState<Snapshot>({
    enabled: true,
    clipboard: "",
    items: [],
  });
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [pending, setPending] = useState<string[]>([]);
  const [drag, setDrag] = useState(false);
  const picker = useRef<HTMLInputElement>(null);
  const running = useRef(false);
  const current = useRef<number | null>(null);
  useEffect(() => {
    let closed = false;
    let timer: ReturnType<typeof setTimeout>;
    async function refresh() {
      try {
        const next = await invoke<Snapshot>("share_status");
        if (!closed) setView(next);
      } catch (e) {
        if (!closed) setError(String(e));
      } finally {
        if (!closed) timer = setTimeout(refresh, 400);
      }
    }
    if (visible && isTauri()) void refresh();
    return () => {
      closed = true;
      clearTimeout(timer);
    };
  }, [visible]);
  async function send(files: File[]) {
    if (!connected || running.current || !files.length) return;
    running.current = true;
    setBusy(true);
    setError("");
    try {
      for (let i = 0; i < files.length; i++) {
        setPending(files.slice(i + 1).map((f) => f.name));
        const file = files[i];
        const id = await invoke<number>("file_start", {
          name: file.name,
          total: file.size,
        });
        current.current = id;
        for (let offset = 0; offset < file.size; offset += 32768) {
          const data = new Uint8Array(
            await file.slice(offset, offset + 32768).arrayBuffer(),
          );
          await invoke("file_chunk", {
            id,
            data: btoa(String.fromCharCode(...data)),
          });
        }
        await invoke("file_end", { id });
        for (;;) {
          const snapshot = await invoke<Snapshot>("share_status");
          const row = snapshot.items.find((r) => r.id === id && !r.incoming);
          if (row?.state === "对端已保存") break;
          if (row?.state !== "等待接收确认")
            throw new Error(row?.state || "文件任务已结束");
          await wait();
        }
        current.current = null;
      }
    } catch (e) {
      if (current.current !== null)
        await invoke("file_abort", { id: current.current }).catch(() => {});
      setError(String(e));
    } finally {
      current.current = null;
      running.current = false;
      setBusy(false);
      setPending([]);
    }
  }
  async function toggle() {
    if (!isTauri()) {
      setView((v) => ({ ...v, enabled: !v.enabled }));
      return;
    }
    try {
      await invoke("clipboard_sync", { enabled: !view.enabled });
      setView(await invoke<Snapshot>("share_status"));
    } catch (e) {
      setError(String(e));
    }
  }
  if (!visible) return null;

  const clip = (
    <div className="line row">
      <div className="fill">
        <strong>自动同步剪贴板</strong>
        <small>
          {!view.enabled
            ? "已关闭"
            : connected
              ? view.clipboard || "可用 · 跨屏时同步文字和图片"
              : "未连接 · 连接后跨屏时同步文字和图片"}
        </small>
      </div>
      <button
        type="button"
        className={"switch " + (view.enabled ? "on" : "")}
        aria-checked={view.enabled}
        role="switch"
        aria-label="自动同步剪贴板"
        onClick={toggle}
      />
    </div>
  );
  if (settings)
    return (
      <section className="settings">
        <div className="stack">
          <h3>常规</h3>
          <div className="box line row">
            <div className="fill">
              <strong>自动重连</strong>
              <small>已确认会话意外中断后重试，主动停止后不再重试。</small>
            </div>
            <small>自动执行</small>
          </div>
          <h3>剪贴板与传输</h3>
          <div className="box">
            {clip}
            <div className="line row">
              <div className="fill">
                <strong>接收目录</strong>
                <small>系统下载目录 / EdgeHop</small>
              </div>
              <small>固定位置</small>
            </div>
          </div>
          {error && <p className="alert">{error}</p>}
          <h3>关于</h3>
          <div className="box line row">
            <div className="fill">
              <strong>EdgeHop</strong>
              <small>局域网键鼠、剪贴板与文件共享</small>
            </div>
            <small>{version}</small>
          </div>
        </div>
        {settings}
      </section>
    );
  return (
    <section
      className="stack"
      aria-label={peer ? "与 " + peer + " 传输" : "传输中心"}
    >
      <div className="box">{clip}</div>
      <button
        className={"drop " + (drag ? "drag" : "")}
        disabled={!connected || busy}
        onDragOver={(e) => {
          e.preventDefault();
          setDrag(true);
        }}
        onDragLeave={() => setDrag(false)}
        onDrop={(e) => {
          e.preventDefault();
          setDrag(false);
          void send(Array.from(e.dataTransfer.files));
        }}
        onClick={() => picker.current?.click()}
      >
        <CloudUpload />
        <strong>
          {connected
            ? "拖放文件到这里，或点击选择文件"
            : "连接设备后即可传输文件"}
        </strong>
        <small>单个文件最多 4 GiB · 接收位置为下载 / EdgeHop</small>
      </button>
      <input
        hidden
        ref={picker}
        type="file"
        multiple
        onChange={(e) => {
          void send(Array.from(e.target.files || []));
          e.target.value = "";
        }}
      />
      <div className="row between">
        <h2>传输记录</h2>
        <small>{view.items.length} 项</small>
      </div>
      <div className="box">
        {error && (
          <p className="alert" role="alert">
            {error}
          </p>
        )}
        {!view.items.length && !pending.length && (
          <div className="line">
            <strong>暂无传输记录</strong>
            <small>发送或接收的文件会显示在这里。</small>
          </div>
        )}
        {view.items.map((r) => (
          <div className="line row" key={String(r.incoming) + r.id}>
            {r.incoming ? <ArrowDownToLine /> : <ArrowUpFromLine />}
            <div className="fill" tabIndex={0} title={r.name}>
              <strong className="ellipsis">{r.name}</strong>
              <small>
                {r.incoming ? "接收" : "发送"} · {bytes(r.done)} /{" "}
                {bytes(r.total)} · {r.state}
              </small>
              {r.state === "传输中" && (
                <progress value={r.done} max={r.total || 1} />
              )}
            </div>
            {r.incoming && r.can_reveal && (
              <button
                onClick={async () => {
                  setError("");
                  try {
                    await invoke("reveal_file", { id: r.id });
                  } catch (e) {
                    setError(String(e));
                  }
                }}
              >
                打开保存位置
              </button>
            )}
            {!r.incoming && r.state === "传输中" && (
              <button
                title="取消发送"
                onClick={() =>
                  void invoke("file_abort", { id: r.id }).catch((e) =>
                    setError(String(e)),
                  )
                }
              >
                <X size={16} />
              </button>
            )}
          </div>
        ))}
        {pending.map((name, i) => (
          <p key={i}>{name} · 等待发送</p>
        ))}
      </div>
    </section>
  );
}
