import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { ArrowDownLeft, FolderOpen } from "lucide-react";
import { TextField } from "./ui/text-field";

type Entry = { utc_ms: number; pid: number; event: string; detail: string };
const labels: Record<string, string> = {
  launch: "启动",
  start: "连接",
  handshake: "握手",
  phase: "状态",
  health: "心跳",
  reader_exit: "读取结束",
  end: "结束",
  retry: "重连",
  slow_switch: "跨屏延迟",
  slow_input: "输入延迟",
  slow_share_tick: "共享延迟",
  session_stall: "会话停顿",
  cursor_restore: "光标恢复",
  discovery: "设备发现",
};
function warning(row: Entry) {
  return (
    [
      "retry",
      "slow_switch",
      "slow_input",
      "slow_share_tick",
      "session_stall",
      "cursor_restore",
      "discovery",
    ].includes(row.event) ||
    (row.event === "end" && row.detail.includes("cancelled=false result=Err"))
  );
}
export function SessionLogs({ openFolder }: { openFolder: () => void }) {
  const [entries, setEntries] = useState<Entry[]>([]);
  const [error, setError] = useState("");
  const viewport = useRef<HTMLDivElement>(null);
  const follow = useRef(true);
  useEffect(() => {
    if (!isTauri()) return;
    let closed = false;
    let timer: ReturnType<typeof setTimeout>;
    async function refresh() {
      try {
        const rows = await invoke<Entry[]>("recent_logs");
        if (!closed) {
          setEntries(rows);
          setError("");
        }
      } catch (e) {
        if (!closed) setError(String(e));
      }
      if (!closed) timer = setTimeout(refresh, 1500);
    }
    void refresh();
    return () => {
      closed = true;
      clearTimeout(timer);
    };
  }, []);
  const [query, setQuery] = useState("");
  const [warnings, setWarnings] = useState(false);
  useLayoutEffect(() => {
    const el = viewport.current;
    if (el && follow.current) el.scrollTop = el.scrollHeight;
  }, [entries, query, warnings]);
  const [paused, setPaused] = useState(false);
  const rows = entries.filter(
    (r) =>
      (!warnings || warning(r)) &&
      [r.event, labels[r.event], r.detail]
        .join(" ")
        .toLowerCase()
        .includes(query.trim().toLowerCase()),
  );
  return (
    <section className="box">
      <header className="line row">
        <h2>本机日志</h2>
        <TextField
          kind="search"
          placeholder="搜索日志…"
          aria-label="搜索日志"
          value={query}
          onValueChange={setQuery}
        />
        <div className="seg" role="group" aria-label="日志级别">
          {["全部", "警告"].map((name, i) => (
            <button
              key={name}
              aria-pressed={warnings === !!i}
              className={warnings === !!i ? "on" : ""}
              onClick={() => setWarnings(!!i)}
            >
              {name}
            </button>
          ))}
        </div>
        <span className="fill" />
        <button
          className="plain link"
          disabled={!isTauri()}
          onClick={openFolder}
        >
          <FolderOpen />
          打开日志目录
        </button>
      </header>
      {error && <p role="alert">{error}</p>}
      <div
        className="logs"
        ref={viewport}
        tabIndex={0}
        aria-label="最近 200 条本机日志"
        onScroll={(e) => {
          const el = e.currentTarget;
          follow.current =
            el.scrollHeight - el.clientHeight - el.scrollTop < 12;
          setPaused(!follow.current);
        }}
      >
        {rows.map((row, i) => (
          <div className="log" key={row.utc_ms + "-" + row.pid + "-" + i}>
            <time title={new Date(row.utc_ms).toLocaleString()}>
              {new Date(row.utc_ms).toLocaleTimeString("zh-CN", {
                hour12: false,
              })}
            </time>
            <span className={warning(row) ? "warn" : ""}>
              {warning(row) ? "警告" : "信息"}
            </span>
            <span>{labels[row.event] || row.event}</span>
            <span>{row.detail}</span>
          </div>
        ))}
        {!rows.length && !error && (
          <p>
            {isTauri()
              ? query || warnings
                ? "没有匹配的日志"
                : "暂无日志"
              : "日志在桌面应用中显示"}
          </p>
        )}
      </div>
      <div className="line actions">
        <small>{paused ? "已暂停跟随" : "自动跟随最新记录"}</small>
        <button
          onClick={() => {
            follow.current = true;
            setPaused(false);
            if (viewport.current)
              viewport.current.scrollTop = viewport.current.scrollHeight;
          }}
        >
          <ArrowDownLeft />
          回到最新记录
        </button>
      </div>
    </section>
  );
}
