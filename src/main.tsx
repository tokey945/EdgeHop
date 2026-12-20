import { useEffect, useLayoutEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { invoke, isTauri } from "@tauri-apps/api/core";
import {
  Activity,
  ArrowLeftRight,
  Cable,

  CircleHelp,

  LayoutGrid,
  Monitor,
  MousePointer2,
  Network,


  Plug,
  Radio,
  Unplug,
} from "lucide-react";
import { Button } from "./ui/button";
import { Card } from "./ui/card";
import "./style.css";
import { SessionLogs } from "./session-logs";
import { TransferCenter } from "./transfer-center";

type Status = {
  phase: string;
  detail: string;
  code: string;
  nearby: {id: string; name: string; ip: string}[];
  peer_id: string;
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
  nearby: [],
  peer_id: "",
  peer: "",
  local_name: isTauri() ? "" : "Studio-PC（预览示例）",
  peer_name: "",
  local_platform: "",
  peer_platform: "",
  metrics: [],
};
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
  const [sensitivity, setSensitivity] = useState(() => {
    const saved = Number(remembered("km-sensitivity", "100"));
    return Number.isInteger(saved) && saved >= 25 && saved <= 300 ? saved : 100;
  });
  const [keymap,setKeymap]=useState(()=>remembered("km-keymap","k3"));
  const [role, setRole] = useState("controller"),
    [side, setSide] = useState("right"),
    [ip, setIP] = useState(() => remembered("km-ip", ""));
  const [deviceId, setDeviceId] = useState(() => remembered("km-device", ""));
  const [page, setPage] = useState("workspace"),
    [selected, setSelected] = useState("local");
  const active = status.phase !== "idle",
    connected = ["local", "remote", "receiving"].includes(status.phase),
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
  const discovered = status.nearby.find(device => device.id === deviceId);
  const address = discovered?.ip ?? ip;
  useEffect(() => {
    if (!controller || !connected || !status.peer_id) return;
    const currentIP = status.peer.split(":")[0];
    setDeviceId(status.peer_id);
    setIP(currentIP);
    remember("km-device", status.peer_id);
    remember("km-ip", currentIP);
  }, [controller, connected, status.peer, status.peer_id]);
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
    if (controller) {
      remember("km-ip", address.trim());
      remember("km-device", deviceId);
    }
    void run("start", { role, side, address: address.trim(), deviceId: deviceId || null, keymap, sensitivity });
  };
  useLayoutEffect(() => {document.querySelector("main")?.scrollTo(0,0);},[page,selected]);
  const platformName = (os:string) => os === "windows" ? "Windows" : os === "macos" ? "Mac" : "";
  const localName = "本机 " + platformName(status.local_platform);
  const targetLocal = status.phase !== "remote";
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
    <div className="shell" data-macos={isTauri() && navigator.platform.startsWith("Mac")}>
      <aside>
        <div className="mac-window-drag" data-tauri-drag-region />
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
              <h2>允许设备连接？</h2>
              <p>来自 {status.peer} 的设备请求共享键鼠、剪贴板和文件。</p>
              <Button
                disabled={busy}
                onClick={() => run("confirm", { code: status.code })}
              >
                允许连接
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
                        <label htmlFor="nearby">附近设备</label>
                        <select id="nearby" value={deviceId} onChange={event => {
                          const id = event.currentTarget.value;
                          setDeviceId(id);
                          const selectedDevice = status.nearby.find(device => device.id === id);
                          setIP(selectedDevice?.ip ?? "");
                        }}>
                          <option value="">{status.nearby.length ? "手动输入 IP" : "正在查找监听中的设备，可手动输入 IP"}</option>
                          {deviceId && !discovered && <option value={deviceId}>上次设备 · {ip}</option>}
                          {status.nearby.map(device => <option key={device.id} value={device.id}>
                            {device.name || "未命名设备"} · {device.ip} · {device.id.slice(0,8)}
                          </option>)}
                        </select>
                        <label htmlFor="ip">接收端 IP</label>
                        <input
                          id="ip"
                          value={address}
                          placeholder="192.168.1.20"
                          onChange={(e) => {setDeviceId("");setIP(e.target.value)}}
                        />
                        <label htmlFor="keymap">修饰键映射</label>
                        <select id="keymap" value={keymap} onChange={e=>{setKeymap(e.target.value);remember("km-keymap",e.target.value)}}>
                          <option value="k3">K3 Pro · Command ↔ Alt，左 Option ↔ Win</option>
                          <option value="shortcut">快捷键 · Command ↔ Ctrl，Control ↔ Win</option>
                          <option value="physical">原键位 · Command ↔ Win，Control ↔ Ctrl</option>
                        </select>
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
                  <label className="pointer-speed">
                    鼠标灵敏度
                    <input type="range" min="25" max="300" step="5" value={sensitivity}
                      aria-label="跨屏鼠标灵敏度" aria-valuetext={sensitivity + "%"}
                      disabled={busy}
                      onChange={event => {
                        const percent = event.currentTarget.valueAsNumber;
                        setSensitivity(percent);
                        remember("km-sensitivity", String(percent));
                        if (active && isTauri()) {
                          void invoke("set_sensitivity", {percent}).catch(e => setError(String(e)));
                        }
                      }}/>
                    <output>{sensitivity}%</output>
                  </label>
                  {!active && (
                    <Button
                      className="connect"
                      disabled={busy || (controller && !address.trim())}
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
                  {controller && status.phase==="local" && <>
                    <p>从本机整组屏幕的最{side==="left"?"左":"右"}侧向外移出，或手动切换。</p>
                    <Button className="connect" disabled={busy} onClick={()=>run("enter_peer")}><ArrowLeftRight/>切换到对端</Button>
                  </>}
                  <div className="hint">
                    <CircleHelp size={16} />
                    <div>
                      <strong>紧急收回控制</strong>
                      <p>
                        Mac 可按 <kbd>Fn + Esc</kbd>，两端均可按 <kbd>Ctrl + Alt + Esc</kbd>。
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
          {page === "diagnostics" && <SessionLogs openFolder={()=>run("open_logs")}/>}
        </article>
      </main>
    </div>
  );
}
createRoot(document.getElementById("root")!).render(<App />);
