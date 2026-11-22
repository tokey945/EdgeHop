import React, { useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { invoke } from "@tauri-apps/api/core";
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
function App() {
  const [status, setStatus] = useState(idle);
  const [role, setRole] = useState("controller");
  const [side, setSide] = useState("right");
  const [address, setAddress] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    let mounted = true;
    async function refresh() {
      try {
        const value = await invoke<Status>("status");
        if (mounted) setStatus(value);
      } catch {
        if (mounted) setError("无法读取桌面服务状态");
      }
    }
    void refresh();
    const timer = setInterval(refresh, 250);
    return () => {
      mounted = false;
      clearInterval(timer);
    };
  }, []);
  async function action(name: string, args?: Record<string, unknown>) {
    setBusy(true);
    setError("");
    try {
      await invoke(name, args);
      setStatus(await invoke<Status>("status"));
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }
  const active = status.phase !== "idle";
  return (
    <main>
      <header>
        <span className="logo" aria-hidden="true">
          ⇄
        </span>
        <strong>KMShare</strong>
        <span className="tag">局域网键鼠共享</span>
      </header>
      <h1>设备连接</h1>
      <p className="intro">在连接实体键鼠的电脑上选择主控端。</p>
      <section>
        <h2>本机角色</h2>
        <fieldset disabled={active || busy}>
          <div className="choices">
            {[
              ["controller", "主控端"],
              ["receiver", "接收端"],
            ].map(([id, label]) => (
              <label key={id}>
                <input
                  type="radio"
                  name="role"
                  checked={role === id}
                  onChange={() => setRole(id)}
                />
                {label}
              </label>
            ))}
          </div>
          {role === "controller" ? (
            <>
              <label className="field">
                接收端局域网 IP
                <input
                  value={address}
                  onChange={(e) => setAddress(e.target.value)}
                  placeholder="192.168.1.20"
                  spellCheck={false}
                />
              </label>
              <label className="field">
                接收端屏幕位置
                <select value={side} onChange={(e) => setSide(e.target.value)}>
                  <option value="right">本机右侧</option>
                  <option value="left">本机左侧</option>
                </select>
              </label>
            </>
          ) : (
            <p>开始监听后，在主控端输入此电脑的局域网 IP。</p>
          )}
        </fieldset>
        {!active && (
          <button
            disabled={busy || (role === "controller" && !address.trim())}
            onClick={() =>
              action("start", { role, address: address.trim(), side })
            }
          >
            {role === "controller" ? "连接设备" : "开始监听"}
          </button>
        )}
      </section>
      <section aria-live="polite">
        <h2>连接状态</h2>
        <p>{status.detail}</p>
        {status.metrics.filter(Boolean).map((value) => (
          <small key={value}>{value}</small>
        ))}
        {status.peer && <small>{status.peer}</small>}
        {status.phase === "pairing" && (
          <>
            <p>请核对两台电脑的配对码，完全一致后在两端确认。</p>
            <output>{status.code}</output>
            <button
              disabled={busy}
              onClick={() => action("confirm", { code: status.code })}
            >
              配对码一致，确认
            </button>
          </>
        )}
        {active && (
          <button
            className="secondary"
            disabled={busy}
            onClick={() => action("stop")}
          >
            {status.phase === "pairing" ? "拒绝并断开" : "停止共享"}
          </button>
        )}
      </section>
      {error && <p role="alert">{error}</p>}
      <footer>
        跨屏时按 <kbd>F12</kbd> 可紧急断开并收回控制。Mac 功能键模式下请按 Fn +
        F12。
      </footer>
    </main>
  );
}
createRoot(document.getElementById("root")!).render(<App />);
