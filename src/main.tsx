import { useEffect, useLayoutEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { invoke, isTauri } from "@tauri-apps/api/core";
import {
  Activity,
  ArrowLeftRight,
  Cable,
  Check,

  CircleHelp,
  Sun, Moon, MonitorCog,

  LayoutGrid,
  Monitor,
  MousePointer2,
  Network,
  Palette,


  Plug,
  Radio,
  Unplug,
} from "lucide-react";
import { Button } from "./ui/button";
import { Card } from "./ui/card";
import "./style.css";
import { TransferCenter } from "./transfer-center";

type Status = {
  phase: string;
  detail: string;
  code: string;
  peer: string;
  local_name: string;
  peer_name: string;
  local_platform: string;
  peer_platform: string;
  metrics: string[];
};
const idle: Status = {
  phase: "idle",
  detail: "尚未连接",
  code: "",
  peer: "",
  local_name: isTauri() ? "" : "Studio-PC（预览示例）",
  peer_name: "",
  local_platform: "",
  peer_platform: "",
  metrics: [],
};
const colors = [
  ["blue", "靛蓝", "#395be7"],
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
  const [pollError, setPollError] = useState("");
  const [role, setRole] = useState("controller"),
    [side, setSide] = useState("right"),
    [ip, setIP] = useState(() => remembered("km-ip", ""));
  const [page, setPage] = useState("workspace"),
    [selected, setSelected] = useState("local"),
    [appearance, setAppearance] = useState(() => remembered("edgehop-appearance", "system")),
    [color, setColor] = useState(() => {
      const saved = remembered("km-color", "blue");
      return colors.some(([id]) => id === saved) ? saved : "blue";
    });
  const [systemDark, setSystemDark] = useState(() => matchMedia("(prefers-color-scheme: dark)").matches);
  useEffect(() => {
    const media = matchMedia("(prefers-color-scheme: dark)");
    const update = () => setSystemDark(media.matches);
    media.addEventListener("change", update);
    update();
    return () => media.removeEventListener("change", update);
  }, []);
  const dark = appearance === "dark" || (appearance === "system" && systemDark);
  const active = status.phase !== "idle",
    connected = ["local", "remote"].includes(status.phase),
    controller = role === "controller";
  useEffect(() => {
    let ended = false;
    let timer: ReturnType<typeof setTimeout>;
    async function poll() {
      try {
        const s = await invoke<Status>("status");
        if (!ended) {setStatus(s);setPollError("");}
      } catch {
        if (!ended) setPollError("无法读取桌面服务状态");
      } finally {
        if (!ended) timer = setTimeout(poll, 300);
      }
    }
    if(isTauri())void poll();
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
  useLayoutEffect(() => {document.querySelector("main")?.scrollTo(0,0);},[page,selected]);
  const platformName = (os:string) => os === "windows" ? "Windows" : os === "macos" ? "Mac" : "";
  const localName = "本机 " + platformName(status.local_platform);
  const targetLocal = controller === (status.phase === "local");
  const selectedLocal = selected === "local";
  const peerName = platformName(status.peer_platform) || "对端设备";
  const platform = selectedLocal ? status.local_platform : status.peer_platform;
  const deviceName = selectedLocal ? localName : peerName;
  function pickDevice(id: string) {
    setSelected(id);
    setPage("workspace");
  }
  const nav = (id: string, label: string, Icon: typeof Activity) => (
    <button title={label} aria-current={page === id ? "page" : undefined} onClick={() => setPage(id)}>
      <Icon size={17} /><span>{label}</span>
    </button>
  );
  return (
    <div className="shell" data-color={color} data-dark={dark}>
      <aside>
        <div className="brand"><img src="/edgehop.png" alt="" /><strong>EdgeHop</strong></div>
        <nav>
          {nav("workspace", "设备工作台", LayoutGrid)}
          {nav("transfer", "传输中心", ArrowLeftRight)}
          {nav("diagnostics", "连接诊断", Activity)}
        </nav>
        <section className="devices"><h2>我的设备</h2>
          {["local","peer"].map(id => <button key={id} title={`${id === "local" ? localName : peerName} · ${connected ? "已连接" : "未连接"}`}
            aria-description={connected ? "已连接" : "未连接"} aria-pressed={page === "workspace" && selected === id} onClick={() => pickDevice(id)}>
            <i className="device-symbol" data-connected={connected} aria-hidden="true"><Monitor size={20}/></i><span>{id === "local" ? localName : peerName}<small className="device-name" title={id === "local" ? status.local_name : status.peer_name}>{id === "local" ? status.local_name || "设备名称暂不可用" : status.peer_name || (connected ? "对端未提供名称" : "连接后显示设备名")}</small><small>{id === "local" ? (controller ? "主控端" : "接收端") : connected ? "已连接" : "等待连接"}</small></span>
          </button>)}
        </section>
        <div className="theme">
          <label>外观</label>
          <div className="modes" role="group" aria-label="外观">{([["system","跟随系统",MonitorCog],["light","浅色",Sun],["dark","深色",Moon]] as const).map(([id,label,Icon]) =>
            <button title={label} aria-label={label} aria-pressed={appearance === id} key={id} onClick={() => {setAppearance(id); remember("edgehop-appearance",id)}}><Icon size={15}/><span>{label}</span></button>)}</div>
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
        <article>
          <div className="title">
            <div><h1>{page === "workspace" ? deviceName : page === "transfer" ? "传输中心" : "连接诊断"}</h1>
              <span className={"pill " + (connected ? "online" : "")}><em/>{connected ? "已连接" : active ? "连接中" : "未连接"}{page === "workspace" && connected && targetLocal === selectedLocal && " · 当前控制目标"}</span>
            </div>
            {active && <Button variant="outline" disabled={busy} onClick={() => run("stop")}><Unplug/>停止共享</Button>}
          </div>
          {(error || pollError) && (
            <div role="alert" className="notice">
              {error || pollError}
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
          <TransferCenter connected={connected} visible={page === "transfer"} peer={status.peer}/>
          {page === "workspace" ? (
            <>
              <figure className="hero" aria-label="设备示意图">{platform === "windows" || platform === "macos" ? <img key={platform} className={platform} src={platform === "windows" ? "/windows.png" : "/notebook.png"} alt={platformName(platform)+" 设备示意图"} /> : <Monitor size={80} aria-label="设备平台未知"/>}</figure>
              <section className="inspector-row"><h2><Monitor/>设备布局</h2>
                <div className={"topology " + (controller && side === "left" ? "reverse" : "")}>
                  <button aria-pressed={selectedLocal} onClick={()=>pickDevice("local")}>{localName}</button>
                  <ArrowLeftRight key={status.phase} className={connected ? "handoff" : ""} size={18}/>
                  <button aria-pressed={!selectedLocal} onClick={()=>pickDevice("peer")}>{peerName}</button>
                </div>
              </section>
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
          ) : page === "diagnostics" && (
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
