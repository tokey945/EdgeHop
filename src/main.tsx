import { InputSettings } from "./input-settings";
import { TextField } from "./ui/text-field";
import { MacPermissions } from "./mac-permissions";
import { useEffect, useLayoutEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { invoke, isTauri } from "@tauri-apps/api/core";
import {
  Activity,
  ArrowLeftRight,
  PanelsTopLeft,
  Settings,
  Network,
  MousePointer2,
  Link2,
  Radio,
  Unlink,
  Monitor,
  Check,
  ArrowLeft,
  ArrowRight,
  Plus,
  RefreshCw,
} from "lucide-react";
import "./style.css";
import { SessionLogs } from "./session-logs";
import { TransferCenter } from "./transfer-center";

type Status = {
  phase: string;
  detail: string;
  code: string;
  nearby: { id: string; name: string; ip: string }[];
  peer_id: string;
  peer_side: number;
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
  peer_side: 0,
  peer: "",
  local_name: "",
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
  const [searching, setSearching] = useState(false);
  const [pollError, setPollError] = useState("");
  const [sensitivity, setSensitivity] = useState(() => {
    const saved = Number(remembered("km-sensitivity", "100"));
    return Number.isInteger(saved) && saved >= 25 && saved <= 300 ? saved : 100;
  });
  const [keymap, setKeymap] = useState(() => remembered("km-keymap", "k3"));
  const [role, setRole] = useState("controller"),
    [side, setSide] = useState("right"),
    [ip, setIP] = useState(() => remembered("km-ip", ""));
  const [deviceId, setDeviceId] = useState(() => remembered("km-device", ""));
  const [receiverSide, setReceiverSide] = useState("auto");
  async function changeReceiverSide(value: string) {
    setError("");
    if (status.phase === "listening") {
      setBusy(true);
      try {
        await invoke("set_receiver_side", { side: value });
      } catch (e) {
        setError(String(e));
        return;
      } finally {
        setBusy(false);
      }
    }
    setReceiverSide(value);
  }
  const [page, setPage] = useState("workspace"),
    [selected, setSelected] = useState(""),
    [manual, setManual] = useState(false);
  const active = status.phase !== "idle",
    connected = ["local", "remote", "receiving"].includes(status.phase),
    controller = role === "controller";
  useEffect(() => {
    let ended = false;
    let timer: ReturnType<typeof setTimeout>;
    async function poll() {
      try {
        const s = await invoke<Status>("status");
        if (!ended) {
          setStatus(s);
          setSearching(false);
          setPollError("");
        }
      } catch {
        if (!ended) setSearching(false);
        setPollError("无法读取桌面服务状态");
      } finally {
        if (!ended) timer = setTimeout(poll, 300);
      }
    }
    if (isTauri()) void poll();
    return () => {
      ended = true;
      clearTimeout(timer);
    };
  }, []);
  const discovered = status.nearby.find((device) => device.id === deviceId);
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
    void run("start", {
      role,
      side: controller ? side : receiverSide,
      address: address.trim(),
      deviceId: deviceId || null,
      keymap,
      sensitivity,
    });
  };
  useLayoutEffect(() => {
    document.querySelector("main")?.scrollTo(0, 0);
  }, [page, selected]);
  const platformName = (os: string) =>
    os === "windows" ? "Windows" : os === "macos" ? "Mac" : "";
  const mac = navigator.platform.startsWith("Mac");
  const local = status.local_name || "本机";
  const remote =
    status.peer_name ||
    (controller && !connected ? discovered?.name : "") ||
    status.peer ||
    "对端设备";
  const target = connected ? (status.phase === "remote" ? remote : local) : "—";
  const retry = status.phase === "retrying";
  const state = connected
    ? "已连接"
    : retry
      ? "正在重连"
      : status.phase === "listening"
        ? "监听中"
        : status.phase === "pairing"
          ? "等待确认"
          : active
            ? "连接中"
            : "未连接";
  const pages = [
    ["workspace", "设备工作台", PanelsTopLeft],
    ["transfer", "传输中心", ArrowLeftRight],
    ["diagnostics", "连接诊断", Activity],
    ["settings", "设置", Settings],
  ] as const;
  function speed(percent: number) {
    setSensitivity(percent);
    remember("km-sensitivity", String(percent));
    if (active && isTauri())
      void invoke("set_sensitivity", { percent }).catch((e) =>
        setError(String(e)),
      );
  }
  const last = !!deviceId && !discovered;
  const canStart = !controller || manual || (!!address.trim() && !!deviceId);
  const invalidAddress =
    manual && controller && error === "请输入有效的 IPv4 地址";
  function connect() {
    if (controller && !validIP(address.trim())) {
      setError("请输入有效的 IPv4 地址");
      document.getElementById("ip")?.focus();
      return;
    }
    if (!isTauri()) {
      setError("请在 EdgeHop 桌面应用中连接设备");
      return;
    }
    start();
  }
  function group(peer: boolean) {
    const id = peer ? "peer" : "local",
      name = peer ? remote : local;
    const live = connected && (status.phase === "remote") === peer;
    const platform = platformName(
      peer ? status.peer_platform : status.local_platform,
    );
    return (
      <button
        className={[
          "cell",
          live ? "active" : "",
          peer && !connected ? "ghost" : "",
          selected === id ? "selected" : "",
        ].join(" ")}
        title={name + " · 查看详情"}
        aria-pressed={selected === id}
        onClick={() => setSelected(selected === id ? "" : id)}
      >
        <span className="screen">
          {[0, 1].map((j) => (
            <span key={j} className={"monitor " + (peer && j ? "laptop" : "")}>
              <img alt="" src={"/display" + (Number(peer) * 2 + j) + ".svg"} />
            </span>
          ))}
        </span>
        <span className="label">
          <strong className="ellipsis">{name}</strong>
          <small>
            {peer ? "对端" : "本机"}
            {platform && " · " + platform}
          </small>
          {live ? (
            <span className="row blue">
              <MousePointer2 />
              当前控制目标
            </span>
          ) : connected ? (
            <small>已连接</small>
          ) : null}
        </span>
      </button>
    );
  }
  const left =
    connected && status.peer_side
      ? status.peer_side === -1
      : (controller ? side : receiverSide) === "left";
  const hotkeys = (
    <span className="keys">
      {(mac ? ["Fn", "Esc"] : ["Ctrl", "Alt", "Esc"]).map((k) => (
        <kbd key={k}>{k}</kbd>
      ))}
    </span>
  );
  return (
    <div id="app" className="C">
      <header className="bar" data-tauri-drag-region>
        {mac && <div className="traffic" data-tauri-drag-region />}
        <div className="brand">
          <img alt="" src="/edgehop.png" />
          <span>EdgeHop</span>
        </div>
        <nav className="tabs">
          {pages.map(([id, label, Icon]) => (
            <button
              key={id}
              aria-label={label}
              title={label}
              aria-current={page === id ? "page" : undefined}
              className={page === id ? "on" : ""}
              onClick={() => {
                if (id !== page) setError("");
                setPage(id);
              }}
            >
              <Icon />
              <span>{label}</span>
            </button>
          ))}
        </nav>
        <div className="balance" data-tauri-drag-region />
      </header>
      <main>
        <div className="page">
          <div className="row between heading">
            <h1>{pages.find((p) => p[0] === page)?.[1]}</h1>
            <span className="badge">
              <i
                className={"dot " + (connected ? "ok" : active ? "wait" : "")}
              />
              {state}
            </span>
          </div>
          {((error && !invalidAddress) || pollError) && (
            <div role="alert" className="alert">
              {pollError || error}
            </div>
          )}
          {status.phase === "pairing" && (
            <section className="box line row" role="alert">
              <strong className="fill">
                允许 {status.peer} 共享键鼠、剪贴板和文件？
              </strong>
              <button disabled={busy} onClick={() => run("stop")}>
                拒绝并断开
              </button>
              <button
                className="primary"
                disabled={busy}
                onClick={() => run("confirm", { code: status.code })}
              >
                允许连接
              </button>
            </section>
          )}
          {mac &&
            isTauri() &&
            (page === "settings" || (page === "workspace" && !active)) && (
              <MacPermissions controller={controller} />
            )}
          {page === "workspace" && (
            <div className="stack">
              <div className="canvas">
                <div className="pair">
                  {group(left)}
                  <div className="bridge">
                    {connected ? (
                      <ArrowLeftRight />
                    ) : left ? (
                      <ArrowLeft />
                    ) : (
                      <ArrowRight />
                    )}
                    <div>
                      {retry
                        ? "重连中"
                        : connected
                          ? "跨屏"
                          : !controller && receiverSide === "auto"
                            ? "跟随主控"
                            : left
                              ? "左侧"
                              : "右侧"}
                    </div>
                  </div>
                  {group(!left)}
                </div>
              </div>
              {selected && (
                <div className="box line row">
                  <strong>{selected === "local" ? local : remote}</strong>
                  <span className="fill">
                    {selected === "local"
                      ? platformName(status.local_platform)
                      : [
                          platformName(status.peer_platform),
                          status.peer || address,
                        ].join(" ")}
                  </span>
                  <button onClick={() => setSelected("")}>收起详情</button>
                </div>
              )}
              <section className="box block stack">
                <div className="row between wrap">
                  {active ? (
                    <strong>{controller ? "主控端" : "接收端"}</strong>
                  ) : (
                    <Segment
                      label="网络角色"
                      value={role}
                      options={[
                        ["controller", "主控端"],
                        ["receiver", "接收端"],
                      ]}
                      disabled={busy}
                      change={(v) => {
                        setRole(v);
                        setError("");
                      }}
                    />
                  )}
                  <button
                    disabled={busy || (!active && !canStart)}
                    className={active ? "" : "primary"}
                    onClick={() => (active ? run("stop") : connect())}
                  >
                    {active ? <Unlink /> : controller ? <Link2 /> : <Radio />}
                    {active
                      ? retry
                        ? "取消重连"
                        : connected
                          ? "停止共享"
                          : "取消"
                      : controller
                        ? "发起连接"
                        : "开始监听"}
                  </button>
                </div>
                {(active ||
                  (status.detail && status.detail !== "尚未连接")) && (
                  <div className="row between wrap">
                    <span role="status">{status.detail}</span>
                    <code>{status.peer}</code>
                    {controller && status.phase === "local" && (
                      <button onClick={() => run("enter_peer")} disabled={busy}>
                        切换到对端
                      </button>
                    )}
                  </div>
                )}
                {!controller && (!active || status.phase === "listening") && (
                  <div className="row between wrap">
                    <div>
                      <h3>对端位于</h3>
                      <small>
                        以这台接收端为准，手动选择后优先使用此位置。
                      </small>
                    </div>
                    <Segment
                      label="对端位于"
                      value={receiverSide}
                      options={[
                        ["auto", "跟随主控"],
                        ["left", "本机左侧"],
                        ["right", "本机右侧"],
                      ]}
                      disabled={busy}
                      change={changeReceiverSide}
                    />
                  </div>
                )}
                {!active &&
                  (controller ? (
                    <>
                      {!manual && (
                        <div className="row between">
                          <h3>附近设备</h3>
                          <button
                            disabled={!isTauri() || searching}
                            className="plain link"
                            onClick={() => setSearching(true)}
                            title="自动监听中，查看下一次发现结果"
                          >
                            <RefreshCw />
                            {searching ? "搜索中…" : "搜索"}
                          </button>
                        </div>
                      )}
                      {manual ? (
                        <div>
                          <label htmlFor="ip">对端 IPv4 地址</label>
                          <TextField
                            kind="address"
                            disabled={busy}
                            id="ip"
                            autoComplete="off"
                            spellCheck={false}
                            aria-invalid={invalidAddress}
                            aria-describedby={
                              invalidAddress ? "ip-error" : undefined
                            }
                            aria-label="对端 IPv4 地址"
                            autoFocus
                            placeholder="192.168.1.32"
                            value={address}
                            onKeyDown={(e) => {
                              if (e.key === "Enter" && !busy && canStart)
                                connect();
                            }}
                            onValueChange={(value) => {
                              setIP(value);
                              setDeviceId("");
                              setError("");
                            }}
                          />
                          {invalidAddress && (
                            <small role="alert" id="ip-error">
                              {error}
                            </small>
                          )}
                        </div>
                      ) : (
                        <>
                          {!status.nearby.length && !last && (
                            <p>
                              未发现设备。请让对端开始监听，或手动输入地址。
                            </p>
                          )}
                          <div className="devices">
                            {[
                              ...status.nearby,
                              ...(last
                                ? [{ id: deviceId, name: "上次设备", ip }]
                                : []),
                            ].map((d) => (
                              <button
                                key={d.id}
                                disabled={busy || !d.ip?.trim()}
                                title={
                                  d.name +
                                  " · " +
                                  (d.ip || "等待地址") +
                                  " · " +
                                  d.id.slice(0, 8)
                                }
                                className={
                                  "choice " + (deviceId === d.id ? "on" : "")
                                }
                                aria-pressed={deviceId === d.id}
                                onClick={() => {
                                  setDeviceId(d.id);
                                  setIP(d.ip);
                                  setError("");
                                }}
                              >
                                <span className="devicon">
                                  <Monitor />
                                </span>
                                <span className="fill">
                                  <strong className="ellipsis">
                                    {d.name || "未命名设备"}
                                  </strong>
                                  <code>{d.ip || "等待地址"}</code>
                                </span>
                                {deviceId === d.id && <Check />}
                              </button>
                            ))}
                          </div>
                        </>
                      )}
                      <div
                        className={manual ? "stack manual-options" : "actions"}
                      >
                        {!manual && (
                          <button
                            className="plain link"
                            disabled={busy}
                            onClick={() => {
                              setManual(true);
                              setError("");
                            }}
                          >
                            <Plus />
                            手动输入 IP
                          </button>
                        )}
                        <div className="row">
                          <h3>对端位于</h3>
                          <Segment
                            label="对端位于"
                            value={side}
                            options={[
                              ["left", "本机左侧"],
                              ["right", "本机右侧"],
                            ]}
                            disabled={busy}
                            change={setSide}
                          />
                        </div>
                        {manual && (
                          <button
                            className="plain link"
                            disabled={busy}
                            onClick={() => {
                              setManual(false);
                              setError("");
                            }}
                          >
                            <ArrowLeft />
                            返回附近设备
                          </button>
                        )}
                      </div>
                    </>
                  ) : (
                    <p>开始监听后，在主控端选择本机或输入本机的局域网 IP。</p>
                  ))}
              </section>
            </div>
          )}
          {page === "diagnostics" && (
            <div className="stack">
              <section className="box block stats">
                {[
                  ["本机", local],
                  ["对端", status.peer || "未连接"],
                  ["控制目标", target],
                  ["网络角色", controller ? "主控端" : "接收端"],
                  ["会话状态", status.detail],
                  [
                    "往返延迟",
                    !connected
                      ? "未连接，暂停采样"
                      : status.metrics.filter(Boolean).join(" · ") ||
                        "跨屏并移动鼠标后采样",
                  ],
                ].map(([k, v]) => (
                  <div key={k}>
                    <small>{k}</small>
                    <strong>{v}</strong>
                  </div>
                ))}
              </section>
              <SessionLogs openFolder={() => run("open_logs")} />
            </div>
          )}
          <TransferCenter
            connected={connected}
            visible={page === "transfer" || page === "settings"}
            peer={status.peer}
            settings={
              page === "settings" ? (
                <InputSettings
                  sensitivity={sensitivity}
                  busy={busy}
                  active={active}
                  speed={speed}
                  keymap={keymap}
                  setKeymap={(v) => {
                    setKeymap(v);
                    remember("km-keymap", v);
                  }}
                  hotkeys={hotkeys}
                />
              ) : null
            }
          />
        </div>
      </main>
      <footer className="foot">
        <span className="row">
          <Network />
          {controller ? "主控端" : "接收端"}
        </span>
        <span className="row target">
          <MousePointer2 />
          控制目标{" "}
          <b className="ellipsis" title={target}>
            {target}
          </b>
        </span>
        <span className="fill" />
        <div className="row extra">紧急收回{hotkeys}</div>
      </footer>
    </div>
  );
}
function validIP(ip: string) {
  return (
    ip.split(".").length === 4 &&
    ip.split(".").every((n) => /^(0|[1-9]\d{0,2})$/.test(n) && Number(n) <= 255)
  );
}
function Segment({
  label,
  value,
  options,
  disabled,
  change,
}: {
  label: string;
  value: string;
  options: string[][];
  disabled: boolean;
  change: (v: string) => void;
}) {
  return (
    <div className="seg" role="group" aria-label={label}>
      {options.map(([id, text]) => (
        <button
          key={id}
          disabled={disabled}
          className={value === id ? "on" : ""}
          aria-pressed={value === id}
          onClick={() => change(id)}
        >
          {text}
        </button>
      ))}
    </div>
  );
}
createRoot(document.getElementById("root")!).render(<App />);
