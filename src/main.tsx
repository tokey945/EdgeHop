import { useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { invoke } from "@tauri-apps/api/core";
import {
  Activity,
  ArrowLeftRight,
  Cable,
  Check,
  ChevronRight,
  CircleHelp,
  Command,
  Laptop,
  LayoutGrid,
  Monitor,
  MousePointer2,
  Network,
  Palette,
  PanelLeftClose,
  PanelLeftOpen,
  Plug,
  Radio,
  Unplug,
} from "lucide-react";
import { Button } from "./ui/button";
import { Card } from "./ui/card";
import "./style.css";

type Status = {
  phase: string;
  detail: string;
  code: string;
  peer: string;
  metrics: string[];
};
const idle: Status = {
  phase: "idle",
  detail: "尚未连接",
  code: "",
  peer: "",
  metrics: [],
};
const colors = [
  ["blue", "靛蓝", "#4f56cc"],
  ["jade", "松绿", "#157360"],
  ["plum", "梅紫", "#8347a0"],
  ["amber", "琥珀", "#a05112"],
] as const;
function remembered(key: string, fallback: string) {
  try {
    return localStorage.getItem(key) || fallback;
  } catch {
    return fallback;
  }
}
function remember(key: string, value: string) {
  try {
    localStorage.setItem(key, value);
  } catch {
    /* Storage may be unavailable. */
  }
}
function App() {
  const [status, setStatus] = useState(idle),
    [busy, setBusy] = useState(false),
    [error, setError] = useState("");
  const [role, setRole] = useState("controller"),
    [side, setSide] = useState("right"),
    [ip, setIP] = useState(() => remembered("km-ip", ""));
  const [page, setPage] = useState("workspace"),
    [compact, setCompact] = useState(false),
    [color, setColor] = useState(() => remembered("km-color", "blue"));
  const active = status.phase !== "idle",
    connected = ["local", "remote"].includes(status.phase),
    controller = role === "controller";
  useEffect(() => {
    let ended = false;
    let timer: ReturnType<typeof setTimeout>;
    async function poll() {
      try {
        const s = await invoke<Status>("status");
        if (!ended) setStatus(s);
      } catch {
        if (!ended) setError("无法读取桌面服务状态");
      } finally {
        if (!ended) timer = setTimeout(poll, 300);
      }
    }
    void poll();
    return () => {
      ended = true;
      clearTimeout(timer);
    };
  }, []);
  async function run(command: string, args?: Record<string, unknown>) {
    setBusy(true);
    setError("");
    try {
      await invoke(command, args);
      setStatus(await invoke<Status>("status"));
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }
  const start = () => {
    remember("km-ip", ip.trim());
    void run("start", { role, side, address: ip.trim() });
  };
  const heading = page === "workspace" ? "设备工作台" : "连接诊断";
  const nav = (id: string, label: string, Icon: typeof Activity) => (
    <button
      title={label}
      aria-current={page === id ? "page" : undefined}
      onClick={() => setPage(id)}
    >
      <Icon size={17} />
      <span>{label}</span>
    </button>
  );
  const device = (local: boolean) => (
    <div className={"device " + (local ? "host" : "peer")}>
      <div className="glass">{local ? <Monitor /> : <Laptop />}</div>
      <strong>{local ? "本机" : "对端设备"}</strong>
      <small>
        {local
          ? controller
            ? "主控端"
            : "接收端"
          : connected
            ? "已连接"
            : "连接目标"}
      </small>
    </div>
  );
  return (
    <div className={"shell " + (compact ? "compact" : "")} data-color={color}>
      <aside>
        <div className="brand">
          <b>
            <Command />
          </b>
          <strong>KMShare</strong>
        </div>
        <nav>
          {nav("workspace", "设备工作台", LayoutGrid)}
          {nav("diagnostics", "连接诊断", Activity)}
        </nav>
        <div className="theme">
          <label>
            <Palette size={15} />
            主题色
          </label>
          <div className="swatches">
            {colors.map(([id, label, hex]) => (
              <button
                key={id}
                title={label}
                aria-label={label}
                aria-pressed={color === id}
                style={{ background: hex }}
                onClick={() => {
                  setColor(id);
                  remember("km-color", id);
                }}
              >
                {color === id && <Check size={13} />}
              </button>
            ))}
          </div>
        </div>
      </aside>
      <main>
        <header>
          <button
            aria-label="切换侧栏"
            title="切换侧栏"
            onClick={() => setCompact(!compact)}
          >
            {compact ? (
              <PanelLeftOpen size={17} />
            ) : (
              <PanelLeftClose size={17} />
            )}
          </button>
          <i />
          KMShare
          <ChevronRight size={13} />
          <strong>{heading}</strong>
        </header>
        <article>
          <div className="title">
            <h1>{heading}</h1>
            <span className={"pill " + (connected ? "online" : "")}>
              <em />
              {connected ? "已连接" : active ? "连接中" : "未连接"}
            </span>
          </div>
          {error && (
            <div role="alert" className="notice">
              {error}
            </div>
          )}
          {status.phase === "pairing" && (
            <Card className="pair">
              <h2>核对设备配对码</h2>
              <p>确认两端显示相同的配对码后继续。</p>
              <output>{status.code}</output>
              <Button
                disabled={busy}
                onClick={() => run("confirm", { code: status.code })}
              >
                一致，确认配对
              </Button>{" "}
              <Button
                variant="outline"
                disabled={busy}
                onClick={() => run("stop")}
              >
                拒绝并断开
              </Button>
            </Card>
          )}
          {page === "workspace" ? (
            <>
              <Card className="layout">
                <div className="bar">
                  <h2>
                    <Monitor />
                    设备布局
                  </h2>
                  <small>设备位置示意</small>
                </div>
                <div
                  className={
                    "canvas " + (controller && side === "left" ? "reverse" : "")
                  }
                >
                  {device(true)}
                  <div className="bridge">
                    <span />
                    <ArrowLeftRight size={18} />
                    <span />
                  </div>
                  {device(false)}
                </div>
                <div className="legend">
                  <MousePointer2 size={14} />
                  {controller
                    ? "从本机桌面最" +
                      (side === "right" ? "右" : "左") +
                      "侧边缘移出，切换到对端"
                    : "连接后由主控端的键鼠操作本机"}
                </div>
              </Card>
              <div className="lower">
                <Card className="box">
                  <h2>
                    <Cable />
                    连接设置
                  </h2>
                  <fieldset disabled={active || busy}>
                    <label>本机角色</label>
                    <div className="segment">
                      {[
                        ["controller", "主控端"],
                        ["receiver", "接收端"],
                      ].map(([id, name]) => (
                        <button
                          key={id}
                          aria-pressed={role === id}
                          onClick={() => setRole(id)}
                        >
                          {id === "controller" ? <MousePointer2 /> : <Radio />}
                          {name}
                        </button>
                      ))}
                    </div>
                    {controller ? (
                      <>
                        <label htmlFor="ip">接收端 IP</label>
                        <input
                          id="ip"
                          value={ip}
                          placeholder="192.168.1.20"
                          onChange={(e) => setIP(e.target.value)}
                        />
                        <label htmlFor="side">对端位置</label>
                        <select
                          id="side"
                          value={side}
                          onChange={(e) => setSide(e.target.value)}
                        >
                          <option value="right">本机右侧</option>
                          <option value="left">本机左侧</option>
                        </select>
                      </>
                    ) : (
                      <p>开始监听后，在主控端输入本机的局域网 IP。</p>
                    )}
                  </fieldset>
                  {!active && (
                    <Button
                      className="connect"
                      disabled={busy || (controller && !ip.trim())}
                      onClick={start}
                    >
                      <Plug />
                      {controller ? "连接设备" : "开始监听"}
                    </Button>
                  )}
                </Card>
                <Card className="box">
                  <h2>
                    <Network />
                    会话状态
                  </h2>
                  <p aria-live="polite" className="status">
                    {status.detail}
                  </p>
                  {status.peer && <code>{status.peer}</code>}
                  {active && status.phase !== "pairing" && (
                    <Button
                      variant="outline"
                      disabled={busy}
                      onClick={() => run("stop")}
                    >
                      <Unplug />
                      停止共享
                    </Button>
                  )}
                  <div className="hint">
                    <CircleHelp size={16} />
                    <div>
                      <strong>紧急收回控制</strong>
                      <p>
                        在主控键盘按 <kbd>F12</kbd>。Mac 功能键模式下按 Fn +
                        F12。
                      </p>
                    </div>
                  </div>
                </Card>
              </div>
            </>
          ) : (
            <Card className="box">
              <h2>
                <Activity />
                会话诊断
              </h2>
              <p>{status.detail}</p>
              {status.peer && <code>{status.peer}</code>}
              {status.metrics.some(Boolean) ? (
                status.metrics.filter(Boolean).map((m) => (
                  <p key={m} className="metric">
                    {m}
                  </p>
                ))
              ) : (
                <p className="metric">
                  跨屏并移动鼠标后，主控端将在这里显示往返延迟。
                </p>
              )}
            </Card>
          )}
        </article>
      </main>
    </div>
  );
}
createRoot(document.getElementById("root")!).render(<App />);
